//! The picture and sound a phone sees, from the same renderer as the window.
//!
//! Paused: the newest requested frame, as a JPEG. Playing: H.264 and AAC, sent a few seconds ahead of
//! what the phone has played, so a bad network drains a buffer instead of the picture.
//!
//! Binary message: kind u8, flags u8, two zero bytes, generation u32, position i64 (little endian), payload.
//! The generation changes with every seek and play; the phone drops anything older.
use super::*;
use axum::{body::Bytes, extract::{Query, ws::{Message, WebSocket}}};
use plastic_core::time::Time;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use tokio::sync::{Notify, mpsc as async_mpsc};

pub(super) const STILL: u8 = 1;
pub(super) const VIDEO: u8 = 2;
pub(super) const SOUND: u8 = 3;
pub(super) const KEYFRAME: u8 = 1;
pub(super) const SAMPLE_RATE: u32 = 48_000;
pub(super) const AAC_FRAME: usize = 1024;
/// How far ahead of the phone's clock to send.
const LEAD_SECONDS: u64 = 3;

static REDRAWS: AtomicU64 = AtomicU64::new(0);
/// Files whose camera motion is being analysed.
static ANALYSING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
const MAX_PLAYER_CONNECTIONS: usize = 8;
static PLAYER_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_PLAYER_CONNECTIONS);

/// Makes every open player draw again, after a change that is not in the project.
pub(super) fn redraw_all() {
    REDRAWS.fetch_add(1, Ordering::Release);
}

/// Analyses camera motion. Until it ends, players show the file's clips unstabilized instead of an error.
pub(super) fn analyse(
    dir: &std::path::Path, source: &std::path::Path, model: plastic_core::stabilize::StabilizeModel, refresh: bool,
    cancel: &plastic_media::cancel::Cancel, progress: impl FnMut(usize, usize),
) -> Result<()> {
    struct Running<'a>(&'a std::path::Path);
    impl Drop for Running<'_> {
        fn drop(&mut self) {
            let mut files = lock(&ANALYSING);
            if let Some(at) = files.iter().position(|file| file == self.0) { files.swap_remove(at); }
            redraw_all();
        }
    }
    lock(&ANALYSING).push(source.to_owned());
    let _running = Running(source);
    redraw_all();
    plastic_media::stabilize::analyze_model(dir, source, model, refresh, cancel, progress).map(drop)
}

#[derive(serde::Deserialize)]
pub(super) struct Target { project: String }

pub(super) async fn upgrade(State(remote): State<Arc<Remote>>, Query(target): Query<Target>, socket: WebSocketUpgrade) -> Response {
    use axum::{http::StatusCode, response::IntoResponse};
    let Ok(permit) = PLAYER_SLOTS.try_acquire() else {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many preview streams are open.").into_response();
    };
    socket.max_message_size(1 << 20).on_upgrade(move |socket| async move {
        let _permit = permit;
        let session = tokio::task::spawn_blocking(move || remote.session(&target.project)).await;
        if let Ok(Ok(session)) = session { serve(session, socket).await; }
    })
}

