//! Person mattes from Apple Vision, stored as lossless video so the normal decoder reads them.
//! The matte's luma plane is the mask (16 = background, 235 = person, BT.709 video range).

use crate::cancel::Cancel;
use anyhow::{Context, Result, bail, ensure};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct StagingFile(PathBuf);

impl StagingFile {
    fn reserve(dir: &Path, prefix: &str, suffix: &str, mode: u32) -> Result<(Self, std::fs::File)> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let path = dir.join(format!("{prefix}-{}-{nonce}-{}{suffix}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode)
            .open(&path).with_context(|| format!("stage {}", path.display()))?;
        Ok((Self(path), file))
    }
}

impl Drop for StagingFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct ModuleCache(PathBuf);

impl Drop for ModuleCache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Worker(Child);

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// ffmpeg `sendcmd` script that restamps each raw matte frame with its source frame's pts (VFR sources).
fn timing_commands(index: &crate::probe::PtsIndex, first: usize, last: usize, fps: f64) -> Result<StagingFile> {
    let (guard, file) = StagingFile::reserve(&std::env::temp_dir(), "plastic-matte-timing", ".txt", 0o600)?;
    let mut file = std::io::BufWriter::new(file);
    let base = index.time(first);
    for i in first..=last {
        // Update setpts between raw input frames, before the corresponding frame reaches it.
        let at = ((i - first) as f64 - 0.5).max(0.0) / fps;
        writeln!(file, "{at:.12} setpts expr {:.12}/TB;", (index.time(i) - base).secs()).context("write matte timing")?;
    }
    file.flush().context("flush matte timings")?;
    Ok(guard)
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Matte {
    /// Source second of the matte's first frame; matte time 0 is this source time.
    pub first: f64,
    pub frames: usize,
    pub subject_frames: Option<usize>,
}

#[derive(Clone, Copy, Default, serde::Serialize)]
pub struct MatteMode {
    pub fast: bool,
    pub occlusion: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatteSubject {
    #[default]
    Person,
    Object,
}

impl MatteSubject {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Object => "object",
        }
    }
}

/// Where the compiled helper is kept: the user cache dir, not `TMPDIR`. MCP tool workers get a fresh
/// `TMPDIR` per call, so a temp-dir cache rebuilt the helper with swiftc on every call.
fn helper_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute())
        .map(|home| home.join("Library/Caches/plastic/matte"))
}

/// Builds the Swift helper once per version of its source, in the user cache dir.
fn helper(repo_root: &Path) -> Result<(PathBuf, Option<StagingFile>)> {
    let src = repo_root.join("tools/matte/matte.swift");
    let code = std::fs::read(&src).with_context(|| format!("read {}", src.display()))?;
    let Some(dir) = helper_dir() else {
        // Do not cache an executable at a predictable path in a shared temp directory.
        let temp = std::env::temp_dir().canonicalize().context("resolve matte temporary directory")?;
        let bin = compile_helper(&code, &temp)?;
        return Ok((bin.0.clone(), Some(bin)));
    };
    let hash = code.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir)
        .with_context(|| format!("create {}", dir.display()))?;
    let metadata = dir.symlink_metadata().with_context(|| format!("inspect {}", dir.display()))?;
    ensure!(metadata.is_dir() && metadata.permissions().mode() & 0o022 == 0,
        "{} must be a directory writable only by its owner", dir.display());
    let bin = dir.join(format!("matte-{hash:016x}"));
    if bin.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0 && m.permissions().mode() & 0o122 == 0o100) {
        return Ok((bin, None));
    }
    let tmp = compile_helper(&code, &dir)?;
    std::fs::rename(&tmp.0, &bin).context("install matte helper")?;
    Ok((bin, None))
}

