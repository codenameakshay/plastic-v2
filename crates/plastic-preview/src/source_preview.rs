use super::*;
use crate::chrome::flex_row;
use crate::panels::button;
use crate::theme as t;
use plastic_core::model::{
    Canvas, Content, Gain, Item, Look, Media, MediaKind, Project, Speed, Track, TrackKind,
};
use plastic_core::time::Time;
use plastic_media::video::VideoSource;
use plastic_render::gpu::{Compositor, DrawLayer, Pixels};
use std::path::Path;

const SIZE: (u32, u32) = (320, 180);
const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];
const DISPLAY_FPS: f64 = 24.;

pub struct SourcePreview {
    media: String,
    path: PathBuf,
    sound: Option<(f64, audio_out::AudioOut)>,
    asset: Media,
    muted: bool,
    pub expanded: bool,
    native_fullscreen: bool,
    owns_fullscreen: bool,
    pub scrubbing: bool,
    duration: f64,
    play_until: Option<f64>,
    cursor: f64,
    anchor: Option<(Instant, f64)>,
    speed: usize,
    wanted: Option<Sender<u64>>,
    decoder: Option<std::thread::JoinHandle<()>>,
    results: Receiver<Result<Arc<RenderImage>>>,
    pending: bool,
    requested: Option<u64>,
    shown: Option<u64>,
    image: Option<Arc<RenderImage>>,
    error: Option<String>,
}

pub(crate) struct SourceClip {
    pub id: String,
    pub at: Time,
    pub duration: Time,
}

impl SourcePreview {
    pub(crate) fn replacement_identity(&self) -> (&str, &Path) {
        (&self.media, &self.path)
    }

    fn new(media: String, asset: Media, path: PathBuf, duration: f64) -> Self {
        let (wanted, next) = channel();
        let (send, results) = channel();
        let video_path = path.clone();
        let error = (matches!(asset.kind, MediaKind::Audio { .. }) && !path.is_file())
            .then(|| format!("Missing audio file: {}", path.display()));
        let decoder = matches!(asset.kind, MediaKind::Video { .. }).then(|| {
            std::thread::spawn(move || {
                let result = SourceDecoder::open(&video_path);
                let mut source = match result {
                    Ok(source) => source,
                    Err(error) => {
                        let _ = send.send(Err(error));
                        return;
                    }
                };
                while let Ok(frame) = next.recv() {
                    if send.send(source.render(frame)).is_err() {
                        break;
                    }
                }
            })
        });
        Self {
            media,
            path,
            asset,
            sound: None,
            muted: true,
            expanded: false,
            native_fullscreen: false,
            owns_fullscreen: false,
            scrubbing: false,
            duration,
            play_until: None,
            cursor: 0.,
            anchor: None,
            speed: 3,
            wanted: Some(wanted),
            decoder,
            results,
            pending: false,
            requested: None,
            shown: None,
            image: None,
            error,
        }
    }

    pub fn context(&self) -> serde_json::Value {
        serde_json::json!({
            "media":self.media, "time":self.cursor, "shown":self.shown.map(|n| n as f64 / DISPLAY_FPS),
            "playing":self.anchor.is_some(), "speed":SPEEDS[self.speed], "muted":self.muted,
            "expanded":self.expanded, "fullscreen":self.native_fullscreen
        })
    }

    fn audio_only(&self) -> bool {
        matches!(self.asset.kind, MediaKind::Audio { .. })
    }

    fn has_audio(&self) -> bool {
        self.audio_only()
            || matches!(
                self.asset.kind,
                MediaKind::Video {
                    has_audio: true,
                    ..
                }
            )
    }

    fn stop_sound(&mut self) {
        if let Some((_, output)) = self.sound.take() {
            output.set_picture_end(0, DISPLAY_FPS as u32);
            retire_edit_audio(output);
        }
    }