#[derive(serde::Deserialize, Debug)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Ask {
    /// Show one frame.
    Seek { #[serde(rename = "gen")] generation: u32, frame: u64, #[serde(default = "still_quality")] quality: u8 },
    Play { #[serde(rename = "gen")] generation: u32, from: u64, to: Option<u64>, #[serde(default)] kbps: Option<u32>, #[serde(default)] half_rate: bool },
    Stop,
    /// The frame the phone is showing. Lets the Mac pace itself and restart there after an edit.
    At { frame: u64 },
    /// Show an unfinished edit, such as a drag, without saving it. An empty list goes back to the project.
    Draft { ops: Vec<Op> },
    /// Show a title or caption with the text that is being typed.
    DraftText { item: String, text: String },
    /// Preview-only before/after compare ("grade" or "stabilize"). None clears compare.
    Compare { mode: Option<String>, item: Option<String> },
}

fn still_quality() -> u8 { 70 }

/// What waits to be sent. Only the newest still matters; stream data keeps its order.
pub(super) struct Outbox {
    pub generation: AtomicU32,
    pub still: Mutex<Option<(u32, Bytes)>>,
    pub ready: Notify,
    pub stream: async_mpsc::Sender<(u32, Message)>,
}

impl Outbox {
    pub fn say(&self, generation: u32, mut body: Value) {
        body["gen"] = json!(generation);
        let _ = self.stream.blocking_send((generation, Message::Text(body.to_string().into())));
    }
}

/// Takes a pending still only if it still matches the newest seek/play generation.
pub(super) fn take_still(outbox: &Outbox) -> Option<Bytes> {
    let (generation, still) = lock(&outbox.still).take()?;
    (generation == outbox.generation.load(Ordering::Acquire)).then_some(still)
}

fn coalesces(newest: &Ask, next: &Ask) -> bool {
    (matches!(newest, Ask::Seek { .. }) && matches!(next, Ask::Seek { .. }))
        || (matches!(newest, Ask::Draft { .. } | Ask::DraftText { .. })
            && matches!(next, Ask::Draft { .. } | Ask::DraftText { .. }))
        || (matches!(newest, Ask::At { .. }) && matches!(next, Ask::At { .. }))
}

pub(super) fn packet(kind: u8, flags: u8, generation: u32, position: i64, payload: &[u8]) -> Bytes {
    let mut out = Vec::with_capacity(16 + payload.len());
    out.extend_from_slice(&[kind, flags, 0, 0]);
    out.extend_from_slice(&generation.to_le_bytes());
    out.extend_from_slice(&position.to_le_bytes());
    out.extend_from_slice(payload);
    out.into()
}

async fn serve(session: Arc<session::Session>, mut socket: WebSocket) {
    let (stream, mut queue) = async_mpsc::channel(256);
    let outbox = Arc::new(Outbox { generation: AtomicU32::new(0), still: Mutex::new(None), ready: Notify::new(), stream });
    let (asks, inbox) = mpsc::sync_channel(256);
    let thread = std::thread::Builder::new().name("remote-player".into()).spawn({
        let outbox = outbox.clone();
        move || {
            if let Err(error) = Player::run(&session, &inbox, &outbox) {
                let generation = outbox.generation.load(Ordering::Acquire);
                outbox.say(generation, json!({"t": "error", "message": format!("{error:#}")}));
            }
        }
    });
    if thread.is_err() { return; }
    let mut ping = tokio::time::interval(Duration::from_secs(10));
    let mut silent = 0;
    loop {
        let sent = tokio::select! {
            message = socket.recv() => {
                silent = 0;
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let Ok(ask) = serde_json::from_str::<Ask>(&text) else { break };
                        if let Ask::Seek { generation, .. } | Ask::Play { generation, .. } = &ask {
                            outbox.generation.store(*generation, Ordering::Release);
                        }
                        // The player empties this in one go, so a full queue means that it hangs.
                        if asks.try_send(ask).is_err() { break; }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
                Ok(())
            }
            () = outbox.ready.notified() => {
                match take_still(&outbox) {
                    Some(still) => control::send(&mut socket, Message::Binary(still)).await,
                    None => Ok(()),
                }
            }
            Some((generation, message)) = queue.recv() => {
                if generation == outbox.generation.load(Ordering::Acquire) { control::send(&mut socket, message).await } else { Ok(()) }
            }
            _ = ping.tick() => {
                silent += 1;
                if silent > 2 { break; }
                control::send(&mut socket, Message::Ping(Default::default())).await
            }
        };
        if sent.is_err() { break; }
    }
    // Dropping `asks` and `queue` ends the player thread and its encoders.
}

struct Player<'a> {
    session: &'a session::Session,
    outbox: &'a Arc<Outbox>,
    project: Arc<Project>,
    /// The project with an unfinished edit applied.
    draft: Option<Arc<Project>>,
    compare: Option<(String, Option<String>)>,
    version: u64,
    redraws: u64,
    requests: Sender<RenderRequest>,
    projects: Sender<(u64, Arc<Project>)>,
    results: Receiver<Result<Rendered, RenderFailure>>,
    /// What the renderer finds out about the people behind captions.
    detection: Receiver<caption_layer::DetectionUpdate>,
    ahead: SharedAhead,
    /// The renderer's own request counter. Edits renew it too, so it is not the phone's generation.
    request: u64,
    generation: u32,
    target: u64,
    quality: u8,
    waiting: bool,
    /// When the current paused frame render began or last sent a progress heartbeat.
    waiting_since: Option<Instant>,
    playing: Option<Playing>,
    /// Declared last so `playing` kills encoder processes before Drop joins the renderer thread.
    _renderer: RendererLifetime,
}

