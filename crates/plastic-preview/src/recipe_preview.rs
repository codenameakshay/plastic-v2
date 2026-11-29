use crate::{
    audio_out::{AudioOut, EditorAudioLease},
    source_preview::{NativeFullscreen, can_toggle_source_fullscreen},
    to_bgra,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{RenderImage, Window};
use plastic_core::{
    model::{Canvas, Content, Gain, Item, Look, Media, MediaKind, Project, Track, TrackKind},
    plan::frame_count,
    time::Time,
};
use plastic_render::export::Frames;
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, mpsc::{self, Sender}},
    time::Instant,
};

const SAMPLE: &[u8] = include_bytes!("../assets/recipes/still-life.mp4");
const PREVIEW_GRADES: &str = include_str!("../../../recipes/preview-grades.json");
pub(super) const PICTURE_HEIGHT: f32 = 260.;

struct SampleSource {
    root: PathBuf,
}

impl SampleSource {
    fn create() -> Result<Self> {
        let root = std::env::temp_dir().join(format!("plastic-recipe-{}", crate::u5_projects::unique_suffix()));
        fs::create_dir(&root)?;
        let source = Self { root };
        fs::File::create_new(source.path())?.write_all(SAMPLE)?;
        Ok(source)
    }

    fn path(&self) -> PathBuf {
        self.root.join("still-life.mp4")
    }
}

impl Drop for SampleSource {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
        let _ = fs::remove_dir(&self.root);
    }
}

pub(super) enum Action {
    TogglePlay,
    Seek(f64),
    ToggleMute,
    Fullscreen,
}

struct Transport {
    duration: f64,
    position: f64,
    anchor: Option<(Instant, f64)>,
    muted: bool,
    owns_fullscreen: bool,
}

impl Transport {
    fn new(duration: f64) -> Self {
        Self { duration, position: 0., anchor: None, muted: true, owns_fullscreen: false }
    }

    fn advance(&mut self, now: Instant) {
        if let Some((started, at)) = self.anchor {
            self.position = (at + now.duration_since(started).as_secs_f64()).min(self.duration);
            if self.position >= self.duration {
                self.anchor = None;
            }
        }
    }

    fn act(&mut self, action: Action, now: Instant, no_activate: bool, window: &mut impl NativeFullscreen) {
        let playing = self.anchor.is_some();
        self.advance(now);
        match action {
            Action::TogglePlay => {
                if playing {
                    self.anchor = None;
                } else {
                    if self.position >= self.duration {
                        self.position = 0.;
                    }
                    self.anchor = Some((now, self.position));
                }
            }
            Action::Seek(seconds) if seconds.is_finite() => {
                self.position = seconds.clamp(0., self.duration);
                if self.anchor.is_some() {
                    self.anchor = (self.position < self.duration).then_some((now, self.position));
                }
            }
            Action::Seek(_) => {}
            Action::ToggleMute => self.muted = !self.muted,
            Action::Fullscreen => {
                if can_toggle_source_fullscreen(no_activate, window.is_window_active()) {
                    self.owns_fullscreen = !window.is_fullscreen();
                    window.toggle_fullscreen();
                }
            }
        }
    }

    fn release_fullscreen(&mut self, no_activate: bool, window: &mut impl NativeFullscreen) {
        if std::mem::take(&mut self.owns_fullscreen) && window.is_fullscreen()
            && can_toggle_source_fullscreen(no_activate, window.is_window_active())
        {
            window.toggle_fullscreen();
        }
    }
}

pub(super) struct Clip {
    project: Arc<Project>,
    parent: PathBuf,
    duration: f64,
    has_audio: bool,
    sample: Option<Arc<SampleSource>>,
}