fn compile_helper(code: &[u8], dir: &Path) -> Result<StagingFile> {
    // Compile the bytes used as the cache key, even if an update replaces matte.swift.
    let (src, mut file) = StagingFile::reserve(dir, "matte-source", ".swift", 0o600)?;
    file.write_all(code).context("stage matte source")?;
    drop(file);
    let (tmp, file) = StagingFile::reserve(dir, "matte-helper", ".tmp", 0o600)?;
    drop(file);
    // Swift's default module cache is outside HOME, even with an isolated HOME.
    let modules = tmp.0.with_extension("modules");
    std::fs::DirBuilder::new().mode(0o700).create(&modules)
        .with_context(|| format!("create Swift module cache {}", modules.display()))?;
    let modules = ModuleCache(modules);
    let status = Command::new("swiftc").args(["-O", "-suppress-warnings"]).arg(&src.0)
        .arg("-module-cache-path").arg(&modules.0).arg("-o").arg(&tmp.0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().context("run swiftc (install Xcode command line tools)")?;
    // Diagnostics can echo arbitrary environment values and local paths.
    ensure!(status.success(), "build matte helper: swiftc failed ({status}); check the Xcode command line tools");
    ensure!(tmp.0.metadata().context("inspect compiled matte helper")?.len() > 0, "swiftc did not write a matte helper");
    std::fs::set_permissions(&tmp.0, std::fs::Permissions::from_mode(0o700)).context("make matte helper executable")?;
    Ok(tmp)
}

/// Writes a person matte covering the nearest source frames at `from` through `to`, as FFV1 in Matroska, keeping each source frame's timestamp.
pub fn make_matte(repo_root: &Path, input: &Path, from: f64, to: f64, out: &Path, cancel: &Cancel) -> Result<Matte> {
    make_matte_with_mode(repo_root, input, from, to, out, cancel, MatteMode::default())
}

pub fn make_matte_with_mode(repo_root: &Path, input: &Path, from: f64, to: f64, out: &Path, cancel: &Cancel, mode: MatteMode) -> Result<Matte> {
    make_matte_with_subject(repo_root, input, from, to, out, cancel, mode, MatteSubject::Person)
}

pub fn make_matte_with_subject(repo_root: &Path, input: &Path, from: f64, to: f64, out: &Path, cancel: &Cancel, mode: MatteMode, subject: MatteSubject) -> Result<Matte> {
    make_subject_matte(repo_root, input, from, to, out, cancel, Subject::Video(mode), subject)
}

/// Segment the main foreground instance from the first frame of a normalized still.
pub fn make_still_matte(repo_root: &Path, input: &Path, out: &Path, cancel: &Cancel, mode: MatteMode) -> Result<Matte> {
    make_still_matte_with_subject(repo_root, input, out, cancel, mode, MatteSubject::Person)
}

pub fn make_still_matte_with_subject(repo_root: &Path, input: &Path, out: &Path, cancel: &Cancel, mode: MatteMode, subject: MatteSubject) -> Result<Matte> {
    make_subject_matte(repo_root, input, 0.0, 0.001, out, cancel, Subject::Still(mode), subject)
}

enum Subject {
    Video(MatteMode),
    Still(MatteMode),
}

fn make_subject_matte(repo_root: &Path, input: &Path, from: f64, to: f64, out: &Path, cancel: &Cancel, subject: Subject, kind: MatteSubject) -> Result<Matte> {
    let (mode, still) = match subject {
        Subject::Video(mode) => (mode, "0"),
        Subject::Still(mode) => (mode, "1"),
    };
    cancel.check()?;
    ensure!(from.is_finite() && to.is_finite() && from >= 0.0 && to > from, "matte range must be 0 <= from < to, got {from}..{to}");
    let info = crate::probe::probe(input)?.video.with_context(|| format!("{} has no video", input.display()))?;
    ensure!(info.width > 0 && info.height > 0, "matte source has no dimensions");
    // Vision renders into these output bounds independently of the source size.
    let (width, height, fps) = (info.width.max(2) & !1, info.height.max(2) & !1, info.avg_fps);
    ensure!(fps.is_finite() && fps > 0.0, "source has no frame rate");
    let index = crate::probe::pts_index(input)?;
    let time = |seconds: f64| plastic_core::time::Time((seconds * plastic_core::time::FLICKS_PER_SEC as f64).round() as i64);
    let first = index.nearest(time(from));
    let last = index.nearest(time(to));
    // The helper clips samples to its range; pass real frame boundaries, including the nearest end frame.
    let from = index.time(first).secs();
    let to = if last + 1 < index.len() { index.time(last + 1).secs() } else { index.time(last).secs() + 1.0 / fps };
    let timing = timing_commands(&index, first, last, fps)?;
    let timing_path = timing.0.to_str().context("matte timing path is not UTF-8")?.replace('\\', "\\\\").replace('\'', "'\\''").replace(':', "\\:");
    let filter = format!("sendcmd=f='{timing_path}',settb=1/1000000,setpts=0,format=yuv420p");
    let (bin, _temporary_helper) = helper(repo_root)?;
    cancel.check()?;
    let parent = out.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let (partial, file) = StagingFile::reserve(parent, "plastic-matte", ".mkv.partial", 0o666)?;
    drop(file);
    let mut vision = Worker(Command::new(&bin)
        .arg(input)
        .args([from.to_string(), to.to_string(), width.to_string(), height.to_string()])
        .env("PLASTIC_MATTE_FAST", if mode.fast { "1" } else { "0" })
        .env("PLASTIC_MATTE_OCCLUSION", if mode.occlusion { "1" } else { "0" })
        .env("PLASTIC_MATTE_STILL", still)
        .env("PLASTIC_MATTE_SUBJECT", kind.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start matte helper")?);
    let pipe = vision.0.stdout.take().context("matte helper stdout")?;
    // The compositor reads these luma samples as alpha. Keep the cached matte
    // lossless: VideoToolbox H.264 quantizes the edge even with the same PTS.
    let mut ffmpeg = Worker(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s"])
        .arg(format!("{width}x{height}"))
        .arg("-r")
        .arg(format!("{fps}"))
        .args(["-i", "pipe:0", "-vf", &filter, "-fps_mode", "passthrough", "-enc_time_base", "1:1000000", "-c:v", "ffv1", "-f", "matroska"])
        .arg(&partial.0)
        .stdin(Stdio::from(pipe))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("start ffmpeg for the matte")?);
    let read_all = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = r.read_to_string(&mut s);
            s
        })
    };
    let vision_err = read_all(Box::new(vision.0.stderr.take().context("helper stderr")?));
    let ffmpeg_err = read_all(Box::new(ffmpeg.0.stderr.take().context("ffmpeg stderr")?));
    let status = (|| -> Result<_> {
        loop {
            cancel.check()?;
            let (v, f) = (vision.0.try_wait()?, ffmpeg.0.try_wait()?);
            if v.is_some_and(|s| !s.success()) || f.is_some_and(|s| !s.success()) {
                break Ok(false);
            }
            if v.is_some() && f.is_some() {
                break Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    })();
    drop(ffmpeg);
    drop(vision);
    let (verr, ferr) = (vision_err.join().unwrap_or_default(), ffmpeg_err.join().unwrap_or_default());
    if !status? {
        bail!("matte failed: {}{}", verr.trim(), ferr.trim());
    }
    let matte = parse_report(&verr)?;
    ensure!(matte.frames == last - first + 1, "matte helper returned {} frames, expected {}", matte.frames, last - first + 1);
    cancel.check()?;
    std::fs::rename(&partial.0, out).with_context(|| format!("write {}", out.display()))?;
    Ok(matte)
}

fn parse_report(stderr: &str) -> Result<Matte> {
    let line = stderr.lines().rev().find(|l| l.starts_with("first ")).context("matte helper gave no report")?;
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.as_slice() {
        ["first", first, "frames", n, tail @ ..] => {
            let frames: usize = n.parse()?;
            ensure!(frames > 0, "no frames in the matte range");
            let subject_frames = match tail {
                [] => None,
                ["subjects", n] => Some(n.parse()?),
                _ => bail!("bad matte report: {line}"),
            };
            ensure!(subject_frames.is_none_or(|n| n <= frames), "bad subject frame count");
            Ok(Matte { first: first.parse()?, frames, subject_frames })
        }
        _ => bail!("bad matte report: {line}"),
    }
}

/// Premultiplied RGBA of an NV12 frame (BT.709 video range, as the compositor converts it) with alpha from a matte's luma.
/// The matte may be any size; it is sampled nearest-neighbour. `invert` keeps the background instead of the person.
pub fn nv12_with_matte(nv12: &[u8], w: u32, h: u32, matte: &[u8], mw: u32, mh: u32, invert: bool) -> Vec<u8> {
    nv12_with_matte_rgb(nv12, (w, h), matte, (mw, mh), invert, |y, cb, cr| {
        let yy = (f32::from(y) - 16.0) / 219.0;
        let cb = (f32::from(cb) - 128.0) / 224.0;
        let cr = (f32::from(cr) - 128.0) / 224.0;
        [yy + 1.5748 * cr, yy - 0.1873 * cb - 0.4681 * cr, yy + 1.8556 * cb]
    })
}

/// Premultiplied SDR-tonemapped RGBA of an 8-bit BT.2020 HLG NV12 frame with alpha from a matte's luma.
/// Matches the SDR compositor's `hlg_to_working` tone map. `invert` keeps the background instead of the person.
pub fn hlg_nv12_with_matte(nv12: &[u8], w: u32, h: u32, matte: &[u8], mw: u32, mh: u32, invert: bool) -> Vec<u8> {
    nv12_with_matte_rgb(nv12, (w, h), matte, (mw, mh), invert, hlg_ycbcr_to_sdr_rgb)
}

fn nv12_with_matte_rgb(
    nv12: &[u8],
    size: (u32, u32),
    matte: &[u8],
    matte_size: (u32, u32),
    invert: bool,
    to_rgb: impl Fn(u8, u8, u8) -> [f32; 3],
) -> Vec<u8> {
    let (w, h, mw, mh) = (size.0 as usize, size.1 as usize, matte_size.0 as usize, matte_size.1 as usize);
    let uv = &nv12[w * h..];
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let my = (y * mh / h).min(mh - 1);
        for x in 0..w {
            let mx = (x * mw / w).min(mw - 1);
            let mut a = ((f32::from(matte[my * mw + mx]) - 16.0) / 219.0).clamp(0.0, 1.0);
            if invert {
                a = 1.0 - a;
            }
            let ci = (y / 2) * w + (x / 2) * 2;
            let rgb = to_rgb(nv12[y * w + x], uv[ci], uv[ci + 1]);
            let o = (y * w + x) * 4;
            for (k, c) in rgb.into_iter().enumerate() {
                out[o + k] = (c.clamp(0.0, 1.0) * a * 255.0).round() as u8;
            }
            out[o + 3] = (a * 255.0).round() as u8;
        }
    }
    out
}

fn hlg_ycbcr_to_sdr_rgb(y: u8, cb: u8, cr: u8) -> [f32; 3] {
    const HLG_A: f32 = 0.17883277;
    const HLG_B: f32 = 0.28466892;
    const HLG_C: f32 = 0.559_910_7;
    const REF_WHITE: f32 = 0.203;
    const SDR_GAIN: f32 = 0.65;
    const SDR_KNEE: f32 = 0.55;
    const HLG_PEAK: f32 = 1.9427;

    let y = (f32::from(y) * 4.0 - 64.0) / 876.0;
    let cb = (f32::from(cb) * 4.0 - 512.0) / 896.0;
    let cr = (f32::from(cr) * 4.0 - 512.0) / 896.0;
    let e = [y + 1.4746 * cr, y - 0.16455 * cb - 0.57135 * cr, y + 1.8814 * cb];
    let s = e.map(|c| {
        let v = c.clamp(0.0, 1.0);
        if v <= 0.5 { v * v / 3.0 } else { (((v - HLG_C) / HLG_A).exp() + HLG_B) / 12.0 }
    });
    let ys = 0.2627 * s[0] + 0.6780 * s[1] + 0.0593 * s[2];
    let ootf = ys.max(1e-7).powf(0.2);
    let d = [s[0] * ootf, s[1] * ootf, s[2] * ootf];
    let r = 1.660491 * d[0] - 0.587641 * d[1] - 0.072850 * d[2];
    let g = -0.124550 * d[0] + 1.132_9 * d[1] - 0.008349 * d[2];
    let b = -0.018151 * d[0] - 0.100579 * d[1] + 1.118_73 * d[2];
    let mut w_rgb = [r, g, b].map(|c| (c / REF_WHITE).max(0.0).powf(1.0 / 2.4) * SDR_GAIN);
    let mx = w_rgb[0].max(w_rgb[1]).max(w_rgb[2]);
    if mx > SDR_KNEE {
        let x = mx - SDR_KNEE;
        let f = (SDR_KNEE + x / (1.0 + x * (1.0 / (1.0 - SDR_KNEE) - 1.0 / (HLG_PEAK * SDR_GAIN - SDR_KNEE)))).min(1.0);
        let scale = f / mx;
        for c in &mut w_rgb {
            *c *= scale;
        }
    }
    w_rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CacheTest(PathBuf);

    impl CacheTest {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("plastic-matte-{name}-{}", std::process::id()));
            std::fs::create_dir(&dir).unwrap();
            let test = Self(dir);
            std::fs::create_dir_all(test.0.join("tools/matte")).unwrap();
            test.source("old");
            let compiler = test.0.join("swiftc");
            std::fs::write(&compiler, r#"#!/bin/sh
set -eu
src=$3
for TEST_OUTPUT do :; done
if [ "${TEST_CONCURRENT:-}" = 1 ]; then
    [ "${4:-}" = "-module-cache-path" ]
    case "$5" in
        "$HOME/Library/Caches/plastic/matte/"*) ;;
        *) exit 24 ;;
    esac
    [ -d "$5" ] && [ ! -L "$5" ]
    [ "$(/usr/bin/stat -f %Lp "$5")" = 700 ]
    # Both compilers overlap. Opening the same cache twice must fail here.
    /bin/mkdir "$5/in-use"
    : > "$HOME/build.$$"
    n=0
    while set -- "$HOME"/build.*; [ "$#" -lt 2 ]; do
        n=$((n+1))
        [ "$n" -lt 250 ] || exit 23
        /bin/sleep 0.02
    done
fi
if [ -n "${TEST_NEXT_SOURCE:-}" ]; then
    /bin/cp "$TEST_NEXT_SOURCE" tools/matte/matte.swift
fi
/bin/cp "$src" "$TEST_OUTPUT"
"#).unwrap();
            std::fs::set_permissions(compiler, std::fs::Permissions::from_mode(0o755)).unwrap();
            test
        }

        fn source(&self, report: &str) {
            std::fs::write(self.0.join("tools/matte/matte.swift"), format!("#!/bin/sh\nprintf {report}")).unwrap();
        }

        fn child(&self, report: &str) -> Command {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.current_dir(&self.0).env("HOME", &self.0).env("TMPDIR", &self.0).env("PATH", &self.0)
                .env("TEST_REPORT", report).args(["--exact", "matte::tests::helper_cache_child", "--ignored"])
                .stdout(Stdio::piped()).stderr(Stdio::piped());
            cmd
        }

        fn cache(&self) -> PathBuf {
            self.0.join("Library/Caches/plastic/matte")
        }
    }

    impl Drop for CacheTest {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[ignore = "run by the cache tests in a subprocess with an isolated environment"]
    fn helper_cache_child() {
        let Ok(expected) = std::env::var("TEST_REPORT") else { return };
        let (helper, temporary) = helper(Path::new(".")).unwrap();
        let out = Command::new(&helper).output().unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, expected.as_bytes());
        if std::env::var_os("TEST_TEMPORARY").is_some() {
            assert_eq!(helper.parent().unwrap(), std::env::temp_dir().canonicalize().unwrap());
            drop(temporary);
            assert!(!helper.exists());
        }
    }

    fn helper_passed(result: std::process::Output) {
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
    }

    #[test]
    fn gui_fix3_matte_build_reports_status_without_compiler_output() {
        let test = CacheTest::new("gui-fix3-diagnostics");
        for compiler in ["exit 67", "printf '%s\n' \"$TEST_SECRET\"; printf '%s\n' \"$HOME\" >&2; exit 67"] {
            std::fs::write(test.0.join("swiftc"), format!("#!/bin/sh\nset -eu\n{compiler}\n")).unwrap();
            let output = test.child("unused").env("TEST_SECRET", "private-value-not-for-logs").output().unwrap();
            assert!(!output.status.success());
            let message = String::from_utf8_lossy(&output.stdout);
            assert!(message.contains("exit status: 67") && message.contains("check the Xcode command line tools"), "{message}");
            for stream in [&output.stdout, &output.stderr] {
                let log = String::from_utf8_lossy(stream);
                assert!(!log.contains("private-value-not-for-logs"));
                assert!(!log.contains(test.0.to_str().unwrap()));
            }
            assert_eq!(std::fs::read_dir(test.cache()).unwrap().count(), 0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn gui_fix3_matte_build_uses_a_cache_inside_sandbox() {
        let test = CacheTest::new("gui-fix3-sandbox");
        std::fs::write(test.0.join("tools/matte/matte.swift"),
            "import Vision\nprint(\"vision\", terminator: \"\")\n").unwrap();
        let conf = Command::new("/usr/bin/getconf").arg("DARWIN_USER_CACHE_DIR").output().unwrap();
        assert!(conf.status.success());
        let default_cache = Path::new(std::str::from_utf8(&conf.stdout).unwrap().trim())
            .canonicalize().unwrap().join("clang/ModuleCache");
        let path = serde_json::to_string(&default_cache).unwrap();
        let sandbox = format!("(version 1)(allow default)(deny file-read* file-write* (subpath {path}))");
        let result = Command::new("/usr/bin/sandbox-exec").args(["-p", &sandbox])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "matte::tests::helper_cache_child", "--ignored"])
            .current_dir(&test.0).env("HOME", &test.0).env("TMPDIR", &test.0)
            .env("PATH", "/usr/bin:/bin").env("TEST_REPORT", "vision")
            .output().unwrap();
        helper_passed(result);
        assert_eq!(std::fs::read_dir(test.cache()).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_matte_builds_publish_an_executable_and_rebuild_bad_cache_entries() {
        let test = CacheTest::new("concurrent");
        let first = test.child("old").env("TEST_CONCURRENT", "1").spawn().unwrap();
        let second = test.child("old").env("TEST_CONCURRENT", "1").spawn().unwrap();
        helper_passed(first.wait_with_output().unwrap());
        helper_passed(second.wait_with_output().unwrap());
        let mut files = std::fs::read_dir(test.cache()).unwrap();
        let bin = files.next().unwrap().unwrap().path();
        assert!(files.next().is_none(), "staged files survived");
        assert_eq!(bin.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o600)).unwrap();
        helper_passed(test.child("old").output().unwrap());
        assert_eq!(bin.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::set_permissions(test.cache(), std::fs::Permissions::from_mode(0o777)).unwrap();
        let denied = test.child("old").output().unwrap();
        assert!(!denied.status.success());
        assert!(String::from_utf8_lossy(&denied.stdout).contains("writable only by its owner"));
    }

    #[test]
    fn matte_cache_keys_the_source_that_was_actually_compiled() {
        let test = CacheTest::new("source");
        let next = test.0.join("new.swift");
        std::fs::write(&next, "#!/bin/sh\nprintf new").unwrap();
        helper_passed(test.child("old").env("TEST_NEXT_SOURCE", &next).output().unwrap());
        helper_passed(test.child("new").output().unwrap());
        test.source("old");
        std::fs::remove_file(test.0.join("swiftc")).unwrap();
        helper_passed(test.child("old").output().unwrap());
    }

    #[test]
    fn matte_with_no_absolute_home_runs_a_temporary_helper_and_removes_it() {
        let test = CacheTest::new("no-home");
        helper_passed(test.child("old").env_remove("HOME").env("TEST_TEMPORARY", "1").output().unwrap());
        helper_passed(test.child("old").env("HOME", "relative").env("TEST_TEMPORARY", "1").output().unwrap());
        assert!(!test.0.join("relative").exists());
        assert!(!test.0.join("plastic-matte").exists());
    }

    #[test]
    fn matte_preserves_irregular_source_timestamps_and_boundary_frames() {
        let dir = std::env::temp_dir().join(format!("plastic-matte-review-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("vfr.mov");
        let made = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=64x32:rate=10:duration=0.5", "-vf",
                "setpts=if(lt(N\\,2)\\,N\\,2+(N-2)*3)", "-fps_mode", "vfr", "-c:v", "libx264", "-bf", "0",
            ])
            .arg(&input)
            .status()
            .unwrap();
        assert!(made.success());
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let out = dir.join("matte.mkv");
        let default_mode = std::fs::File::create(dir.join("mode-check")).unwrap()
            .metadata().unwrap().permissions().mode() & 0o777;
        let report = make_matte(&repo, &input, 0.001, 0.65, &out, &Cancel::new()).unwrap();
        assert_eq!(report.first, 0.0);
        assert_eq!(out.metadata().unwrap().permissions().mode() & 0o777, default_mode);
        let mask = crate::probe::pts_index(&out).unwrap();
        assert_eq!(mask.len(), 5);
        for (i, expected) in [0.0, 0.1, 0.2, 0.5, 0.8].into_iter().enumerate() {
            assert!((mask.time(i).secs() - expected).abs() <= 0.001, "frame {i} expected {expected}, got {}", mask.time(i).secs());
        }
        let report = make_matte(&repo, &input, 0.11, 0.65, &out, &Cancel::new()).unwrap();
        assert_eq!(report.first, 0.1);
        let mask = crate::probe::pts_index(&out).unwrap();
        assert_eq!(mask.len(), 4);
        for (i, expected) in [0.0, 0.1, 0.4, 0.7].into_iter().enumerate() {
            assert!((mask.time(i).secs() - expected).abs() <= 0.001, "trimmed frame {i}: {}", mask.time(i).secs());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn matte_luma_becomes_alpha() {
        // 2x2 NV12 white (Y 235, neutral chroma); matte: left column person, right column background.
        let nv12 = [235, 235, 235, 235, 128, 128];
        let matte = [235, 16, 235, 16];
        let px = nv12_with_matte(&nv12, 2, 2, &matte, 2, 2, false);
        assert_eq!(&px[0..4], &[255, 255, 255, 255]);
        assert_eq!(&px[4..8], &[0, 0, 0, 0]);
        let inv = nv12_with_matte(&nv12, 2, 2, &matte, 2, 2, true);
        assert_eq!(&inv[0..4], &[0, 0, 0, 0]);
        assert_eq!(&inv[4..8], &[255, 255, 255, 255]);
    }

    #[test]
    fn hlg_nv12_with_matte_tone_maps_like_sdr_compositor() {
        let solid = |y: u8, cb: u8, cr: u8| [y, y, y, y, cb, cr];
        let opaque = [235, 235, 235, 235];

        let black = hlg_nv12_with_matte(&solid(16, 128, 128), 2, 2, &opaque, 2, 2, false);
        assert_eq!(&black[0..4], &[0, 0, 0, 255]);

        let ref_white = hlg_nv12_with_matte(&solid(180, 128, 128), 2, 2, &opaque, 2, 2, false);
        for c in &ref_white[0..3] {
            assert!(c.abs_diff(164) <= 2, "expected ~164, got {:?}", &ref_white[0..4]);
        }
        assert_eq!(ref_white[0], ref_white[1]);
        assert_eq!(ref_white[1], ref_white[2]);
        assert_eq!(ref_white[3], 255);
        let bt709 = nv12_with_matte(&solid(180, 128, 128), 2, 2, &opaque, 2, 2, false);
        assert!(bt709[0] > ref_white[0] + 20, "HLG ref white should differ from BT.709 ({} vs {})", ref_white[0], bt709[0]);

        let peak = hlg_nv12_with_matte(&solid(235, 128, 128), 2, 2, &opaque, 2, 2, false);
        assert!(peak[0] >= 250 && peak[0] == peak[1] && peak[1] == peak[2] && peak[3] == 255, "{:?}", &peak[0..4]);

        let matte = [235, 16, 235, 16];
        let inv = hlg_nv12_with_matte(&solid(180, 128, 128), 2, 2, &matte, 2, 2, true);
        assert_eq!(&inv[0..4], &[0, 0, 0, 0]);
        assert_eq!(&inv[4..8], &ref_white[0..4]);

        let red_rgb = hlg_ycbcr_to_sdr_rgb(74, 97, 240);
        assert!(red_rgb.iter().all(|c| (0.0..=1.0).contains(c)), "{red_rgb:?}");
        let red = hlg_nv12_with_matte(&solid(74, 97, 240), 2, 2, &opaque, 2, 2, false);
        assert_eq!(&red[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn report_parses_and_rejects_empty() {
        assert_eq!(parse_report("x\nfirst 300.0333 frames 61\n").unwrap(), Matte { first: 300.0333, frames: 61, subject_frames: None });
        assert!(parse_report("first -1.0 frames 0").is_err());
        assert!(parse_report("nothing").is_err());
    }

    fn draw_apple(rgb: &mut [u8], w: usize, h: usize, cx: f64, cy: f64, scale: f64) {
        let ellipse = |x: f64, y: f64, ox: f64, oy: f64, rx: f64, ry: f64| {
            ((x - (cx + ox * scale)) / (rx * scale)).hypot((y - (cy + oy * scale)) / (ry * scale))
        };
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f64, y as f64);
                let body = ellipse(xf, yf, -17.0, 1.0, 32.0, 42.0)
                    .min(ellipse(xf, yf, 17.0, 2.0, 32.0, 44.0));
                let shine = (-ellipse(xf, yf, -19.0, -24.0, 12.0, 17.0).powi(2)).exp();
                let stem_x = (xf - cx) - ((yf - (cy - 31.0 * scale)) / 4.0);
                let px = if (-3.0 * scale..3.0 * scale).contains(&stem_x)
                    && (cy - 54.0 * scale..cy - 31.0 * scale).contains(&yf)
                {
                    Some([72u8, 37, 13])
                } else if ellipse(xf - (cy - yf) * 0.25, yf, 12.0, -44.0, 20.0, 7.0) < 1.0 {
                    Some([52, 111, 21])
                } else if body < 1.0 {
                    Some([
                        (132.0 + 60.0 * (1.0 - body) + 56.0 * shine).round() as u8,
                        (15.0 + 50.0 * shine).round() as u8,
                        (26.0 + 45.0 * shine).round() as u8,
                    ])
                } else {
                    None
                };
                if let Some(color) = px {
                    let i = (y * w + x) * 3;
                    rgb[i..i + 3].copy_from_slice(&color);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn object_matte_tracks_main_instance_without_flickering_and_rejects_empty() {
        let dir = std::env::temp_dir().join(format!("plastic-matte-object-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (320usize, 180usize);
        let raw_path = dir.join("two-apples.rgb");
        let mut raw = Vec::with_capacity(w * h * 3 * 4);
        // Frame 0: Apple A centered at x=165 (scale 0.85), Apple B on left edge x=55 (scale 0.85).
        // Frames 1..3: Apple A shifts right slightly and stays smaller while Apple B grows larger.
        // Overlap tracking must keep the matte locked to Apple A across all 4 frames.
        let frames_spec = [
            ((165.0, 95.0, 0.85), (52.0, 95.0, 0.82)),
            ((175.0, 95.0, 0.82), (56.0, 95.0, 0.98)),
            ((185.0, 95.0, 0.80), (60.0, 95.0, 1.05)),
            ((195.0, 95.0, 0.80), (64.0, 95.0, 1.10)),
        ];
        for (a, b) in frames_spec {
            let mut frame = [57u8, 123, 176].repeat(w * h);
            draw_apple(&mut frame, w, h, b.0, b.1, b.2);
            draw_apple(&mut frame, w, h, a.0, a.1, a.2);
            raw.extend_from_slice(&frame);
        }
        std::fs::write(&raw_path, raw).unwrap();
        let video = dir.join("two-apples.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pixel_format", "rgb24",
                "-video_size", "320x180", "-framerate", "8", "-i",
            ])
            .arg(&raw_path)
            .args(["-c:v", "libx264", "-crf", "12", "-pix_fmt", "yuv420p", "-threads", "1"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(status.success());

        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let obj_out = dir.join("object.mkv");
        let report = make_matte_with_subject(
            &repo, &video, 0.0, 0.5, &obj_out, &Cancel::new(), MatteMode::default(), MatteSubject::Object,
        ).unwrap();
        assert_eq!(report.frames, 4);

        let decoded = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&obj_out)
            .args(["-pix_fmt", "gray", "-f", "rawvideo", "-threads", "1", "-"])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        let (masks, tail) = decoded.stdout.as_chunks::<{ 320 * 180 }>();
        assert!(tail.is_empty() && masks.len() == 4);
        for (i, ((ax, ay, _), (bx, by, _))) in frames_spec.iter().enumerate() {
            let a_px = masks[i][(*ay as usize) * w + (*ax as usize)];
            let b_px = masks[i][(*by as usize) * w + (*bx as usize)];
            let bg_px = masks[i][15 * w + 160];
            assert!(a_px >= 200, "frame {i}: tracked apple A lost ({a_px}), B={b_px}");
            assert!(b_px <= 30, "frame {i}: flickered onto apple B ({b_px}), A={a_px}");
            assert!(bg_px <= 30, "frame {i}: background not clear ({bg_px})");
        }

        // Solid color clip with no foreground object must fail cleanly instead of making an empty matte.
        let blank = dir.join("blank.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi",
                "-i", "color=c=0x397bb0:s=320x180:r=8:d=0.25",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1",
            ])
            .arg(&blank)
            .status()
            .unwrap();
        assert!(status.success());
        let empty_out = dir.join("empty.mkv");
        let err = make_matte_with_subject(
            &repo, &blank, 0.0, 0.25, &empty_out, &Cancel::new(), MatteMode::default(), MatteSubject::Object,
        ).unwrap_err();
        assert!(format!("{err:#}").contains("no foreground object found"), "{err:#}");
        assert!(!empty_out.exists(), "failed object matte must not create output file");

        std::fs::remove_dir_all(dir).unwrap();
    }
}
