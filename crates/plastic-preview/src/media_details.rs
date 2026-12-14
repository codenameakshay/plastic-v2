use gpui::RenderImage;
use plastic_core::model::{Content, Item};
use plastic_core::time::Time;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::timeline::View;

const SAMPLE_RATE: usize = 8_000;
const BIN_SAMPLES: usize = SAMPLE_RATE / 50;
pub const MAX_PEAKS: usize = 131_072;
pub const PEAK_FILE_LIMIT: u64 = 3 * 1024 * 1024;
pub const FILM_CAPACITY: usize = 512;
const CARD_WAVE_COLUMNS: usize = 48;

pub struct Peaks {
    pub bins_per_level: usize,
    pub levels: Vec<f32>,
}

impl Peaks {
    pub fn valid(&self) -> bool {
        self.bins_per_level.is_power_of_two() && self.bins_per_level <= 1 << 24 && !self.levels.is_empty()
            && self.levels.len() <= MAX_PEAKS
            && self.levels.iter().all(|v| (0. ..=1.).contains(v))
    }

    pub fn fit(&mut self, limit: usize) {
        while self.levels.len() > limit {
            let mut len = 0;
            for n in (0..self.levels.len()).step_by(2) {
                self.levels[len] = self.levels[n].max(self.levels.get(n + 1).copied().unwrap_or(0.));
                len += 1;
            }
            self.levels.truncate(len);
            self.bins_per_level *= 2;
        }
        self.levels.shrink_to_fit();
    }
}

#[derive(Default)]
pub struct Envelope {
    pyramid: Vec<Vec<f32>>,
    bins_per_level: usize,
    card_wave: Option<[f32; CARD_WAVE_COLUMNS]>,
}

impl Envelope {
    pub fn new(peaks: Peaks) -> Self {
        if peaks.levels.is_empty() {
            return Self::default();
        }
        let mut card_wave = std::array::from_fn(|n| {
            let lo = n * peaks.levels.len() / CARD_WAVE_COLUMNS;
            let hi = ((n + 1) * peaks.levels.len() / CARD_WAVE_COLUMNS).max(lo + 1);
            let bins = &peaks.levels[lo..hi];
            (bins.iter().map(|level| level * level).sum::<f32>() / bins.len() as f32).sqrt()
        });
        // Isolated peaks flatten minute-long columns. Use their RMS and
        // keep a normalization floor so near-silence still looks quiet.
        let scale = card_wave.iter().copied().fold(0.25, f32::max);
        card_wave.iter_mut().for_each(|level| *level /= scale);
        let mut pyramid = vec![peaks.levels];
        while let Some(layer) = pyramid.last().filter(|layer| layer.len() > 1) {
            pyramid.push(
                layer
                    .chunks(2)
                    .map(|pair| pair.iter().copied().fold(0., f32::max))
                    .collect(),
            );
        }
        Self { pyramid, bins_per_level: peaks.bins_per_level, card_wave: Some(card_wave) }
    }

    pub fn card_wave(&self) -> [f32; CARD_WAVE_COLUMNS] {
        self.card_wave.unwrap_or([0.; CARD_WAVE_COLUMNS])
    }

    pub fn len(&self) -> usize {
        self.pyramid.first().map_or(0, Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.pyramid.is_empty()
    }

    pub fn between(&self, lo: f64, hi: f64) -> f32 {
        let bin_hz = (SAMPLE_RATE / BIN_SAMPLES) as f64 / self.bins_per_level.max(1) as f64;
        let lo = (lo * bin_hz).floor() as usize;
        let hi = (hi * bin_hz).ceil() as usize;
        self.peak(lo, hi.max(lo.saturating_add(1)))
    }

    pub fn peak(&self, mut lo: usize, hi: usize) -> f32 {
        let hi = hi.min(self.len());
        let mut peak = 0f32;
        while lo < hi {
            let layer = (usize::BITS - 1 - (hi - lo).leading_zeros()).min(lo.trailing_zeros());
            peak = peak.max(self.pyramid[layer as usize][lo >> layer]);
            lo += 1 << layer;
        }
        peak
    }
}

pub struct DetailDisk {
    pub root: PathBuf,
    limit: u64,
    total: u64,
    entries: BTreeMap<PathBuf, u64>,
    age: VecDeque<PathBuf>,
}

impl DetailDisk {
    pub fn new(root: PathBuf, limit: u64) -> Self {
        let mut disk = Self { root, limit, total: 0, entries: BTreeMap::new(), age: VecDeque::new() };
        if let Ok(entries) = std::fs::read_dir(&disk.root) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let Some((key, suffix)) = name.split_at_checked(12) else { continue };
                if key.bytes().all(|b| b.is_ascii_hexdigit())
                    && (matches!(suffix, ".png" | "-hlg.png" | ".json" | ".peaks.json")
                        || suffix.strip_prefix('-')
                            .and_then(|s| s.strip_suffix("-hlg.png").or_else(|| s.strip_suffix(".png")))
                            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
                {
                    disk.record(entry.path());
                }
            }
        }
        disk
    }