impl Clip {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let probe = plastic_media::probe::probe(path).context("Read the preview video")?;
        let video = probe.video.context("The preview file has no video")?;
        let fps = video.avg_fps.round() as u32;
        ensure!([12, 24, 25, 30, 50, 60].contains(&fps), "The preview frame rate is not supported");
        let duration = Time::try_from_secs(probe.duration).filter(|d| *d > Time::ZERO)
            .context("The preview has no duration")?;
        let has_audio = probe.audio.is_some();
        let parent = path.parent().context("The preview file has no folder")?.to_path_buf();
        let media = "recipe-preview".to_string();
        let project = Project {
            id: media.clone(), name: "Recipe preview".into(),
            canvas: Canvas { width: video.width, height: video.height, fps, sample_rate: 48_000 },
            media: [(media.clone(), Media {
                name: "Preview video".into(), path: path.canonicalize()?,
                kind: MediaKind::Video { width: video.width, height: video.height, duration, has_audio },
            })].into(),
            tracks: vec![Track {
                id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
                muted: false, visible: true, locked: false, solo: false, unsupported: Default::default(),
                items: vec![Item {
                    id: "preview".into(), name: "Preview".into(), start: Time::ZERO, end: duration,
                    content: Content::Video {
                        media, src_in: Time::ZERO, audio: has_audio.then_some(Gain::UNITY),
                        audio_source: None, look: Look::default(), speed: Default::default(),
                    },
                    hidden: false, z_index: 0., unsupported: Default::default(),
                }],
            }],
            markers: vec![], provenance: None,
        };
        Ok(Self { project: Arc::new(project), parent, duration: duration.secs(), has_audio, sample: None })
    }

    pub(super) fn grade(id: &str) -> Result<Self> {
        let look = sample_grade(id)?;
        let source = Arc::new(SampleSource::create()?);
        let mut clip = Self::open(&source.path())?;
        let project = Arc::make_mut(&mut clip.project);
        if let Content::Video { look: preview_look, .. } = &mut project.tracks[0].items[0].content {
            *preview_look = look;
        }
        clip.sample = Some(source);
        Ok(clip)
    }
}

fn sample_grade(id: &str) -> Result<Look> {
    use plastic_core::model::{ColorWork, Grade, Rgb};
    let catalog: serde_json::Value = serde_json::from_str(PREVIEW_GRADES)?;
    let grade = catalog.get(id).context("The recipe has no preview grade")?;
    let wheel = |name| -> Result<Rgb> {
        let Some(value) = grade.get(name) else { return Ok(Rgb::default()) };
        let [r, g, b]: [f32; 3] = serde_json::from_value(value.clone())?;
        Ok(Rgb::new(r, g, b))
    };
    Ok(Look {
        grade: Some(Grade {
            offset: Rgb::default(), lift: wheel("lift")?, gamma: wheel("gamma")?, gain: wheel("gain")?,
            saturation: grade["saturation"].as_f64().unwrap_or(1.) as f32,
        }),
        color: ColorWork {
            curves: serde_json::from_value(grade["curves"].clone())?,
            lut: serde_json::from_value(grade["lut"].clone())?,
            ..Default::default()
        },
        ..Default::default()
    })
}

#[test]
fn generated_recipe_footage_uses_the_recipe_grade_and_cleans_up() -> Result<()> {
    let clip = Clip::grade("grade.teal-and-orange")?;
    let source = clip.sample.as_ref().expect("owned generated sample");
    assert!(source.path().is_file());
    assert_eq!((clip.project.canvas.width, clip.project.canvas.height, clip.project.canvas.fps), (640, 360, 24));
    assert_eq!(frame_count(&clip.project), 120);
    let shape = match &clip.project.tracks[0].items[0].content {
        Content::Video { look, .. } => look,
        _ => unreachable!("sample clip contains video"),
    };
    let grade = shape.grade.expect("teal-and-orange wheels");
    assert!(grade.lift.b > 0. && grade.gain.r > 0.);
    assert!(shape.color.curves.is_some());
    let root = source.root.clone();
    drop(clip);
    assert!(!root.exists());
    Ok(())
}

struct FrameReader {
    wanted: Sender<u64>,
    requested: Option<u64>,
    pending: bool,
}

pub(super) type PreviewFrame = Result<Arc<RenderImage>>;

impl FrameReader {
    fn spawn(clip: &Clip) -> Result<(Self, async_channel::Receiver<PreviewFrame>)> {
        let (wanted, requests) = mpsc::channel();
        let (send, frames) = async_channel::unbounded();
        // Queue the poster before starting the worker; opening a paused preview needs no paint.
        wanted.send(0).context("Request the first preview frame")?;
        let (project, parent) = (clip.project.clone(), clip.parent.clone());
        let sample = clip.sample.clone();
        let (w, h) = (project.canvas.width, project.canvas.height);
        // The same frame renderer (including its video decoder) that the timeline uses.
        std::thread::Builder::new().name("recipe-preview-frames".into()).spawn(move || {
            let _sample = sample;
            let mut renderer = match Frames::new(project, &parent, w, h) {
                Ok(renderer) => renderer,
                Err(error) => { let _ = send.send_blocking(Err(error)); return; }
            };
            while let Ok(frame) = requests.recv() {
                let image = renderer.render(frame).and_then(|pixels| {
                    let bgra = image::RgbaImage::from_raw(w, h, to_bgra(pixels)).context("Invalid preview frame")?;
                    Ok(Arc::new(RenderImage::new([image::Frame::new(bgra)])))
                });
                let failed = image.is_err();
                if send.send_blocking(image).is_err() || failed { break; }
            }
        }).context("Start recipe preview playback")?;
        Ok((Self { wanted, requested: Some(0), pending: true }, frames))
    }