struct Playing {
    next: u64,
    end: u64,
    /// The end that the phone asked for. Without one, playing goes on to the end of the project, also after an edit.
    to: Option<u64>,
    /// The last frame the phone said it showed.
    heard: Arc<AtomicU64>,
    video: Encoder,
    _sound: Sound,
    kbps: Option<u32>,
    half_rate: bool,
    stalled: Option<Instant>,
}

impl<'a> Player<'a> {
    fn run(session: &'a session::Session, inbox: &mpsc::Receiver<Ask>, outbox: &'a Arc<Outbox>) -> Result<()> {
        let (project, version) = session.project();
        let (requests, projects, results, detection, ahead, renderer) =
            spawn_renderer(session.dir.clone(), (*project).clone(), PreviewCache::new(false)?);
        let mut player = Player {
            session, outbox, project, draft: None, compare: None, version,
            redraws: REDRAWS.load(Ordering::Acquire),
            requests, projects, results, detection, ahead,
            request: 0, generation: 0, target: 0, quality: still_quality(), waiting: false, waiting_since: None, playing: None,
            _renderer: renderer,
        };
        loop {
            let wait = if player.playing.is_some() || player.waiting { 2 } else { 30 };
            match inbox.recv_timeout(Duration::from_millis(wait)) {
                Ok(ask) => {
                    let mut newest = ask;
                    // A fast scrub queues many seeks. Only the last one is worth rendering.
                    while let Ok(next) = inbox.try_recv() {
                        if !coalesces(&newest, &next) {
                            player.ask(newest)?;
                        }
                        newest = next;
                    }
                    player.ask(newest)?;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            if player.session.version() != player.version { player.adopt()?; }
            let redraws = REDRAWS.load(Ordering::Acquire);
            if redraws != player.redraws {
                player.redraws = redraws;
                if let Ok(mut ahead) = player.ahead.lock() { ahead.invalidate(); }
                player.renew()?;
            }
            player.collect()?;
            player.note_subjects();
            player.pump()?;
        }
    }

    fn total(&self) -> u64 { frame_count(&self.project) }

    fn ask(&mut self, ask: Ask) -> Result<()> {
        match ask {
            Ask::Seek { generation, frame, quality } => {
                self.playing = None;
                self.generation = generation;
                self.quality = quality.clamp(20, 95);
                self.show(frame);
            }
            Ask::Play { generation, from, to, kbps, half_rate } => {
                self.generation = generation;
                self.play(from, to, kbps, half_rate)?;
            }
            Ask::Stop => self.playing = None,
            Ask::At { frame } => if let Some(playing) = &self.playing {
                playing.heard.fetch_max(frame.min(playing.end), Ordering::Relaxed);
            },
            Ask::Draft { ops } => {
                if ops.is_empty() && self.draft.take().is_none() { return Ok(()); }
                if ops.is_empty() { return self.submit(true); }
                self.show_draft(if ops.len() == 1 { ops.into_iter().next().expect("one op") } else { Op::Batch { ops } })?;
            }
            Ask::DraftText { item, text } => {
                if text.len() > 10_000 { return Ok(()); }
                let set = ops::find(&self.project, &item)
                    .and_then(|(row, column)| canvas::text_draft(&self.project.tracks[row].items[column], &text));
                if let Some(set) = set { self.show_draft(Op::Patch { item, set })?; }
            }
            Ask::Compare { mode, item } => {
                let next = mode.filter(|m| m == "grade" || m == "stabilize").map(|m| (m, item));
                if next == self.compare { return Ok(()); }
                self.compare = next;
                self.renew()?;
            }
        }
        Ok(())
    }

    fn show_draft(&mut self, op: Op) -> Result<()> {
        let frame = self.playing.as_ref().map_or(self.target, |playing| playing.heard.load(Ordering::Relaxed));
        // An animated value shows its keyframes, so the draft moves the keyframe, as the saved edit will.
        let op = keyed_edit::keyed_op(&self.project, op, Time::of_frame(frame, self.project.canvas.fps));
        // A drag can pass through values that do not apply. Keep the last good picture.
        let Ok(state) = prepare_project_edit(&self.project, &op) else { return Ok(()) };
        self.draft = Some(Arc::new(state.project));
        self.submit(true)
    }

    /// Takes in a saved edit. Pictures that it did not touch stay cached.
    fn adopt(&mut self) -> Result<()> {
        (self.project, self.version) = self.session.project();
        self.draft = None;
        self.renew()
    }

    /// Draws again. Playing goes on from the frame that the phone shows.
    fn renew(&mut self) -> Result<()> {
        let resume = self.playing.take().map(|playing| (playing.heard.load(Ordering::Relaxed), playing.to, playing.kbps, playing.half_rate));
        self.submit(resume.is_none())?;
        if let Some((from, to, kbps, half_rate)) = resume && self.total() > 0 {
            self.play(from, to, kbps, half_rate)?;
        }
        Ok(())
    }

    fn submit(&mut self, still: bool) -> Result<()> {
        let base = self.draft.clone().unwrap_or_else(|| self.project.clone());
        let base = lock(&ANALYSING).iter().fold(base, |project, source| {
            bf22_stabilize::without_source(&project, &self.session.dir, source).map_or(project, Arc::new)
        });
        let project = match &self.compare {
            Some((mode, item)) if mode == "grade" => item.as_deref()
                .and_then(|id| u1_inspector_preview::without_grade(&base, id))
                .map(Arc::new)
                .unwrap_or(base),
            Some((mode, _)) if mode == "stabilize" => bf22_stabilize::without_stabilize(&base)
                .map(Arc::new)
                .unwrap_or(base),
            _ => base,
        };
        // While playing, the renderer works ahead of the frame that playing started from.
        if let Some(playing) = &self.playing { self.target = playing.next; }
        self.target = self.target.min(self.total().saturating_sub(1));
        self.request += 1;
        if self.draft.is_none() && self.compare.is_none() {
            lock(&captions::SUBJECTS).remove(&self.session.id);
        }
        submit_picture_revision(&self.ahead, &self.projects, project, self.target, self.request)?;
        self.want(self.target, still);
        Ok(())
    }

    /// Keeps what the renderer says about the people behind captions, for the caption panel.
    fn note_subjects(&self) {
        let Ok(version) = self.ahead.lock().map(|ahead| ahead.version) else { return };
        let keep = self.draft.is_none() && self.compare.is_none();
        for (revision, report) in self.detection.try_iter() {
            if keep && revision == version {
                lock(&captions::SUBJECTS).entry(self.session.id.clone()).or_default().record(report);
            }
        }
    }

    fn show(&mut self, frame: u64) {
        self.target = frame.min(self.total().saturating_sub(1));
        self.request += 1;
        if let Ok(mut ahead) = self.ahead.lock() {
            ahead.window = PAUSED_AHEAD;
            ahead.set_cadence(playback_rate::Cadence::default());
        }
        self.want(self.target, true);
    }

    /// Asks for a frame. `still` sends it at once when it is drawn already. A play that starts must not: the phone
    /// takes a still of the same generation for a stream that failed.
    fn want(&mut self, frame: u64, still: bool) {
        if self.total() == 0 { return; }
        let request = RenderRequest { frame, generation: self.request };
        self.waiting = request_seek(&self.ahead, &self.requests, request, true);
        self.waiting_since = self.waiting.then(Instant::now);
        if still && !self.waiting && self.playing.is_none() {
            let cached = self.ahead.lock().ok().and_then(|mut ahead| ahead.hit(frame));
            if let Some(bgra) = cached { self.send_still(frame, &bgra); }
        }
    }

    fn collect(&mut self) -> Result<()> {
        loop {
            match self.results.try_recv() {
                Ok(Ok(rendered)) if rendered.generation == self.request => {
                    self.waiting = false;
                    self.waiting_since = None;
                    if self.playing.is_none() { self.send_still(rendered.frame, &rendered.bgra); }
                }
                Ok(Err(failure)) if failure.generation.is_none_or(|generation| generation == self.request) => {
                    self.waiting = false;
                    self.waiting_since = None;
                    self.playing = None;
                    self.outbox.say(self.generation, json!({"t": "error", "frame": failure.frame, "message": failure.message}));
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => anyhow::bail!("The preview renderer stopped."),
            }
        }
    }

    fn send_still(&self, frame: u64, bgra: &[u8]) {
        let (width, height) = u6d_aspect::raster(&self.project.canvas);
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let mut jpeg = Vec::new();
        let encoded = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, self.quality)
            .encode(&rgb, width, height, image::ExtendedColorType::Rgb8);
        if encoded.is_ok() {
            *lock(&self.outbox.still) = Some((self.generation, packet(STILL, 0, self.generation, frame as i64, &jpeg)));
            self.outbox.ready.notify_one();
            self.session.keep_picture(session::Picture {
                frame, version: self.version, playing: false, draft: self.draft.is_some(), compare: self.compare.clone(), size: (width, height), bgra: bgra.to_vec(),
            });
        }
    }

    fn play(&mut self, from: u64, to: Option<u64>, kbps: Option<u32>, half_rate: bool) -> Result<()> {
        self.playing = None;
        let total = self.total();
        anyhow::ensure!(total > 0, "Add something to the timeline first.");
        let end = to.map_or(total, |to| to.clamp(1, total));
        let from = from.min(end.saturating_sub(1));
        let fps = self.project.canvas.fps;
        // A reduced rate needs an even number of project frames per second.
        let half_rate = half_rate && fps >= 48;
        let size = u6d_aspect::raster(&self.project.canvas);
        let heard = Arc::new(AtomicU64::new(from));
        let shown_fps = if half_rate { fps / 2 } else { fps };
        let video = Encoder::start(size, shown_fps, kbps.unwrap_or(2500).clamp(200, 12_000), self.generation, self.outbox.clone())?;
        let sound = Sound::start(self.project.clone(), self.session.dir.clone(), from, end, heard.clone(), self.generation, self.outbox.clone())?;
        self.target = from;
        self.request += 1;
        self.want(from, false);
        if let Ok(mut ahead) = self.ahead.lock() {
            ahead.window = AHEAD;
            ahead.set_cadence(if half_rate { playback_rate::Cadence::Alternate } else { playback_rate::Cadence::EveryFrame });
        }
        self.outbox.say(self.generation, json!({"t": "playing", "from": from, "end": end, "fps": shown_fps, "width": size.0, "height": size.1}));
        self.playing = Some(Playing { next: from, end, to, heard, video, _sound: sound, kbps, half_rate, stalled: None });
        Ok(())
    }

    /// Moves finished pictures into the encoder, and reports long paused renders so the phone waits instead of reconnecting.
    fn pump(&mut self) -> Result<()> {
        let fps = u64::from(self.project.canvas.fps);
        let Some(playing) = &mut self.playing else {
            if should_report_render(self.waiting, self.waiting_since, Duration::from_millis(1000)) {
                self.waiting_since = Some(Instant::now());
                self.outbox.say(self.generation, json!({"t": "rendering", "frame": self.target}));
            }
            return Ok(());
        };
        for _ in 0..8 {
            if playing.next >= playing.end { playing.video.finish(playing.end - 1); return Ok(()); }
            if playing.next > playing.heard.load(Ordering::Relaxed).saturating_add(LEAD_SECONDS * fps) { return Ok(()); }
            if !playing.video.has_room() { return Ok(()); }
            let Ok(mut ahead) = self.ahead.lock() else { anyhow::bail!("The preview cache stopped.") };
            let graphic_failure = ahead.code_failure.clone().filter(|(frame, _)| *frame <= playing.next);
            let picture_failure = ahead.picture_failure.filter(|frame| *frame <= playing.next);
            // Asking for a frame moves the renderer past it, so ask only for one that is there.
            let ready = ahead.cache.contains_key(&playing.next);
            let Some(bgra) = ready.then(|| ahead.hit(playing.next)).flatten() else {
                drop(ahead);
                if let Some((frame, message)) = graphic_failure {
                    self.outbox.say(self.generation, json!({"t": "error", "frame": frame, "message": message}));
                    self.playing = None;
                } else if let Some(frame) = picture_failure {
                    // Drawn alone, the frame tells why it failed.
                    self.playing = None;
                    self.show(frame);
                } else if playing.stalled.is_none() {
                    playing.stalled = Some(Instant::now());
                } else if playing.stalled.is_some_and(|since| since.elapsed() > Duration::from_millis(400)) {
                    playing.stalled = Some(Instant::now());
                    self.outbox.say(self.generation, json!({"t": "rendering", "frame": playing.next}));
                }
                return Ok(());
            };
            drop(ahead);
            playing.stalled = None;
            if playing.next % (fps / 3).max(1) == 0 {
                self.session.keep_picture(session::Picture {
                    frame: playing.next, version: self.version, playing: true, draft: self.draft.is_some(), compare: self.compare.clone(), size: u6d_aspect::raster(&self.project.canvas), bgra: bgra.clone(),
                });
            }
            playing.video.push(playing.next, bgra);
            let step = if playing.half_rate { playback_rate::Cadence::Alternate } else { playback_rate::Cadence::EveryFrame };
            playing.next = step.next(playing.next, frame_count(&self.project));
        }
        Ok(())
    }
}

/// An encoder process that ends with its owner.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn has_x264() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-encoders"]).stdin(Stdio::null())
        .output().is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(" libx264 ")))
}