    pub fn record(&mut self, path: PathBuf) {
        let Ok(metadata) = path.symlink_metadata() else { return };
        if !metadata.is_file() {
            return;
        }
        let bytes = metadata.len();
        self.total += bytes;
        if let Some(old) = self.entries.insert(path.clone(), bytes) {
            self.total -= old;
            self.age.retain(|p| p != &path);
        }
        self.age.push_back(path);
        while self.total > self.limit || self.entries.len() > 8_192 {
            let Some(old) = self.age.pop_front() else { break };
            let _ = std::fs::remove_file(&old);
            self.total -= self.entries.remove(&old).unwrap_or(0);
        }
    }
}

pub fn read_cache(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilmKey {
    pub fingerprint: String,
    pub millis: i64,
}

pub fn film_times(view: View, item: &Item, x: f32, width: f32, tile: f32) -> impl Iterator<Item = i64> {
    let video = match item.content {
        Content::Video { src_in, speed, .. } if width >= 18. => Some((src_in, speed)),
        _ => None,
    };
    let start = item.start;
    let end = item.end;
    video.into_iter().flat_map(move |(src_in, speed)| {
        (0..((width / tile).ceil() as usize).min(36)).map(move |n| {
            let center = (n as f32 * tile + tile / 2.).min(width - 1.);
            let at = Time::from_secs_ms(view.secs_at(x + center)).clamp(start, end);
            let source = plastic_core::motion::source_time(speed, src_in, start, end, at);
            let mut millis = (source.secs() * 1_000.).floor() as i64;
            if !speed.reverse && speed.source_end == Some(source) && source > src_in {
                millis = millis.saturating_sub(1);
            }
            millis.max(0)
        })
    })
}

pub fn fill_film_tiles<T: Clone>(frames: Vec<Option<T>>, poster: Option<T>) -> Vec<T> {
    let fallback = frames.iter().find_map(|image| image.as_ref()).cloned().or(poster);
    match fallback {
        Some(fallback) => frames.into_iter().map(|image| image.unwrap_or_else(|| fallback.clone())).collect(),
        None => Vec::new(),
    }
}

#[test]
fn filmstrip_repeats_a_real_frame_until_each_tile_is_ready() {
    assert_eq!(fill_film_tiles(vec![None, Some("12s"), None, Some("16s")], Some("poster")),
        ["12s", "12s", "12s", "16s"]);
    assert_eq!(fill_film_tiles(vec![None, None, None], Some("poster")), ["poster"; 3]);
}

type FilmResult = (FilmKey, Option<Arc<RenderImage>>, bool);

#[derive(Default)]
struct DecodeGate {
    blocked: bool,
    cancelled: bool,
    child: Option<Child>,
}

#[derive(Clone, Default)]
pub struct Decoder(Arc<Mutex<DecodeGate>>);

impl Decoder {
    pub fn block(&self, blocked: bool) {
        let mut gate = self.0.lock().expect("media decode gate");
        gate.blocked = blocked;
        if blocked && let Some(child) = gate.child.as_mut() {
            let _ = child.kill();
            gate.cancelled = true;
        }
    }

    pub fn blocked(&self) -> bool {
        self.0.lock().expect("media decode gate").blocked
    }

    pub fn run<T>(&self, cmd: &mut Command, read: impl FnOnce(std::process::ChildStdout) -> std::io::Result<T>) -> (Option<T>, bool) {
        let mut state = self.0.lock().expect("media decode gate");
        if state.blocked {
            return (None, true);
        }
        let Ok(mut child) = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
            return (None, false);
        };
        let stdout = child.stdout.take();
        state.cancelled = false;
        state.child = Some(child);
        drop(state);

        let output = stdout.and_then(|stdout| read(stdout).ok());
        let (ok, cancelled) = loop {
            let mut state = self.0.lock().expect("media decode gate");
            match state.child.as_mut().expect("active media decoder").try_wait() {
                Ok(None) => {}
                result => {
                    state.child = None;
                    break (result.is_ok_and(|status| status.is_some_and(|status| status.success())), state.cancelled);
                }
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(2));
        };
        (if ok && !cancelled { output } else { None }, cancelled)
    }
}