    fn request(&mut self, frame: u64) -> Result<()> {
        if self.requested != Some(frame) && !self.pending {
            self.wanted.send(frame).context("Request a preview frame")?;
            self.requested = Some(frame);
            self.pending = true;
        }
        Ok(())
    }
}

#[test]
fn recipe_worker_delivers_first_frame_without_a_render_tick() -> Result<()> {
    let clip = Clip::grade("grade.teal-and-orange")?;
    let (_reader, frames) = FrameReader::spawn(&clip)?;
    let (send, result) = mpsc::sync_channel(1);
    std::thread::spawn(move || { let _ = send.send(frames.recv_blocking()); });
    let image = result.recv_timeout(std::time::Duration::from_secs(10))???;
    assert_eq!(image.as_bytes(0).unwrap().len(), 640 * 360 * 4);
    Ok(())
}

pub(super) struct Player {
    clip: Clip,
    transport: Transport,
    reader: FrameReader,
    audio: Option<(AudioOut, EditorAudioLease)>,
    audio_error: Option<String>,
    pub(super) image: Option<Arc<RenderImage>>,
    pub(super) error: Option<String>,
    pub(super) scrubbing: bool,
    no_activate: bool,
}

impl Player {
    pub(super) fn new(clip: Clip, no_activate: bool) -> Result<(Self, async_channel::Receiver<PreviewFrame>)> {
        let transport = Transport::new(clip.duration);
        let (reader, frames) = FrameReader::spawn(&clip)?;
        Ok((Self { clip, transport, reader, audio: None, audio_error: None,
            image: None, error: None, scrubbing: false, no_activate }, frames))
    }

    pub(super) fn position(&self) -> f64 { self.transport.position }
    pub(super) fn duration(&self) -> f64 { self.transport.duration }
    pub(super) fn aspect(&self) -> f32 {
        self.clip.project.canvas.width as f32 / self.clip.project.canvas.height.max(1) as f32
    }
    pub(super) fn playing(&self) -> bool { self.transport.anchor.is_some() }
    pub(super) fn muted(&self) -> bool { self.transport.muted }
    pub(super) fn fullscreen(&self, window: &Window) -> bool {
        self.transport.owns_fullscreen && window.is_fullscreen()
    }
    pub(super) fn audio_error(&self) -> Option<&str> { self.audio_error.as_deref() }

    pub(super) fn suspend_audio(&mut self) {
        self.audio = None;
    }

    pub(super) fn act(&mut self, action: Action, window: &mut Window) {
        if !matches!(action, Action::Fullscreen) {
            self.audio = None;
            self.audio_error = None;
        }
        if self.error.is_none() || matches!(action, Action::Fullscreen) {
            self.transport.act(action, Instant::now(), self.no_activate, window);
        }
    }

    fn frame(&self) -> u64 {
        let frame = (self.position() * f64::from(self.clip.project.canvas.fps)) as u64;
        frame.min(frame_count(&self.clip.project).saturating_sub(1))
    }

    pub(super) fn complete_frame(&mut self, result: PreviewFrame, window: &mut Window) {
        self.reader.pending = false;
        match result {
            Ok(image) => {
                if let Some(old) = self.image.replace(image) {
                    let _ = window.drop_image(old);
                }
            }
            Err(error) => {
                self.error = Some(format!("Could not play the preview: {error:#}"));
                self.transport.anchor = None;
                self.audio = None;
            }
        }
    }

