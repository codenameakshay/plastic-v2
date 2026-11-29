//! On-device dialogue/music separation and de-echo, like the reference editor's `audio process`, run by
//! python-audio-separator (BS-Roformer for dialogue, UVR-DeEcho-DeReverb for de-echo) in a venv that plastic owns
//! under `~/Library/Application Support/plastic/separation`. The sidecar is `tools/separate/separate.py`.

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, Result, bail};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!("../../../tools/separate/separate.py");
const REQUIREMENTS: &str = include_str!("../../../tools/separate/requirements.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Speech vs. the music/bed under it: fills `dialogue` and `music`.
    Dialogue,
    /// Echo and reverb removed from speech: fills `cleaned`.
    Deecho,
}

impl Mode {
    fn arg(self) -> &'static str {
        match self {
            Mode::Dialogue => "dialogue",
            Mode::Deecho => "deecho",
        }
    }
}

/// Stems as 48 kHz stereo pcm_s16le WAVs, each sample-aligned with the input and exactly its length.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Separated {
    pub dialogue: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub cleaned: Option<PathBuf>,
}

/// `$HOME/Library/Application Support/plastic/separation`
pub fn root() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/plastic/separation")
}

fn python() -> PathBuf {
    root().join("venv/bin/python")
}

/// Changes whenever the script or the pinned packages change, so `is_ready` asks for a new `setup`.
fn stamp() -> String {
    let h = SCRIPT.bytes().chain(REQUIREMENTS.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

/// True once `setup` has finished for this version of the script and its pinned packages.
pub fn is_ready() -> bool {
    python().exists() && std::fs::read_to_string(root().join("ready")).is_ok_and(|s| s.trim() == stamp())
}

fn run_logged(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd.stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).status().with_context(|| format!("start {what}"))?;
    if !status.success() {
        bail!("{what} failed ({status})");
    }
    Ok(())
}

/// Creates the venv, installs the pinned packages and downloads both models (about 2.2 GB in all). Idempotent:
/// finished steps are skipped. Progress goes to stderr. Returns the separation root.
pub fn setup() -> Result<PathBuf> {
    let root = root();
    std::fs::create_dir_all(&root).with_context(|| format!("create {}", root.display()))?;
    let _ = std::fs::remove_file(root.join("ready"));
    std::fs::write(root.join("separate.py"), SCRIPT).context("write separate.py")?;
    std::fs::write(root.join("requirements.txt"), REQUIREMENTS).context("write requirements.txt")?;
    if !python().exists() {
        let base = ["/usr/local/bin/python3", "/opt/homebrew/bin/python3"].into_iter().map(Path::new).find(|p| p.exists()).unwrap_or(Path::new("python3"));
        eprintln!("separation: creating venv with {}", base.display());
        run_logged(Command::new(base).args(["-m", "venv"]).arg(root.join("venv")), "python3 -m venv")?;
    }
    let installed = root.join("venv/installed-requirements.txt");
    if std::fs::read_to_string(&installed).ok().as_deref() != Some(REQUIREMENTS) {
        eprintln!("separation: installing pinned packages (about 1.3 GB)");
        run_logged(
            Command::new(python()).args(["-m", "pip", "install", "--disable-pip-version-check", "-r"]).arg(root.join("requirements.txt")).env("PYTHONNOUSERSITE", "1"),
            "pip install",
        )?;
        std::fs::write(&installed, REQUIREMENTS).context("record installed requirements")?;
    }
    eprintln!("separation: checking models (first run downloads about 860 MB)");
    run_logged(Command::new(python()).arg("-I").arg(root.join("separate.py")).arg("setup").arg(root.join("models")), "model download")?;
    std::fs::write(root.join("ready"), stamp()).context("mark separation ready")?;
    eprintln!("separation: ready in {}", root.display());
    Ok(root)
}

/// Separates the first audio stream of `input` into `out_dir` (`dialogue.wav` + `music.wav`, or `cleaned.wav`),
/// replacing files of those names. Runs on the GPU (MPS) when available.
pub fn separate(input: &Path, out_dir: &Path, mode: Mode, cancel: &Cancel) -> Result<Separated> {
    if !is_ready() {
        bail!("audio separation is not set up: run `plastic audio separate --setup` (downloads about 2.2 GB)");
    }
    std::fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let root = root();
    let mut child = Command::new(python())
        .arg("-I")
        .arg(root.join("separate.py"))
        .arg("run")
        .args([input, out_dir])
        .arg(mode.arg())
        .arg(root.join("models"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start separation")?;
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = r.read_to_string(&mut s);
            s
        })
    };
    let out = drain(Box::new(child.stdout.take().context("separation stdout")?));
    let err = drain(Box::new(child.stderr.take().context("separation stderr")?));
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Cancelled.into());
        }
        if let Some(s) = child.try_wait()? {
            break s;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if !status.success() {
        let tail: Vec<&str> = err.lines().filter(|l| !l.contains("%|")).collect();
        bail!("separation failed for {}: {}", input.display(), tail[tail.len().saturating_sub(12)..].join("\n"));
    }
    let line = out.lines().rev().find(|l| l.starts_with('{')).context("separation printed no result")?;
    serde_json::from_str(line).with_context(|| format!("bad separation result: {line}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plastic-separate-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ffmpeg(args: &[&str]) {
        let ok = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y"]).args(args).status().unwrap().success();
        assert!(ok, "ffmpeg {args:?}");
    }

    /// `text` spoken by macOS `say`, as 48 kHz mono, padded or cut to `secs`.
    fn say(dir: &Path, name: &str, text: &str, secs: f64) -> PathBuf {
        let aiff = dir.join(format!("{name}.aiff"));
        assert!(Command::new("say").arg("-o").arg(&aiff).arg(text).status().unwrap().success());
        let wav = dir.join(format!("{name}.wav"));
        ffmpeg(&["-i", aiff.to_str().unwrap(), "-ac", "1", "-ar", "48000", "-af", &format!("apad=whole_dur={secs},atrim=0:{secs}"), wav.to_str().unwrap()]);
        wav
    }

    /// First channel as f64.
    fn read(path: &Path) -> Vec<f64> {
        let mut r = hound::WavReader::open(path).unwrap();
        let spec = r.spec();
        let ch = spec.channels as usize;
        let all: Vec<f64> = match spec.sample_format {
            hound::SampleFormat::Float => r.samples::<f32>().map(|s| f64::from(s.unwrap())).collect(),
            hound::SampleFormat::Int => {
                let scale = f64::from(1u32 << (spec.bits_per_sample - 1));
                r.samples::<i32>().map(|s| f64::from(s.unwrap()) / scale).collect()
            }
        };
        all.chunks(ch).map(|f| f[0]).collect()
    }

    fn energy(x: &[f64]) -> f64 {
        x.iter().map(|v| v * v).sum::<f64>().max(1e-20)
    }

    fn db(ratio: f64) -> f64 {
        10.0 * ratio.log10()
    }

    /// Lag (samples) of `b` against `a` within ±`max`, by brute-force cross-correlation over `a`'s window.
    fn xcorr_lag(a: &[f64], b: &[f64], from: usize, len: usize, max: i64) -> i64 {
        (-max..=max)
            .max_by(|x, y| {
                let c = |lag: i64| (from..from + len).map(|i| a[i] * b[(i as i64 + lag) as usize]).sum::<f64>();
                c(*x).total_cmp(&c(*y))
            })
            .unwrap()
    }

    /// Lowercase alphanumeric words, without `say` commands like `[[slnc 700]]`.
    fn words(text: &str) -> Vec<String> {
        text.split("[[").map(|part| part.rsplit("]]").next().unwrap_or(part)).collect::<Vec<_>>().join(" ").split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()).filter(|w| !w.is_empty()).collect()
    }

    /// Share of the reference words whisper heard, in order (LCS / reference length).
    fn word_recall(reference: &str, audio: &Path) -> f64 {
        let heard = crate::whisper::transcribe(audio, &crate::whisper::model_path(), "en").unwrap();
        let hyp = words(&heard.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        let r = words(reference);
        let mut row = vec![0usize; hyp.len() + 1];
        for rw in &r {
            let mut prev = 0;
            for (j, hw) in hyp.iter().enumerate() {
                let keep = row[j + 1];
                row[j + 1] = if rw == hw { prev + 1 } else { row[j + 1].max(row[j]) };
                prev = keep;
            }
        }
        eprintln!("whisper on {}: {:?}", audio.file_name().unwrap().to_string_lossy(), hyp.join(" "));
        row[hyp.len()] as f64 / r.len() as f64
    }

    /// Energy 50-300 ms after each end of speech (followed by >= 300 ms of silence in `dry`), relative to the
    /// 200 ms before it, in dB, summed over all such ends. Lower = less echo/reverb tail.
    fn tail_db(dry: &[f64], y: &[f64]) -> f64 {
        let w = 480;
        let e: Vec<f64> = dry.chunks_exact(w).map(energy).collect();
        let thr = e.iter().cloned().fold(0.0, f64::max) * 1e-4;
        let ends: Vec<usize> = (20..e.len().saturating_sub(30)).filter(|&i| e[i - 1] > thr && e[i..i + 30].iter().all(|&v| v <= thr)).map(|i| i * w).collect();
        assert!(ends.len() >= 3, "fixture needs pauses, found {} ends", ends.len());
        let tail: f64 = ends.iter().map(|&a| energy(&y[a + 2400..a + 14400])).sum();
        let body: f64 = ends.iter().map(|&a| energy(&y[a - 9600..a])).sum();
        db(tail / body)
    }

    /// Runs when `setup` has been done on this machine: both modes keep 48 kHz stereo, the input's exact length,
    /// and sample alignment (clicks and speech land on the input's samples), from a 44.1 kHz source.
    #[test]
    fn separation_is_sample_aligned_when_ready() {
        if !is_ready() {
            eprintln!("skipped: separation not set up (plastic audio separate --setup)");
            return;
        }
        let dir = scratch();
        let speech = say(&dir, "speech", "Every stem stays aligned with the picture.", 5.0);
        let src = dir.join("in.wav");
        // Clicks at 1.0 s, 3.5 s and 4.5 s (48 kHz samples 48000, 168000, 216000) over speech, stored at 44.1 kHz.
        ffmpeg(&[
            "-i", speech.to_str().unwrap(), "-f", "lavfi", "-i", "aevalsrc='0.8*(eq(n\\,48000)+eq(n\\,168000)+eq(n\\,216000))':s=48000:d=5",
            "-filter_complex", "[0][1]amix=inputs=2:normalize=0,aresample=44100", "-ac", "2", "-c:a", "pcm_f32le", src.to_str().unwrap(),
        ]);
        let input48 = read(&speech);
        let clicks = [48_000usize, 168_000, 216_000];
        for mode in [Mode::Dialogue, Mode::Deecho] {
            let out = separate(&src, &dir.join(mode.arg()), mode, &Cancel::new()).unwrap();
            let stems: Vec<PathBuf> = [&out.dialogue, &out.music, &out.cleaned].into_iter().flatten().cloned().collect();
            assert_eq!(stems.len(), if mode == Mode::Dialogue { 2 } else { 1 });
            for s in &stems {
                let spec = hound::WavReader::open(s).unwrap().spec();
                assert_eq!((spec.sample_rate, spec.channels), (48_000, 2), "{s:?}");
                assert_eq!(hound::WavReader::open(s).unwrap().duration(), 240_000, "{mode:?} {s:?} changed length");
            }
            // Clicks go to the music (or cleaned) stem; summed stems must put each click on its input sample.
            let sum: Vec<f64> = stems.iter().map(|s| read(s)).reduce(|a, b| a.iter().zip(&b).map(|(x, y)| x + y).collect()).unwrap();
            for &c in &clicks {
                let peak = (c - 200..c + 200).max_by(|&a, &b| sum[a].abs().total_cmp(&sum[b].abs())).unwrap();
                assert!(peak.abs_diff(c) <= 2, "{mode:?}: click at {c} came out at {peak}");
            }
            let voice = read(out.dialogue.as_ref().or(out.cleaned.as_ref()).unwrap());
            let lag = xcorr_lag(&input48, &voice, 12_000, 36_000, 50);
            eprintln!("{mode:?}: speech lag {lag} samples");
            assert!(lag.abs() <= 2, "{mode:?}: speech moved {lag} samples");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    const DIALOGUE_TEXT: &str = "The quick brown fox jumps over the lazy dog. Plastic is a video editor written in Rust. It separates dialogue from music on this machine, without any cloud service. Every stem stays aligned with the picture, sample for sample. We measure the residual music in the speech, and the residual speech in the music. Then we transcribe both stems with whisper to check the words.";

    #[test]
    #[ignore = "needs `plastic audio separate --setup` (2.2 GB venv + models) and the whisper model; about 1 minute on MPS"]
    fn dialogue_mode_splits_speech_from_a_music_bed() {
        assert!(is_ready(), "run setup first");
        let dir = scratch();
        let speech = say(&dir, "speech", DIALOGUE_TEXT, 30.0);
        let music = dir.join("music.wav");
        // A synth pad: sawtooth chord (A2, A3, C#4, E4) under a 6 kHz lowpass, with tremolo and a slap echo. Saws,
        // not sines, so the bed covers the speech band like real music; over a pure-sine bed whisper (which
        // normalises level) still reads the -58 dB speech residue left in the empty upper bands of the music stem.
        let saw = |f: f64| format!("2*(t*{f}-floor(t*{f}+0.5))");
        let chord = [110.0, 220.0, 277.18, 329.63].map(saw).join("+");
        ffmpeg(&[
            "-f", "lavfi", "-i", &format!("aevalsrc='0.12*({chord})':s=48000:d=30"),
            "-af", "lowpass=f=6000,tremolo=f=2:d=0.6,aecho=0.6:0.5:120:0.3,atrim=0:30", "-ac", "1", music.to_str().unwrap(),
        ]);
        let mix = dir.join("mix.wav");
        ffmpeg(&["-i", speech.to_str().unwrap(), "-i", music.to_str().unwrap(), "-filter_complex", "[0][1]amix=inputs=2:normalize=0", "-ac", "2", mix.to_str().unwrap()]);
        let t = std::time::Instant::now();
        let out = separate(&mix, &dir.join("out"), Mode::Dialogue, &Cancel::new()).unwrap();
        eprintln!("dialogue separation of 30 s took {:.1} s", t.elapsed().as_secs_f64());
        // The mono sources reach the stereo mix through ffmpeg's upmix, which scales each channel by 1/sqrt(2).
        let upmix = |v: Vec<f64>| v.into_iter().map(|x| x * std::f64::consts::FRAC_1_SQRT_2).collect::<Vec<_>>();
        let (s, m) = (upmix(read(&speech)), upmix(read(&music)));
        let (d, b) = (read(out.dialogue.as_ref().unwrap()), read(out.music.as_ref().unwrap()));
        let n = s.len().min(d.len());
        let err = |y: &[f64], x: &[f64]| energy(&y[..n].iter().zip(&x[..n]).map(|(a, b)| a - b).collect::<Vec<_>>());
        let input_music_in_speech = db(energy(&m[..n]) / energy(&s[..n]));
        let music_in_dialogue = db(err(&d, &s) / energy(&s[..n]));
        let speech_in_music = db(err(&b, &m) / energy(&m[..n]));
        // Share of the speech signal (by projection) left in the music stem.
        let proj = s[..n].iter().zip(&b[..n]).map(|(x, y)| x * y).sum::<f64>() / energy(&s[..n]);
        let lag = xcorr_lag(&s, &d, 48_000, 96_000, 50);
        let (mix_r, dlg_r, mus_r) = (word_recall(DIALOGUE_TEXT, &mix), word_recall(DIALOGUE_TEXT, out.dialogue.as_ref().unwrap()), word_recall(DIALOGUE_TEXT, out.music.as_ref().unwrap()));
        eprintln!(
            "input music/speech {input_music_in_speech:.1} dB; residual in dialogue stem {music_in_dialogue:.1} dB (SDR {:.1}); residual in music stem {speech_in_music:.1} dB (SDR {:.1}); speech projection in music stem {:.1} dB; lag {lag}; whisper recall mix {mix_r:.2} dialogue {dlg_r:.2} music {mus_r:.2}",
            -music_in_dialogue, -speech_in_music, db(proj * proj)
        );
        assert!(music_in_dialogue <= -20.0, "dialogue stem residual {music_in_dialogue:.1} dB");
        assert!(speech_in_music <= -4.0, "music stem residual {speech_in_music:.1} dB");
        assert!(db(proj * proj) <= -30.0, "speech left in the music stem");
        assert!(lag.abs() <= 2, "dialogue stem lag {lag}");
        assert!(dlg_r >= 0.9 && dlg_r >= mix_r - 0.05, "dialogue stem lost words: {dlg_r:.2} vs mix {mix_r:.2}");
        assert!(mus_r <= 0.1, "music stem still has words: {mus_r:.2}");
        let _ = std::fs::remove_dir_all(dir);
    }

    const DEECHO_TEXT: &str = "Plastic is a video editor. [[slnc 700]] It runs on this machine. [[slnc 700]] The echo should fade away. [[slnc 700]] Every word must stay clear. [[slnc 700]] Thank you for watching.";

    #[test]
    #[ignore = "needs `plastic audio separate --setup` (2.2 GB venv + models) and the whisper model; about 20 s on MPS"]
    fn deecho_mode_shortens_the_reverb_tail_and_keeps_words() {
        assert!(is_ready(), "run setup first");
        let dir = scratch();
        let dry = say(&dir, "dry", DEECHO_TEXT, 12.0);
        // Room: direct sound plus a 150 ms exponentially decaying noise tail (about -3 dB direct-to-reverb).
        let ir = dir.join("ir.wav");
        ffmpeg(&["-f", "lavfi", "-i", "aevalsrc='if(eq(n\\,0)\\,1\\,0.03*(random(0)*2-1)*exp(-t/0.15))':s=48000:d=0.8", "-ac", "1", ir.to_str().unwrap()]);
        let wet = dir.join("reverb.wav");
        ffmpeg(&["-i", dry.to_str().unwrap(), "-i", ir.to_str().unwrap(), "-filter_complex", "[0][1]afir=gtype=none:irnorm=-1", "-ac", "2", wet.to_str().unwrap()]);
        let t = std::time::Instant::now();
        let out = separate(&wet, &dir.join("out"), Mode::Deecho, &Cancel::new()).unwrap();
        eprintln!("deecho of 12 s took {:.1} s", t.elapsed().as_secs_f64());
        let cleaned = out.cleaned.unwrap();
        let (x, r, c) = (read(&dry), read(&wet), read(&cleaned));
        let (dry_t, before, after) = (tail_db(&x, &x), tail_db(&x, &r), tail_db(&x, &c));
        let lag = xcorr_lag(&x, &c, 48_000, 96_000, 50);
        let (wet_r, clean_r) = (word_recall(DEECHO_TEXT, &wet), word_recall(DEECHO_TEXT, &cleaned));
        eprintln!("tail 50-300 ms after speech ends: dry {dry_t:.1} dB, reverberant {before:.1} dB, de-echoed {after:.1} dB ({:.1} dB less); lag {lag}; whisper recall reverberant {wet_r:.2} de-echoed {clean_r:.2}", before - after);
        assert!(after <= before - 6.0, "tail only fell from {before:.1} to {after:.1} dB");
        assert!(lag.abs() <= 2, "cleaned lag {lag}");
        assert!(clean_r >= wet_r - 0.05, "de-echo lost words: {clean_r:.2} vs {wet_r:.2}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "creates the 2.2 GB venv and models when missing; idempotent when present"]
    fn setup_is_idempotent() {
        let t = std::time::Instant::now();
        setup().unwrap();
        assert!(is_ready());
        let first = t.elapsed();
        let t = std::time::Instant::now();
        setup().unwrap();
        eprintln!("setup {:.1} s, again {:.1} s", first.as_secs_f64(), t.elapsed().as_secs_f64());
        assert!(is_ready());
    }
}