    fn start_sound(&mut self, dir: &Path, no_activate: bool) {
        self.stop_sound();
        if no_activate || self.muted || self.anchor.is_none() || !self.has_audio() {
            return;
        }
        let speed = SPEEDS[self.speed];
        let span = Time::from_secs_ms((self.play_until.unwrap_or(self.duration) - self.cursor) / speed);
        if span <= Time::ZERO {
            return;
        }
        let project = Project {
            id: "source-audio".into(),
            name: self.asset.name.clone(),
            canvas: Canvas {
                width: SIZE.0,
                height: SIZE.1,
                fps: DISPLAY_FPS as u32,
                sample_rate: 48_000,
            },
            media: [(self.media.clone(), self.asset.clone())].into(),
            markers: vec![],
            provenance: None,
            tracks: vec![Track {
                unsupported: Default::default(),
                id: "preview-audio".into(),
                name: "Preview".into(),
                kind: TrackKind::Audio,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                items: vec![Item {
                    unsupported: Default::default(),
                    id: "preview-audio".into(),
                    name: "Preview".into(),
                    hidden: false,
                    z_index: 0.,
                    start: Time::ZERO,
                    end: span,
                    content: Content::Audio {
                        media: self.media.clone(),
                        src_in: Time::from_secs_ms(self.cursor),
                        gain: Gain::UNITY,
                        speed: Speed {
                            rate: speed as f32,
                            ..Speed::default()
                        },
                    },
                }],
            }],
        };
        if let Ok(output) = audio_out::AudioOut::start(&project, dir, 0, frame_count(&project)) {
            self.sound = Some((self.cursor, output));
        } else {
            self.muted = true;
        }
    }

    fn advance(&mut self) {
        if self.scrubbing {
            return;
        }
        if let Some((start, at)) = self.anchor {
            if self
                .sound
                .as_ref()
                .is_some_and(|(_, output)| output.error().is_some())
            {
                self.stop_sound();
                self.muted = true;
                self.anchor = Some((Instant::now(), self.cursor));
                return;
            }
            let (at, elapsed) = self.sound.as_ref().map_or(
                (at, start.elapsed().as_secs_f64()),
                |(source_in, output)| (*source_in, output.seconds(DISPLAY_FPS as u32)),
            );
            let end = self.play_until.unwrap_or(self.duration);
            self.cursor = (at + elapsed * SPEEDS[self.speed]).min(end);
            if self.cursor >= end {
                self.anchor = None;
                self.play_until = None;
                self.stop_sound();
            }
        }
    }

    fn seek_by(&mut self, delta: f64) {
        self.advance();
        self.seek(self.cursor + delta);
    }

    fn seek(&mut self, seconds: f64) {
        self.play_until = None;
        self.cursor = seconds.clamp(0., self.duration);
        if self.anchor.is_some() {
            self.anchor = Some((Instant::now(), self.cursor));
        }
    }

    fn scrub(&mut self, offset: f32, width: f32) {
        if width > 0. {
            self.seek(f64::from(offset) / f64::from(width) * self.duration);
        }
    }

    fn toggle(&mut self) {
        if self.error.is_some() {
            return;
        }
        let was_playing = self.anchor.is_some();
        self.advance();
        if was_playing {
            self.anchor = None;
        } else {
            if self.cursor >= self.duration {
                self.cursor = 0.;
            }
            self.anchor = Some((Instant::now(), self.cursor));
        }
    }

    fn cycle_speed(&mut self) {
        self.advance();
        self.speed = (self.speed + 1) % SPEEDS.len();
        if self.anchor.is_some() {
            self.anchor = Some((Instant::now(), self.cursor));
        }
    }

    fn tick(&mut self, window: &mut Window) -> bool {
        let previous = (self.cursor * DISPLAY_FPS).floor() as u64;
        let playing = self.anchor.is_some();
        let muted = self.muted;
        self.advance();
        let now = (self.cursor * DISPLAY_FPS).floor() as u64;
        let mut changed = now != previous || playing != self.anchor.is_some() || muted != self.muted;
        if self.audio_only() {
            return changed;
        }
        match self.results.try_recv() {
            Ok(Ok(image)) => {
                self.pending = false;
                self.shown = self.requested;
                if let Some(old) = self.image.replace(image) {
                    let _ = window.drop_image(old);
                }
                changed = true;
            }
            Ok(Err(error)) => {
                self.error = Some(format!("Source preview failed: {error:#}"));
                self.anchor = None;
                self.stop_sound();
                changed = true;
            }
            Err(TryRecvError::Disconnected) if self.error.is_none() => {
                self.error = Some("Source preview stopped".into());
                self.anchor = None;
                self.stop_sound();
                changed = true;
            }
            Err(_) => {}
        }
        let wanted = (self.cursor * DISPLAY_FPS).floor() as u64;
        if self.error.is_none()
            && !self.pending
            && self.requested != Some(wanted)
            && self.wanted.as_ref().is_some_and(|tx| tx.send(wanted).is_ok())
        {
            self.requested = Some(wanted);
            self.pending = true;
        }
        changed
    }