    pub(super) fn tick(&mut self, window: &mut Window) {
        if self.error.is_some() { return; }
        if !self.scrubbing {
            self.transport.advance(Instant::now());
        }
        if let Err(error) = self.reader.request(self.frame()) {
            self.complete_frame(Err(error), window);
            return;
        }
        if !self.muted() && self.playing() && !self.scrubbing && !self.no_activate
            && window.is_window_active() && self.clip.has_audio
        {
            if self.audio.is_none() && self.audio_error.is_none() {
                match self.start_audio() {
                    Ok(audio) => self.audio = Some(audio),
                    Err(error) => self.audio_error = Some(format!("Could not play preview sound: {error:#}")),
                }
            }
            if let Some((audio, lease)) = &mut self.audio {
                lease.update(true);
                if let Some(error) = audio.error() {
                    self.audio_error = Some(format!("Could not play preview sound: {error}"));
                    self.audio = None;
                }
            }
        } else {
            self.audio = None;
        }
        if self.playing() {
            window.request_animation_frame();
        }
    }

    fn start_audio(&self) -> Result<(AudioOut, EditorAudioLease)> {
        // Use the same per-user output lease as the editor windows.
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
            .context("HOME must be an absolute path")?;
        let registry = home.join("Library/Application Support/plastic/editor-windows");
        std::fs::create_dir_all(&registry)?;
        let lease = EditorAudioLease::open(&registry.join("audio.lock"))?;
        let audio = AudioOut::start(&self.clip.project, &self.clip.parent, self.frame(), frame_count(&self.clip.project))?;
        Ok((audio, lease))
    }

    pub(super) fn close(&mut self, window: &mut Window) {
        self.audio = None;
        if let Some(image) = self.image.take() {
            let _ = window.drop_image(image);
        }
        self.transport.release_fullscreen(self.no_activate, window);
    }
}

#[cfg(test)]
#[test]
fn recipe_player_controls_and_native_fullscreen_requests() {
    use std::time::Duration;

    #[derive(Default)]
    struct RecordingWindow { active: bool, fullscreen: bool, requests: Vec<bool> }
    impl NativeFullscreen for RecordingWindow {
        fn is_window_active(&self) -> bool { self.active }
        fn is_fullscreen(&self) -> bool { self.fullscreen }
        fn toggle_fullscreen(&mut self) {
            self.fullscreen = !self.fullscreen;
            self.requests.push(self.fullscreen);
        }
    }

    let mut window = RecordingWindow { active: true, ..Default::default() };
    let mut player = Transport::new(5.);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(player.muted);
    player.act(Action::TogglePlay, start, false, &mut window);
    player.advance(at(500));
    assert_eq!(player.position, 0.5);
    player.act(Action::TogglePlay, at(600), false, &mut window);
    player.advance(at(900));
    assert_eq!(player.position, 0.6, "pause must hold position");
    player.act(Action::Seek(2.0), at(1000), false, &mut window);
    player.advance(at(1600));
    assert_eq!(player.position, 2.0, "seek while paused must stay paused");
    player.act(Action::TogglePlay, at(1600), false, &mut window);
    player.act(Action::Seek(4.75), at(1700), false, &mut window);
    player.advance(at(1800));
    assert_eq!(player.position, 4.85, "seek while playing must reset the clock");
    player.advance(at(2100));
    assert_eq!(player.position, 5.0);
    assert!(player.anchor.is_none(), "playback must stop at the end");
    player.act(Action::TogglePlay, at(2100), false, &mut window);
    assert_eq!(player.position, 0., "play at the end must restart");
    player.act(Action::Seek(-0.5), at(2100), false, &mut window);
    assert_eq!(player.position, 0., "seek before the start must clamp");
    player.act(Action::Seek(8.), at(2100), false, &mut window);
    assert_eq!(player.position, 5., "seek past the end must clamp");
    player.act(Action::ToggleMute, at(2100), false, &mut window);
    assert!(!player.muted);
    player.act(Action::ToggleMute, at(2100), false, &mut window);
    assert!(player.muted);

    player.act(Action::Fullscreen, at(2100), true, &mut window);
    window.active = false;
    player.act(Action::Fullscreen, at(2100), false, &mut window);
    assert!(window.requests.is_empty(), "no fullscreen from an inactive or background window");
    window.active = true;
    player.act(Action::Fullscreen, at(2100), false, &mut window);
    player.act(Action::Fullscreen, at(2100), false, &mut window);
    player.act(Action::Fullscreen, at(2100), false, &mut window);
    player.release_fullscreen(false, &mut window);
    assert_eq!(window.requests, [true, false, true, false]);
    window.fullscreen = true;
    player.release_fullscreen(false, &mut window);
    assert_eq!(window.requests.len(), 4, "do not close fullscreen owned by the window");
}