pub struct Filmstrips {
    decoder: Decoder,
    jobs: Option<mpsc::Sender<(FilmKey, PathBuf)>>,
    results: mpsc::Receiver<FilmResult>,
    worker: Option<std::thread::JoinHandle<()>>,
    images: BTreeMap<FilmKey, Option<Arc<RenderImage>>>,
    age: VecDeque<FilmKey>,
    failures: BTreeMap<FilmKey, Instant>,
    busy: bool,
}

impl Filmstrips {
    pub fn new(root: PathBuf) -> Self {
        let decoder = Decoder::default();
        let worker = decoder.clone();
        let (jobs, queue) = mpsc::channel();
        let (output, results) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut disk = DetailDisk::new(root, 64 * 1024 * 1024);
            let mut hlg_sizes = HashMap::new();
            while let Ok((key, path)) = queue.recv() {
                let (image, cancelled) = film_frame(&mut disk, &worker, &mut hlg_sizes, &key, path);
                if output.send((key, image, cancelled)).is_err() {
                    break;
                }
            }
        });
        Self {
            decoder,
            jobs: Some(jobs),
            results,
            worker: Some(worker),
            images: BTreeMap::new(),
            age: VecDeque::new(),
            failures: BTreeMap::new(),
            busy: false,
        }
    }

    pub fn block(&self, blocked: bool) {
        self.decoder.block(blocked);
    }

    pub fn drain(&mut self, evict: impl FnOnce(Arc<RenderImage>)) -> bool {
        let Ok((key, image, cancelled)) = self.results.try_recv() else {
            return false;
        };
        self.busy = false;
        if cancelled {
            return false;
        }
        let mut changed = image.is_some();
        if !changed {
            self.failures.insert(key.clone(), Instant::now() + Duration::from_secs(15));
        }
        self.age.push_back(key.clone());
        self.images.insert(key, image);
        if self.age.len() > FILM_CAPACITY
            && let Some(old) = self.age.pop_front()
        {
            self.failures.remove(&old);
            if let Some(Some(image)) = self.images.remove(&old) {
                evict(image);
                changed = true;
            }
        }
        changed
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn request(&mut self, key: FilmKey, path: &Path) -> bool {
        self.request_at(key, path, Instant::now())
    }

    fn request_at(&mut self, key: FilmKey, path: &Path, now: Instant) -> bool {
        if self.busy || self.decoder.blocked() {
            return false;
        }
        if self.images.contains_key(&key) {
            if !self.failures.get(&key).is_some_and(|due| now >= *due) {
                return false;
            }
            self.failures.remove(&key);
            self.images.remove(&key);
            self.age.retain(|old| old != &key);
        }
        self.busy = self.jobs.as_ref().is_some_and(|jobs| jobs.send((key, path.to_owned())).is_ok());
        self.busy
    }

    pub fn image(&self, key: &FilmKey) -> Option<Arc<RenderImage>> {
        self.images.get(key)?.clone()
    }

}