    pub(super) fn release_decoder(&mut self) {
        self.stop_sound();
        self.wanted.take();
        if let Some(decoder) = self.decoder.take() {
            let _ = decoder.join();
        }
    }
}

impl Drop for SourcePreview {
    fn drop(&mut self) {
        self.stop_sound();
    }
}

struct SourceDecoder {
    video: VideoSource,
    compositor: Compositor,
}

impl SourceDecoder {
    fn open(path: &Path) -> Result<Self> {
        anyhow::ensure!(path.is_file(), "Missing video file: {}", path.display());
        Ok(Self {
            video: VideoSource::open(path)?,
            compositor: Compositor::new(SIZE.0, SIZE.1)?,
        })
    }

    fn render(&mut self, requested: u64) -> Result<Arc<RenderImage>> {
        let index = self
            .video
            .index
            .nearest(Time::of_frame(requested, DISPLAY_FPS as u32));
        let data = self.video.frame(index)?;
        let rgba = self.compositor.render(&[DrawLayer {
            key: "source-preview",
            version: index as u64,
            pixels: Pixels::Nv12 {
                width: self.video.width,
                height: self.video.height,
                data: &data,
            },
            look: &Look::default(),
            fit: true,
            nudge_y: 0.,
            alpha: 1.,
            fx: Default::default(),
        }])?;
        let image = image::RgbaImage::from_raw(SIZE.0, SIZE.1, to_bgra(rgba))
            .context("Invalid source preview pixels")?;
        Ok(Arc::new(RenderImage::new(smallvec::smallvec![
            image::Frame::new(image)
        ])))
    }
}

impl Preview {
    pub(crate) fn show_library_source_segment(&mut self, id: &str, at: f64) {
        if !at.is_finite() || at < 0. { return; }
        if self.no_activate && !self.project.media_path(&self.dir, id)
            .and_then(|path| path.canonicalize().ok()).is_some_and(|path| path.starts_with(&self.dir) && path.is_file())
        { return; }
        self.show_source_preview(id);
        if let Some(player) = self.source_preview.as_mut().filter(|player| player.media == id) {
            self.browser_selected = Some(id.into());
            player.seek(at.min(player.duration));
        }
    }

    /// The open source clip with its cursor brought up to date.
    pub(crate) fn source_clip(&mut self) -> Option<SourceClip> {
        let player = self.source_preview.as_mut().filter(|player| player.error.is_none())?;
        player.advance();
        Some(SourceClip {
            id: player.media.clone(),
            at: Time::try_from_secs(player.cursor)?,
            duration: Time::try_from_secs(player.duration)?,
        })
    }

    pub(crate) fn replacement_source_cursor(&self) -> Option<Time> {
        Time::try_from_secs(self.source_preview.as_ref()?.cursor)
    }

    pub(crate) fn seek_replacement_source(&mut self, at: Time) -> bool {
        if self.chrome.replacement.is_none() { return false; }
        let Some(player) = self.source_preview.as_mut() else { return false };
        if at < Time::ZERO || at.secs() >= player.duration { return false; }
        player.anchor = None;
        player.stop_sound();
        player.seek(at.secs());
        true
    }

    pub(crate) fn play_replacement_range(&mut self, start: Time, end: Time) {
        if let Some(player) = &mut self.source_preview {
            player.seek(start.secs());
            player.play_until = Some(end.secs());
            player.anchor = Some((Instant::now(), player.cursor));
            player.start_sound(&self.dir, self.no_activate);
        }
    }

    pub fn scrub_source_at(&mut self, x: gpui::Pixels, release: bool) {
        let bounds = self.chrome.measured.bounds("library_source_scrub");
        if let Some(player) = self.source_preview.as_mut().filter(|player| player.scrubbing) {
            if let Some(bounds) = bounds {
                player.scrub(f32::from(x - bounds.origin.x), f32::from(bounds.size.width));
            }
            if release {
                player.scrubbing = false;
                player.seek(player.cursor);
                player.start_sound(&self.dir, self.no_activate);
            }
        }
    }