pub(super) struct Encoder {
    frames: Option<SyncSender<(u64, Vec<u8>)>>,
    queued: Arc<AtomicU64>,
    last: Arc<AtomicU64>,
    _process: Process,
}

impl Encoder {
    pub fn start(size: (u32, u32), fps: u32, kbps: u32, generation: u32, outbox: Arc<Outbox>) -> Result<Self> {
        // H.264 needs even sides.
        let (width, height) = (size.0 & !1, size.1 & !1);
        // Below this rate a full-size picture turns to blocks. Half size stays clear.
        let shrink = if kbps < 700 { 2 } else { 1 };
        let (small_w, small_h) = (width / shrink & !1, height / shrink & !1);
        let rate = format!("{kbps}k");
        let mut command = Command::new("ffmpeg");
        command.args(["-nostdin", "-v", "error", "-probesize", "32", "-analyzeduration", "0", "-f", "rawvideo", "-pix_fmt", "bgra"])
            .args(["-s", &format!("{}x{}", size.0, size.1), "-r", &fps.to_string(), "-i", "pipe:0"])
            .args(["-vf", &format!("crop={width}:{height}:0:0,scale={small_w}:{small_h}:out_color_matrix=bt709:out_range=tv,format=yuv420p")])
            // x264 answers in about 40 ms. VideoToolbox needs about 170 ms to start.
            .args(if has_x264() { &["-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency"][..] }
                else { &["-c:v", "h264_videotoolbox", "-realtime", "1", "-allow_sw", "1"][..] })
            .args(["-profile:v", "high", "-b:v", &rate, "-maxrate", &rate, "-bufsize", &rate, "-bf", "0", "-g", &(fps * 2).to_string()])
            .args(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv"])
            .args(["-bsf:v", "h264_metadata=aud=insert,dump_extra=freq=keyframe", "-flush_packets", "1", "-f", "h264", "pipe:1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut process = Process(command.spawn().context("start the preview encoder")?);
        let mut stdin = process.0.stdin.take().context("encoder input")?;
        let mut stdout = process.0.stdout.take().context("encoder output")?;
        let (frames, input) = mpsc::sync_channel::<(u64, Vec<u8>)>(4);
        let queued = Arc::new(AtomicU64::new(0));
        let last = Arc::new(AtomicU64::new(0));
        let order: Arc<Mutex<VecDeque<u64>>> = Default::default();
        std::thread::Builder::new().name("remote-encode".into()).spawn({
            let (order, queued) = (order.clone(), queued.clone());
            move || {
                for (frame, bgra) in input {
                    queued.fetch_sub(1, Ordering::AcqRel);
                    lock(&order).push_back(frame);
                    if stdin.write_all(&bgra).is_err() { return; }
                }
            }
        })?;
        std::thread::Builder::new().name("remote-video".into()).spawn({
            let last = last.clone();
            move || {
                let mut split = AccessUnits::default();
                let mut buffer = vec![0; 1 << 16];
                let send = |unit: Vec<u8>| {
                    let Some(frame) = lock(&order).pop_front() else { return true };
                    let flags = if is_keyframe(&unit) { KEYFRAME } else { 0 };
                    outbox.stream.blocking_send((generation, Message::Binary(packet(VIDEO, flags, generation, frame as i64, &unit)))).is_ok()
                };
                loop {
                    match stdout.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => for unit in split.push(&buffer[..read]) { if !send(unit) { return; } },
                    }
                }
                if let Some(unit) = split.end() { send(unit); }
                let end = last.load(Ordering::Acquire);
                if end > 0 { outbox.say(generation, json!({"t": "ended", "frame": end - 1})); }
            }
        })?;
        Ok(Self { frames: Some(frames), queued, last, _process: process })
    }

    pub fn has_room(&self) -> bool { self.queued.load(Ordering::Acquire) < 4 }

    pub fn push(&self, frame: u64, bgra: Vec<u8>) {
        if let Some(frames) = &self.frames {
            self.queued.fetch_add(1, Ordering::AcqRel);
            if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = frames.try_send((frame, bgra)) {
                self.queued.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Closes the input, so the encoder writes out what it holds and the phone hears that the end came.
    pub fn finish(&mut self, last: u64) {
        if self.frames.is_some() {
            self.last.store(last + 1, Ordering::Release);
            self.frames = None;
        }
    }
}

/// Splits an Annex B stream at access unit delimiters.
#[derive(Default)]
struct AccessUnits {
    buffer: Vec<u8>,
    scanned: usize,
}

const DELIMITER: [u8; 5] = [0, 0, 0, 1, 9];

impl AccessUnits {
    fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.buffer.extend_from_slice(bytes);
        let mut units = vec![];
        let mut from = self.scanned.max(1);
        while let Some(at) = self.buffer.get(from..).and_then(|rest| rest.windows(5).position(|bytes| bytes == DELIMITER)) {
            let rest = self.buffer.split_off(from + at);
            units.push(std::mem::replace(&mut self.buffer, rest));
            from = 1;
        }
        self.scanned = self.buffer.len().saturating_sub(4);
        units
    }

    fn end(self) -> Option<Vec<u8>> {
        (!self.buffer.is_empty()).then_some(self.buffer)
    }
}

fn is_keyframe(unit: &[u8]) -> bool {
    unit.windows(4).any(|bytes| bytes[..3] == [0, 0, 1] && bytes[3] & 0x1f == 5)
}

/// Mixes, encodes and sends the sound for one play. Ends when dropped.
pub(super) struct Sound {
    stop: Arc<AtomicBool>,
    _process: Process,
}

impl Drop for Sound {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); }
}

impl Sound {
    pub fn start(
        project: Arc<Project>, dir: PathBuf, from: u64, end: u64, heard: Arc<AtomicU64>, generation: u32, outbox: Arc<Outbox>,
    ) -> Result<Self> {
        let mut process = Process(Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-probesize", "32", "-analyzeduration", "0", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"])
            .args(["-c:a", "aac", "-b:a", "128k", "-flush_packets", "1", "-f", "adts", "pipe:1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("start the sound encoder")?);
        let mut stdin = process.0.stdin.take().context("sound input")?;
        let mut stdout = process.0.stdout.take().context("sound output")?;
        let stop = Arc::new(AtomicBool::new(false));
        let fps = project.canvas.fps;
        let sample = move |frame: u64| Time::of_frame(frame, fps).sample_ceil(SAMPLE_RATE);
        let (start, end) = (sample(from), sample(end));
        let peaks: Arc<Mutex<VecDeque<[f32; 2]>>> = Default::default();
        std::thread::Builder::new().name("remote-mix".into()).spawn({
            let (stop, peaks, outbox) = (stop.clone(), peaks.clone(), outbox.clone());
            move || {
                let mut at_rate = (*project).clone();
                at_rate.canvas.sample_rate = SAMPLE_RATE;
                let segments = plastic_core::plan::audio_segments_with_solo(&at_rate);
                let lookup = move |media: &str| at_rate.media_path(&dir, media);
                let mut mixer = plastic_media::audio::Mixer::new(segments, Box::new(lookup), SAMPLE_RATE, start);
                let mut chunk = vec![0f32; AAC_FRAME * 2];
                let mut at = start;
                let mut told = false;
                while at < end && !stop.load(Ordering::Acquire) {
                    let limit = sample(heard.load(Ordering::Relaxed).min(end)).saturating_add(LEAD_SECONDS * u64::from(SAMPLE_RATE));
                    if at > limit {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    if let Err(error) = mixer.fill(&mut chunk) {
                        if !std::mem::replace(&mut told, true) {
                            outbox.say(generation, json!({"t": "sound_error", "message": format!("{error:#}")}));
                        }
                        chunk.fill(0.0);
                    }
                    let peak = chunk.as_chunks::<2>().0.iter().fold([0f32; 2], |peak, s| [peak[0].max(s[0].abs()), peak[1].max(s[1].abs())]);
                    lock(&peaks).push_back(peak);
                    let bytes: Vec<u8> = chunk.iter().flat_map(|sample| sample.to_le_bytes()).collect();
                    if stdin.write_all(&bytes).is_err() { return; }
                    at += AAC_FRAME as u64;
                }
            }
        })?;
        std::thread::Builder::new().name("remote-sound".into()).spawn(move || {
            // The encoder's first packet holds silence from before the start.
            let mut at = start as i64 - AAC_FRAME as i64;
            let mut buffer = Vec::new();
            let mut read = vec![0; 1 << 14];
            loop {
                match stdout.read(&mut read) {
                    Ok(0) | Err(_) => return,
                    Ok(count) => buffer.extend_from_slice(&read[..count]),
                }
                while let Some(length) = adts_length(&buffer).filter(|length| *length <= buffer.len()) {
                    let rest = buffer.split_off(length);
                    let frame = std::mem::replace(&mut buffer, rest);
                    let peak = if at < start as i64 { [0.; 2] } else { lock(&peaks).pop_front().unwrap_or_default() };
                    let mut payload = Vec::with_capacity(8 + frame.len());
                    payload.extend_from_slice(&peak[0].to_le_bytes());
                    payload.extend_from_slice(&peak[1].to_le_bytes());
                    payload.extend_from_slice(&frame);
                    if outbox.stream.blocking_send((generation, Message::Binary(packet(SOUND, 0, generation, at, &payload)))).is_err() { return; }
                    at += AAC_FRAME as i64;
                }
            }
        })?;
        Ok(Self { stop, _process: process })
    }
}

fn adts_length(bytes: &[u8]) -> Option<usize> {
    let header = bytes.get(..7)?;
    Some((usize::from(header[3] & 3) << 11 | usize::from(header[4]) << 3 | usize::from(header[5]) >> 5).max(7))
}

fn should_report_render(waiting: bool, since: Option<Instant>, after: Duration) -> bool {
    waiting && since.is_some_and(|at| at.elapsed() >= after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_units_split_at_delimiters_across_reads() {
        let stream = [&DELIMITER[..], &[0x10, 0, 0, 1, 0x65, 1, 2], &DELIMITER, &[0x30, 0, 0, 1, 0x41, 3]].concat();
        for cut in 1..stream.len() {
            let mut split = AccessUnits::default();
            let mut units = split.push(&stream[..cut]);
            units.extend(split.push(&stream[cut..]));
            units.extend(split.end());
            assert_eq!(units.len(), 2, "cut at {cut}");
            assert!(is_keyframe(&units[0]) && !is_keyframe(&units[1]));
            assert_eq!(units.concat(), stream);
        }
    }

    #[test]
    fn coalescing_keeps_clock_reports_before_other_commands() {
        assert!(coalesces(&Ask::At { frame: 1 }, &Ask::At { frame: 2 }));
        assert!(!coalesces(&Ask::At { frame: 5 }, &Ask::Draft { ops: vec![] }));
        assert!(!coalesces(&Ask::At { frame: 5 }, &Ask::Stop));
        assert!(coalesces(
            &Ask::Seek { generation: 1, frame: 1, quality: 70 },
            &Ask::Seek { generation: 2, frame: 2, quality: 70 },
        ));
    }

    #[test]
    fn stale_generation_stills_are_dropped() {
        let (stream, _rx) = async_mpsc::channel(1);
        let outbox = Outbox {
            generation: AtomicU32::new(5),
            still: Mutex::new(Some((4, Bytes::from_static(b"old")))),
            ready: Notify::new(),
            stream,
        };
        assert!(take_still(&outbox).is_none());
        *lock(&outbox.still) = Some((5, Bytes::from_static(b"fresh")));
        assert_eq!(take_still(&outbox), Some(Bytes::from_static(b"fresh")));
    }

    #[test]
    fn slow_still_render_reports_heartbeat_only_while_waiting() {
        let old = Instant::now() - Duration::from_secs(2);
        assert!(should_report_render(true, Some(old), Duration::from_secs(1)));
        assert!(!should_report_render(false, Some(old), Duration::from_secs(1)));
        assert!(!should_report_render(true, Some(Instant::now()), Duration::from_secs(1)));
    }
}