impl Drop for Filmstrips {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl Filmstrips {
    pub(crate) fn stop_worker(&mut self) {
        self.block(true);
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn probe_hlg_size(path: &Path) -> Option<(u32, u32)> {
    if !path.is_file() {
        return None;
    }
    let video = plastic_media::probe::probe(path).ok()?.video?;
    (video.is_hlg() && video.width > 0 && video.height > 0).then_some((video.width, video.height))
}

pub(crate) fn extract_thumbnail_png(
    decoder: &Decoder,
    path: &Path,
    seek_millis: Option<u64>,
    max_w: u32,
    max_h: u32,
    crop: bool,
    hlg_size: Option<(u32, u32)>,
) -> (Option<Vec<u8>>, bool) {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-threads", "1"]);
    if let Some(millis) = seek_millis {
        cmd.arg("-ss").arg(format!("{}.{:03}", millis / 1000, millis % 1000));
    }
    cmd.arg("-i").arg(path);
    if let Some((vw, vh)) = hlg_size {
        if vw == 0 || vh == 0 || max_w < 2 || max_h < 2 {
            return (None, false);
        }
        let (tw, th, filter) = if crop {
            let (tw, th) = (max_w & !1, max_h & !1);
            (
                tw,
                th,
                format!("scale={tw}:{th}:force_original_aspect_ratio=increase,crop={tw}:{th},setsar=1"),
            )
        } else {
            let (w, h) = if u64::from(vw) * u64::from(max_h) >= u64::from(max_w) * u64::from(vh) {
                (max_w, (u64::from(vh) * u64::from(max_w) / u64::from(vw)) as u32)
            } else {
                ((u64::from(vw) * u64::from(max_h) / u64::from(vh)) as u32, max_h)
            };
            let (tw, th) = ((w & !1).max(2), (h & !1).max(2));
            (tw, th, format!("scale={tw}:{th}"))
        };
        cmd.args([
            "-an",
            "-frames:v",
            "1",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
            "-pix_fmt",
            "nv12",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let expected = tw as usize * th as usize * 3 / 2;
        let (nv12, cancelled) = decoder.run(&mut cmd, |mut stdout| {
            let mut bytes = Vec::with_capacity(expected);
            stdout.read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let Some(nv12) = nv12.filter(|bytes| bytes.len() == expected) else {
            return (None, cancelled);
        };
        let rgba = plastic_media::matte::hlg_nv12_with_matte(&nv12, tw, th, &[235], 1, 1, false);
        let mut png = Vec::new();
        let ok = image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &rgba,
            tw,
            th,
            image::ExtendedColorType::Rgba8,
        )
        .is_ok();
        return (ok.then_some(png), cancelled);
    }
    let filter = if crop {
        format!("scale={max_w}:{max_h}:force_original_aspect_ratio=increase,crop={max_w}:{max_h},setsar=1")
    } else {
        format!("scale={max_w}:{max_h}:force_original_aspect_ratio=decrease")
    };
    cmd.args([
        "-an",
        "-frames:v",
        "1",
        "-filter_threads",
        "1",
        "-vf",
        &filter,
        "-c:v",
        "png",
        "-threads",
        "1",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    decoder.run(&mut cmd, |mut stdout| {
        let mut bytes = Vec::new();
        if crop {
            stdout.take(256 * 1024).read_to_end(&mut bytes)?;
        } else {
            stdout.read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
}

type HlgSizeCache = HashMap<PathBuf, (String, Option<(u32, u32)>)>;

fn film_frame(
    disk: &mut DetailDisk,
    decoder: &Decoder,
    hlg_sizes: &mut HlgSizeCache,
    key: &FilmKey,
    path: PathBuf,
) -> (Option<Arc<RenderImage>>, bool) {
    if decoder.blocked() {
        return (None, true);
    }
    let cached = hlg_sizes
        .get(&path)
        .and_then(|(fingerprint, size)| (fingerprint == &key.fingerprint).then_some(*size));
    let hlg_size = match cached {
        Some(size) => size,
        None if path.is_file() => {
            let size = probe_hlg_size(&path);
            hlg_sizes.insert(path.clone(), (key.fingerprint.clone(), size));
            size
        }
        None => None,
    };
    let png = disk.root.join(if hlg_size.is_some() {
        format!("{}-{}-hlg.png", key.fingerprint, key.millis)
    } else {
        format!("{}-{}.png", key.fingerprint, key.millis)
    });
    if let Some(bytes) = read_cache(&png, 64 * 1024)
        && let Some(image) = render_png(&bytes)
    {
        return (Some(image), false);
    }
    let (bytes, cancelled) = extract_thumbnail_png(
        decoder,
        &path,
        Some(key.millis.max(0) as u64),
        96,
        54,
        false,
        hlg_size,
    );
    let Some(bytes) = bytes else { return (None, cancelled) };
    let image = render_png(&bytes);
    if image.is_some() && std::fs::create_dir_all(&disk.root).is_ok() {
        let tmp = png.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, &png))
            .is_err()
        {
            let _ = std::fs::remove_file(tmp);
        } else {
            disk.record(png);
        }
    }
    (image, cancelled)
}

pub fn render_png(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    render_png_with_limit(bytes, 128, 72)
}

pub(crate) fn render_png_with_limit(bytes: &[u8], width: u32, height: u32) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    reader.limits(limits);
    let mut rgba = reader.decode().ok()?.to_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(rgba)
    ])))
}

fn pcm_peaks(pcm: impl Read, limit: usize) -> std::io::Result<Peaks> {
    let mut pcm = BufReader::new(pcm);
    let mut chunk = Vec::with_capacity(BIN_SAMPLES * 2);
    let mut peaks = Peaks { bins_per_level: 1, levels: Vec::new() };
    let mut max = 0.;
    let mut bins = 0;
    loop {
        chunk.clear();
        if (&mut pcm)
            .take((BIN_SAMPLES * 2) as u64)
            .read_to_end(&mut chunk)?
            == 0
        {
            if bins != 0 {
                peaks.levels.push(max);
            }
            return Ok(peaks);
        }
        let peak = chunk
            .as_chunks::<2>()
            .0
            .iter()
            .map(|sample| i16::from_le_bytes(*sample).unsigned_abs())
            .max()
            .unwrap_or_default();
        max = f32::max(max, f32::from(peak) / 32768.);
        bins += 1;
        if bins == peaks.bins_per_level {
            peaks.levels.push(max);
            if peaks.levels.len() == limit {
                peaks.fit(limit / 2);
            }
            bins = 0;
            max = 0.;
        }
    }
}

pub fn decode_envelope(decoder: &Decoder, path: &Path) -> (Option<Peaks>, bool) {
    decoder.run(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-filter_threads",
            "1",
            "-ac",
            "1",
            "-af",
            "aresample=8000:async=1:first_pts=0",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ]), |stdout| pcm_peaks(stdout, MAX_PEAKS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_posters_do_not_extend_the_filmstrip_decode_budget() {
        let encode = |width, height| {
            let mut png = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(width, height).write_to(&mut png, image::ImageFormat::Png).unwrap();
            png.into_inner()
        };
        let poster = encode(224, 126);
        assert!(render_png(&poster).is_none());
        assert!(render_png_with_limit(&poster, 224, 126).is_some());
        assert!(render_png_with_limit(&encode(225, 126), 224, 126).is_none());
    }

    #[test]
    fn failed_thumbnail_still_invalidates_an_evicted_frame() {
        let (jobs, _) = mpsc::channel();
        let (send, results) = mpsc::channel();
        let key = |millis| FilmKey { fingerprint: "film".into(), millis };
        let capacity = FILM_CAPACITY as i64;
        let image = Arc::new(RenderImage::new(smallvec::smallvec![
            image::Frame::new(image::RgbaImage::new(1, 1))
        ]));
        let mut strips = Filmstrips {
            decoder: Decoder::default(), jobs: Some(jobs), results, worker: None, failures: BTreeMap::new(), busy: true,
            age: (0..capacity).map(key).collect(),
            images: (0..capacity).map(|n| (key(n), (n == 0).then(|| image.clone()))).collect(),
        };
        send.send((key(capacity), None, false)).unwrap();
        assert!(strips.drain(|dropped| assert!(Arc::ptr_eq(&dropped, &image))));
        assert!(strips.image(&key(0)).is_none());
    }

    fn test_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("plastic-details-{label}-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn disk_cache_evicts_only_generated_details_and_keeps_the_new_write() {
        let root = test_dir("disk-limit");
        let old = root.join("0123456789ab-1250.png");
        let new = root.join("0123456789ab.peaks.json");
        let unrelated = root.join("notes.txt");
        std::fs::write(&old, b"older").unwrap();
        std::fs::write(&unrelated, b"keep").unwrap();
        let mut disk = DetailDisk::new(root.clone(), 9);
        std::fs::write(&new, b"newer").unwrap();
        disk.record(new.clone());
        assert!(!old.exists());
        assert_eq!(std::fs::read(new).unwrap(), b"newer");
        assert_eq!(std::fs::read(unrelated).unwrap(), b"keep");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stopping_filmstrip_cache_joins_worker_and_rejects_queued_work() {
        let root = test_dir("film-stop");
        let cache = root.join("cache");
        let mut strips = Filmstrips::new(cache.clone());
        strips.block(true);
        strips.jobs.as_ref().unwrap().send((
            FilmKey { fingerprint: "0123456789ab".into(), millis: 0 },
            root.join("missing.mp4"),
        )).unwrap();

        strips.stop_worker();
        strips.stop_worker();

        assert!(strips.worker.is_none(), "worker must be joined at stop return");
        assert!(strips.jobs.is_none(), "stopped cache must not accept more work");
        assert!(!cache.exists(), "queued work must not create cache storage after stop");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn decoder_stops_in_flight_work_and_can_resume_after_playback() {
        use std::io::BufRead;
        let decoder = Decoder::default();
        let worker = decoder.clone();
        let (entered, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            worker.run(Command::new("/bin/sh").args(["-c", "echo started; exec /bin/sleep 30"]),
                |stdout| {
                    let mut stdout = BufReader::new(stdout);
                    let mut line = String::new();
                    stdout.read_line(&mut line)?;
                    entered.send(line).ok();
                    let mut end = String::new();
                    stdout.read_to_string(&mut end)?;
                    Ok(end)
                })
        });
        assert_eq!(started.recv_timeout(Duration::from_secs(2)).unwrap(), "started\n");
        decoder.block(true);
        assert_eq!(thread.join().unwrap(), (None, true));
        let try_decode = || {
            decoder.run(Command::new("/bin/echo").arg("thumb"), |mut stdout| {
                let mut text = String::new();
                stdout.read_to_string(&mut text)?;
                Ok(text)
            })
        };
        assert_eq!(try_decode(), (None, true));
        decoder.block(false);
        assert_eq!(try_decode(), (Some("thumb\n".into()), false));
    }

    #[test]
    fn filmstrip_retries_a_missing_frame_and_uses_the_recovered_image() {
        let root = test_dir("film-retry");
        let mut strips = Filmstrips::new(root.clone());
        let key = FilmKey { fingerprint: "0123456789ab".into(), millis: 0 };
        let path = root.join("does-not-exist.mp4");
        assert!(strips.request(key.clone(), &path));
        let result = strips.results.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(result.1.is_none());
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        let worker_results = std::mem::replace(&mut strips.results, rx);
        assert!(!strips.drain(|_| {}));
        strips.results = worker_results;
        assert!(!strips.request(key.clone(), &path));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([8, 16, 32, 255]))
            .save(root.join("0123456789ab-0.png")).unwrap();
        assert!(strips.request_at(key, &path, Instant::now() + Duration::from_secs(16)));
        let (_, image, cancelled) = strips.results.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!cancelled);
        assert_eq!(image.unwrap().as_bytes(0).unwrap(), [32, 16, 8, 255].repeat(4));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_first_rendered_film_frame_is_released_when_the_memory_cache_fills() {
        let root = test_dir("film-eviction");
        let mut strips = Filmstrips::new(root.clone());
        let (tx, results) = mpsc::channel();
        strips.results = results;
        let image = |colour| Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            image::RgbaImage::from_pixel(2, 2, image::Rgba([colour, 0, 0, 255])),
        )]));
        let first = image(1);
        let rest = image(2);
        let mut released = Vec::new();
        for n in 0..=FILM_CAPACITY {
            let key = FilmKey { fingerprint: "0123456789ab".into(), millis: n as i64 };
            let frame = if n == 0 { first.clone() } else { rest.clone() };
            tx.send((key, Some(frame), false)).unwrap();
            assert!(strips.drain(|image| released.push(image)));
        }
        assert!(matches!(released.as_slice(), [image] if Arc::ptr_eq(image, &first)));
        assert!(strips.image(&FilmKey { fingerprint: "0123456789ab".into(), millis: 0 }).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn filmstrip_samples_clip_source_not_media_start_or_timeline_position() {
        let mut item = Item {
            id: "v".into(),
            name: "v".into(),
            start: Time::from_millis(10000),
            end: Time::from_millis(14000),
            content: Content::Video {
                audio_source: None,
                media: "camera".into(),
                src_in: Time::from_millis(20000),
                audio: None,
                look: Default::default(),
                speed: plastic_core::model::Speed {
                    rate: 2.,
                    ..Default::default()
                },
            },
            hidden: false,
            z_index: 0.,
            unsupported: Default::default(),
        };
        let view = View {
            zoom: 40.,
            scroll: 10.,
        };
        let x = crate::theme::LABEL_W;
        assert_eq!(
            film_times(view, &item, x, 160., 40.).collect::<Vec<_>>(),
            [21000, 23000, 25000, 27000]
        );
        if let Content::Video { speed, .. } = &mut item.content {
            speed.reverse = true;
            speed.source_end = Some(Time::from_millis(28000));
        }
        assert_eq!(
            film_times(view, &item, x, 160., 40.).collect::<Vec<_>>(),
            [26999, 24999, 22999, 20999]
        );
        assert_eq!(film_times(view, &item, x + 40., 80., 40.).collect::<Vec<_>>(), [24999, 22999]);
    }

    #[test]
    fn pcm_envelope_keeps_silences_signed_peaks_and_the_partial_last_bin() {
        let samples = std::iter::repeat_n(0i16, BIN_SAMPLES)
            .chain([-16384])
            .chain(std::iter::repeat_n(1, BIN_SAMPLES - 1))
            .chain([8192]);
        let pcm: Vec<_> = samples.flat_map(i16::to_le_bytes).collect();
        let peaks = pcm_peaks(pcm.as_slice(), MAX_PEAKS).unwrap();
        assert_eq!(peaks.levels, [0., 0.5, 0.25]);
        let wave = Envelope::new(peaks);
        assert_eq!(wave.between(0., 0.02), 0.);
        assert_eq!(wave.between(0., 10.), 0.5);
        assert_eq!(wave.between(0.04, 10.), 0.25);
    }

    #[test]
    fn long_envelopes_keep_peaks_at_both_ends_when_they_coarsen() {
        let samples = (0..17).flat_map(|n| {
            let peak: i16 = match n { 0 => 16_384, 16 => 24_576, _ => 0 };
            std::iter::repeat_n(peak, BIN_SAMPLES)
        });
        let pcm: Vec<_> = samples.flat_map(i16::to_le_bytes).collect();
        let peaks = pcm_peaks(pcm.as_slice(), 4).unwrap();
        assert_eq!(peaks.levels, [0.5, 0., 0.75]);
        let wave = Envelope::new(peaks);
        assert_eq!(wave.between(0., 0.02), 0.5);
        assert_eq!(wave.between(0.18, 0.22), 0.);
        assert_eq!(wave.between(0.32, 0.34), 0.75);
    }

    #[test]
    fn hlg_thumbnail_is_tone_mapped_not_raw_ffmpeg() {
        let dir = test_dir("hlg-thumb");
        let clip = dir.join("hlg.mp4");
        let cfg = plastic_media::encode::EncoderConfig {
            width: 64,
            height: 64,
            fps: 30,
            audio: None,
            bitrate_mbps: 4,
            codec: plastic_media::encode::Codec::Hevc,
            out: clip.clone(),
            nv12: true,
            hlg: true,
        };
        let mut enc = plastic_media::encode::Encoder::spawn(&cfg).unwrap();
        let frame: Vec<u8> = std::iter::repeat_n(721u16, 64 * 64)
            .chain(std::iter::repeat_n(512u16, 64 * 32))
            .flat_map(|c| (c << 6).to_le_bytes())
            .collect();
        for _ in 0..10 {
            enc.write_frame(&frame).unwrap();
        }
        enc.finish().unwrap();

        let hlg_size = probe_hlg_size(&clip);
        let (png, cancelled) = extract_thumbnail_png(&Decoder::default(), &clip, None, 128, 72, false, hlg_size);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(hlg_size, Some((64, 64)));
        assert!(!cancelled);
        let png = png.expect("hlg thumbnail png");
        let decoded = image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png)
            .decode()
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (72, 72));
        let pixel = decoded.get_pixel(36, 36).0;
        for channel in &pixel[..3] {
            assert!(channel.abs_diff(164) <= 4, "expected tone-mapped HLG white ~164, got {pixel:?}");
        }
        assert_eq!(pixel[3], 255);
    }
}