    pub fn show_source_preview(&mut self, id: &str) {
        if !self.resume_preview() {
            return;
        }
        let Some(media) = self.project.media.get(id).cloned() else {
            return;
        };
        let duration = match media.kind {
            MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => duration,
            _ => return,
        };
        let Some(mut path) = self.project.media_path(&self.dir, id) else {
            return;
        };
        if self.chrome.replacement.is_some() && self.no_activate {
            let Ok(root) = self.dir.canonicalize() else { return };
            let Ok(source) = path.canonicalize() else { return };
            if !source.starts_with(root) || !source.is_file() { return; }
            path = source;
        }
        self.pause();
        let mut next = SourcePreview::new(id.into(), media, path, duration.secs());
        if let Some(old) = &self.source_preview {
            // Ownership belongs to the window, not the file being previewed.
            next.native_fullscreen = old.native_fullscreen;
            next.owns_fullscreen = old.owns_fullscreen;
        }
        self.source_preview = Some(next);
    }

    pub fn close_source_preview(&mut self, window: &mut Window) {
        self.exit_source_fullscreen(window);
        if let Some(old) = self.source_preview.take().and_then(|mut p| p.image.take()) {
            let _ = window.drop_image(old);
        }
    }

    fn exit_source_fullscreen(&mut self, window: &mut Window) {
        if let Some(player) = &mut self.source_preview {
            release_source_fullscreen(player, self.no_activate, window);
        }
    }

    pub fn tick_source_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_preview.as_ref().is_some_and(|player| {
            self.playing.is_some()
                || (self.chrome.replacement.is_none() && (!self.chrome.panel_open(
                    chrome::SidePanel::Library,
                    f32::from(window.viewport_size().width),
                )
                || self.browser_selected.as_ref() != Some(&player.media)))
                || self.project.media_path(&self.dir, &player.media).and_then(|path| {
                    if self.chrome.replacement.is_some() && self.no_activate { path.canonicalize().ok() }
                    else { Some(path) }
                }).as_ref() != Some(&player.path)
        }) {
            self.close_source_preview(window);
            cx.notify();
        }
        if !self.no_activate && let Some(player) = &mut self.source_preview {
            let fullscreen = window.is_fullscreen();
            if player.native_fullscreen != fullscreen {
                player.native_fullscreen = fullscreen;
                if !fullscreen {
                    player.owns_fullscreen = false;
                }
                cx.notify();
            }
            if !player.expanded && fullscreen {
                self.exit_source_fullscreen(window);
            }
        }
        if self
            .source_preview
            .as_mut()
            .is_some_and(|player| player.tick(window))
        {
            cx.notify();
        }
    }

    pub fn source_transport(&self, expanded: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(player) = &self.source_preview else {
            return div().into_any_element();
        };
        let measure = &self.chrome.measured;
        let mut picture = div()
            .relative()
            .w_full()
            .bg(rgb(t::GUTTER))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(t::META))
            .when(expanded, |picture| picture.flex_1().min_h(px(0.)))
            .when(!expanded, |picture| picture.h(px(125.)))
            .child(measure.mark("library_source_picture"));
        picture = if let Some(error) = &player.error {
            picture.child(error.clone())
        } else if let Some(image) = &player.image {
            picture.child(
                img(image.clone())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain),
            )
        } else if player.audio_only() {
            picture.child(format!("Audio · {}", player.asset.name))
        } else {
            picture.child("Loading source preview…")
        };
        let action = |name, label| measure.target(t::keyboard_button(button(name, label)), name);
        let controls = flex_row()
            .justify_between()
            .child(
                action("library_source_back", "−1s").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(player) = &mut this.source_preview {
                        player.seek_by(-1.);
                        player.start_sound(&this.dir, this.no_activate);
                    }
                    cx.notify();
                })),
            )
            .child(
                action(
                    "library_source_play",
                    if player.anchor.is_some() {
                        "Pause"
                    } else {
                        "Play"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pause();
                    if let Some(player) = &mut this.source_preview {
                        player.toggle();
                        player.start_sound(&this.dir, this.no_activate);
                    }
                    cx.notify();
                })),
            )
            .child(
                action("library_source_forward", "+1s").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(player) = &mut this.source_preview {
                        player.seek_by(1.);
                        player.start_sound(&this.dir, this.no_activate);
                    }
                    cx.notify();
                })),
            )
            .child(
                measure
                    .target(
                        t::keyboard_button(button(
                            "library_source_speed",
                            format!("{}×", SPEEDS[player.speed]),
                        )),
                        "library_source_speed",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(player) = &mut this.source_preview {
                            player.cycle_speed();
                            player.start_sound(&this.dir, this.no_activate);
                        }
                        cx.notify();
                    })),
            );
        div()
            .flex_none()
            .when(expanded, |panel| {
                panel
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .bg(rgb(t::SUNKEN))
                    .flex()
                    .flex_col()
                    .py(px(t::MD))
            })
            .px(px(t::LG))
            .pb(px(t::MD))
            .child(
                flex_row()
                    .justify_between()
                    .child(crate::chrome::number(&self.chrome.fonts.mono, t::TIME_W,
                        crate::chrome::timecode_secs(player.cursor)))
                    .when(player.has_audio(), |row| {
                        row.child(
                            action(
                                "library_source_mute",
                                if player.muted { "Unmute" } else { "Mute" },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(player) = &mut this.source_preview {
                                    player.advance();
                                    player.muted = !player.muted;
                                    player.start_sound(&this.dir, this.no_activate);
                                }
                                cx.notify();
                            })),
                        )
                    })
                    .when(self.chrome.replacement.is_none(), |row| row.child(
                        action(
                            "library_source_expand",
                            if expanded { "Reduce" } else { "Expand" },
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(player) = &mut this.source_preview {
                                player.expanded = !player.expanded;
                            }
                            if expanded {
                                this.exit_source_fullscreen(window);
                            }
                            cx.notify();
                        })),
                    ))
                    .when(expanded && !self.no_activate && !player.audio_only(), |row| {
                        row.child(action(
                            "library_source_fullscreen",
                            if player.native_fullscreen { "Exit fullscreen" } else { "Enter fullscreen" },
                        ).on_click(cx.listener(|this, _, window, cx| {
                            // Native fullscreen may switch Spaces. Never do it from a
                            // background editor, even if a stale control was clicked.
                            if let Some(player) = &mut this.source_preview
                                && press_source_fullscreen(player, this.no_activate, window)
                            {
                                cx.notify();
                            }
                        })))
                    })
                    .when(self.chrome.replacement.is_none(), |row| row.child(
                        action("library_source_close", "Close").on_click(cx.listener(
                            |this, _, window, cx| {
                                window.focus(&this.focus);
                                this.close_source_preview(window);
                                cx.notify();
                            },
                        )),
                    )),
            )
            .child(picture)
            .child(self.source_scrubber(player, cx))
            .child(controls)
            .into_any_element()
    }

    fn source_scrubber(&self, player: &SourcePreview, cx: &mut Context<Self>) -> impl IntoElement {
        let fraction = if player.duration > 0. {
            player.cursor / player.duration
        } else {
            0.
        };
        let at = |time: Time| (time.secs() / player.duration).clamp(0., 1.) as f32;
        let (mark_in, mark_out) = self.source_marks.range(&player.media);
        let marks = (mark_in.map(at), mark_out.map(at));
        let bar = gpui::canvas(
            |bounds, _, _| bounds,
            move |_, bounds: Bounds<gpui::Pixels>, window, _| {
                if marks != (None, None) {
                    let (from, to) = (marks.0.unwrap_or(0.), marks.1.unwrap_or(1.));
                    let band = Bounds::new(
                        bounds.origin + gpui::point(bounds.size.width * from, px(0.)),
                        size(bounds.size.width * (to - from), bounds.size.height),
                    );
                    window.paint_quad(gpui::fill(band, rgb(t::INTERACTION_TINT)));
                }
                let bar = Bounds::new(
                    bounds.origin + gpui::point(px(0.), px(5.)),
                    size(bounds.size.width, px(4.)),
                );
                window.paint_quad(gpui::fill(bar, rgb(t::ACCENT)));
                let filled = Bounds::new(
                    bar.origin,
                    size(bar.size.width * fraction as f32, bar.size.height),
                );
                window.paint_quad(gpui::fill(filled, rgb(t::SELECTION)));
                for mark in [marks.0, marks.1].into_iter().flatten() {
                    let tick = Bounds::new(
                        bounds.origin + gpui::point((bounds.size.width * mark - px(1.)).max(px(0.)), px(0.)),
                        size(px(2.), bounds.size.height),
                    );
                    window.paint_quad(gpui::fill(tick, rgb(t::WHITE)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .id("source-scrubber")
            .relative()
            .w_full()
            .h(px(14.))
            .flex_none()
            .cursor_pointer()
            .child(bar)
            .child(self.chrome.measured.mark("library_source_scrub"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if let Some(player) = &mut this.source_preview {
                        player.scrubbing = true;
                        player.stop_sound();
                        this.scrub_source_at(event.position.x, false);
                        cx.notify();
                    }
                }),
            )
    }
}

pub(crate) fn can_toggle_source_fullscreen(no_activate: bool, active: bool) -> bool {
    active && !no_activate
}

/// The window operations native fullscreen needs, so the toggle logic can be tested without a window.
pub(crate) trait NativeFullscreen {
    fn is_window_active(&self) -> bool;
    fn is_fullscreen(&self) -> bool;
    fn toggle_fullscreen(&mut self);
}

impl NativeFullscreen for Window {
    fn is_window_active(&self) -> bool {
        Window::is_window_active(self)
    }
    fn is_fullscreen(&self) -> bool {
        Window::is_fullscreen(self)
    }
    fn toggle_fullscreen(&mut self) {
        Window::toggle_fullscreen(self)
    }
}

/// The source preview's fullscreen button: enter or leave native fullscreen for an expanded video.
/// Never from a background editor or an inactive window. Returns whether the window was toggled.
fn press_source_fullscreen(player: &mut SourcePreview, no_activate: bool, window: &mut impl NativeFullscreen) -> bool {
    if !can_toggle_source_fullscreen(no_activate, window.is_window_active()) || !player.expanded || player.audio_only() {
        return false;
    }
    player.owns_fullscreen = !window.is_fullscreen();
    window.toggle_fullscreen();
    true
}

/// Leave native fullscreen when the preview closes or shrinks, but only if the preview entered it.
fn release_source_fullscreen(player: &mut SourcePreview, no_activate: bool, window: &mut impl NativeFullscreen) {
    if can_toggle_source_fullscreen(no_activate, window.is_window_active()) && player.owns_fullscreen {
        player.owns_fullscreen = false;
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window stand-in: no real window, no activation, no focus change.
    #[derive(Default)]
    struct FakeWindow {
        active: bool,
        fullscreen: bool,
        toggles: usize,
    }

    impl NativeFullscreen for FakeWindow {
        fn is_window_active(&self) -> bool {
            self.active
        }
        fn is_fullscreen(&self) -> bool {
            self.fullscreen
        }
        fn toggle_fullscreen(&mut self) {
            self.fullscreen = !self.fullscreen;
            self.toggles += 1;
        }
    }

    fn video() -> SourcePreview {
        let mut player = SourcePreview::new(
            "clip".into(),
            Media {
                name: "Clip".into(),
                path: "clip.mp4".into(),
                kind: MediaKind::Video { width: 1920, height: 1080, duration: Time::from_millis(10_000), has_audio: true },
            },
            PathBuf::new(),
            10.,
        );
        player.expanded = true;
        player
    }

    #[test]
    fn fullscreen_button_enters_and_leaves_native_fullscreen_for_an_expanded_video() {
        let mut player = video();
        let mut window = FakeWindow { active: true, ..FakeWindow::default() };
        assert!(press_source_fullscreen(&mut player, false, &mut window));
        assert!(window.fullscreen && player.owns_fullscreen);
        assert!(press_source_fullscreen(&mut player, false, &mut window));
        assert!(!window.fullscreen && !player.owns_fullscreen);
        assert_eq!(window.toggles, 2);
    }

    #[test]
    fn fullscreen_button_never_toggles_a_background_inactive_shrunk_or_audio_preview() {
        let mut inactive = FakeWindow::default();
        assert!(!press_source_fullscreen(&mut video(), false, &mut inactive));
        let mut active = FakeWindow { active: true, ..FakeWindow::default() };
        assert!(!press_source_fullscreen(&mut video(), true, &mut active), "--no-activate editor");
        let mut shrunk = video();
        shrunk.expanded = false;
        assert!(!press_source_fullscreen(&mut shrunk, false, &mut active));
        let mut tone = audio();
        tone.expanded = true;
        assert!(!press_source_fullscreen(&mut tone, false, &mut active));
        assert_eq!((inactive.toggles, active.toggles), (0, 0));
        assert!(!active.fullscreen);
    }

    #[test]
    fn closing_the_preview_leaves_only_the_fullscreen_it_entered() {
        let mut player = video();
        let mut window = FakeWindow { active: true, ..FakeWindow::default() };
        assert!(press_source_fullscreen(&mut player, false, &mut window));
        release_source_fullscreen(&mut player, false, &mut window);
        assert!(!window.fullscreen && !player.owns_fullscreen);
        assert_eq!(window.toggles, 2);
        // Fullscreen the user entered some other way is left alone.
        let mut theirs = FakeWindow { active: true, fullscreen: true, ..FakeWindow::default() };
        release_source_fullscreen(&mut video(), false, &mut theirs);
        assert!(theirs.fullscreen);
        assert_eq!(theirs.toggles, 0);

        for (active, no_activate) in [(false, false), (true, true)] {
            let mut player = video();
            let mut window = FakeWindow { active: true, ..FakeWindow::default() };
            assert!(press_source_fullscreen(&mut player, false, &mut window));
            window.active = active;
            release_source_fullscreen(&mut player, no_activate, &mut window);
            assert!(window.fullscreen);
            assert_eq!(window.toggles, 1);

            window.active = true;
            release_source_fullscreen(&mut player, false, &mut window);
            assert!(!window.fullscreen);
            assert_eq!(window.toggles, 2);
        }

        assert!(press_source_fullscreen(&mut player, false, &mut window));
        window.fullscreen = false; // The window already left fullscreen on its own.
        release_source_fullscreen(&mut player, false, &mut window);
        assert!(!window.fullscreen && !player.owns_fullscreen);
        assert_eq!(window.toggles, 3);
    }

    #[test]
    fn native_fullscreen_requires_an_active_non_background_window() {
        assert!(can_toggle_source_fullscreen(false, true));
        assert!(!can_toggle_source_fullscreen(false, false));
        assert!(!can_toggle_source_fullscreen(true, true));
        assert!(!can_toggle_source_fullscreen(true, false));
    }

    fn audio() -> SourcePreview {
        SourcePreview::new(
            "tone".into(),
            Media {
                name: "Tone".into(),
                path: "tone.wav".into(),
                kind: MediaKind::Audio { duration: Time::from_millis(10_000) },
            },
            std::env::current_exe().unwrap(),
            10.,
        )
    }

    #[test]
    fn pause_at_the_natural_end_does_not_restart_audio() {
        let mut player = audio();
        player.anchor = Some((Instant::now() - Duration::from_secs(11), 0.));
        player.toggle();
        assert_eq!(player.context()["time"], 10.);
        assert_eq!(player.context()["playing"], false);
        player.toggle();
        assert_eq!(player.context()["time"], 0.);
        assert_eq!(player.context()["playing"], true);
    }

    #[test]
    fn scrub_holds_the_clock_and_clamps_at_both_ends() {
        let mut player = audio();
        player.toggle();
        player.scrubbing = true;
        for (offset, expected) in [(-1., 0.), (25., 2.5), (70., 7.), (101., 10.)] {
            player.scrub(offset, 100.);
            player.advance();
            assert_eq!(player.context()["time"], expected);
        }
        assert_eq!(player.context()["playing"], true);
        assert_eq!(player.context()["shown"], serde_json::Value::Null);
    }

    #[test]
    fn audio_transport_cycles_each_quarter_step() {
        let mut player = audio();
        for speed in [1., 1.25, 1.5, 1.75, 2., 0.25, 0.5, 0.75, 1.] {
            assert_eq!(player.context()["speed"], speed);
            player.cycle_speed();
        }
    }

    #[test]
    fn missing_audio_does_not_start_the_source_clock() {
        let template = audio();
        let mut player = SourcePreview::new(
            template.media.clone(),
            template.asset.clone(),
            PathBuf::new(),
            template.duration,
        );
        player.toggle();
        assert_eq!(player.context()["playing"], false);
        assert_eq!(player.context()["time"], 0.);
    }

    #[test]
    fn releasing_a_source_preview_waits_for_its_decoder_to_exit() {
        let mut player = audio();
        let (wanted, requests) = channel();
        let (closed, done) = channel();
        player.wanted = Some(wanted);
        player.decoder = Some(std::thread::spawn(move || {
            assert!(requests.recv().is_err());
            closed.send(()).unwrap();
        }));

        player.release_decoder();

        assert_eq!(done.try_recv(), Ok(()));
    }
}
