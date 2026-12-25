use super::*;
use crate::chrome::{flex_row, short_time, text_button};
use crate::theme as t;
use plastic_core::{model::{Media, MediaKind}, time::Time};
use plastic_media::cancel::Cancel;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) fn https_host(url: &str) -> Option<&str> {
    if url.len() > 2048 || url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\') {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    (!host.is_empty() && !path.is_empty() && host.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-')))
        .then_some(host)
}

pub(crate) fn supported_reference(url: &str) -> bool {
    https_host(url).is_some_and(|host| matches!(host,
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "youtu.be" |
        "tiktok.com" | "www.tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com" |
        "instagram.com" | "www.instagram.com"))
}

pub(crate) fn capture(cmd: &mut Command, cancel: &Cancel, timeout: Duration) -> Result<Vec<u8>> {
    cancel.check()?;
    let mut child = cmd.process_group(0).stdin(Stdio::null())
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let stdout = child.stdout.take().context("download output pipe")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(4 * 1024 * 1024).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let start = Instant::now();
    let result = loop {
        let running = cancel.check().map_err(anyhow::Error::from)
            .and_then(|()| {
                anyhow::ensure!(start.elapsed() <= timeout, "Reference request timed out.");
                Ok(child.try_wait()?)
            });
        match running {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(45)),
            Err(error) => {
                let _ = Command::new("/bin/kill").args(["-KILL", "--"]).arg(format!("-{}", child.id())).status();
                let _ = child.kill();
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    let bytes = reader.join().map_err(|_| anyhow::anyhow!("reference reader stopped"))??;
    anyhow::ensure!(result?.success(), "Reference request failed. Check the link or try another.");
    Ok(bytes)
}

struct Inspected {
    url: String,
    title: String,
    duration: Option<f64>,
    picture: Option<Arc<RenderImage>>,
}

/// The title, length and picture address of a supported link.
pub(crate) fn describe(url: &str, cancel: &Cancel) -> Result<(String, Option<f64>, Option<String>)> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let managed = home.join("Library/Application Support/plastic/bin/yt-dlp");
    let ytdlp = std::env::var_os("PLASTIC_YT_DLP").map(PathBuf::from)
        .or_else(|| managed.is_file().then_some(managed)).unwrap_or_else(|| "yt-dlp".into());
    let mut command = Command::new(ytdlp);
    command.env("PATH", chat::tool_path()?).args(["--ignore-config", "--no-playlist", "--no-warnings",
        "--skip-download", "--dump-single-json", "--socket-timeout", "10", "--", url]);
    let metadata: serde_json::Value = serde_json::from_slice(&capture(&mut command, cancel, Duration::from_secs(45))
        .context("Inspect the reference with yt-dlp; run plastic download --update if needed")?)?;
    let title = metadata["title"].as_str().filter(|title| !title.is_empty()).context("No title returned")?;
    let duration = metadata["duration"].as_f64().filter(|duration| duration.is_finite() && *duration >= 0.);
    let thumbnail = metadata["thumbnail"].as_str().filter(|link| https_host(link).is_some_and(|host|
        [".ytimg.com", ".tiktokcdn.com", ".cdninstagram.com", ".fbcdn.net"].iter().any(|suffix| host.ends_with(suffix))));
    Ok((title.into(), duration, thumbnail.map(str::to_owned)))
}

fn inspect(url: String, cancel: &Cancel) -> Result<Inspected> {
    let (title, duration, thumbnail) = describe(&url, cancel)?;
    let picture = thumbnail.and_then(|link| {
        let bytes = capture(Command::new("/usr/bin/curl").args(["-fsS", "--proto", "=https",
            "--max-time", "8", "--max-filesize", "3000000", "--", &link]), cancel, Duration::from_secs(10)).ok()?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode().ok()?.thumbnail(240, 120).to_rgba8();
        let (width, height) = decoded.dimensions();
        let pixels = image::RgbaImage::from_raw(width, height, to_bgra(decoded.as_raw()))?;
        Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)])))
    });
    cancel.check()?;
    Ok(Inspected { url, title, duration, picture })
}

struct ImportFile { dir: PathBuf, path: PathBuf, id: String, keep: bool }

impl Drop for ImportFile {
    fn drop(&mut self) {
        if !self.keep { let _ = std::fs::remove_dir_all(&self.dir); }
    }
}

fn import(dir: &Path, url: &str, cancel: &Cancel) -> Result<ImportFile> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let id = format!("reference-{}-{serial}", std::process::id());
    let parent = dir.parent().context("Project library folder")?;
    let folder = parent.join(format!(".plastic-{id}-download"));
    std::fs::create_dir(&folder)?;
    let mut file = ImportFile { dir: folder, path: PathBuf::new(), id, keep: false };
    let cli = chat::plastic_cli().context("The plastic CLI is required to import a reference")?;
    let json: serde_json::Value = serde_json::from_slice(&capture(Command::new(cli)
        .env("PATH", chat::tool_path()?).args(["download", "--json", "--out"]).arg(&file.dir)
        .args(["--", url]), cancel, Duration::from_secs(300))?)?;
    let [path] = json["files"].as_array().context("Missing download output")?.as_slice() else {
        anyhow::bail!("Expected one downloaded clip");
    };
    file.path = Path::new(path.as_str().context("Invalid download path")?).canonicalize()?;
    anyhow::ensure!(file.path.starts_with(&file.dir) && file.path.is_file(), "Invalid downloaded clip");
    cancel.check()?;
    Ok(file)
}

impl ImportFile {
    fn publish(&mut self, project: &Path) -> Result<()> {
        let media = project.join("media");
        std::fs::create_dir_all(&media)?;
        anyhow::ensure!(media.symlink_metadata()?.is_dir() && media.canonicalize()? == media,
            "Project media folder must not be a symlink.");
        let name = self.path.file_name().context("Downloaded clip filename")?.to_owned();
        let destination = media.join(&self.id);
        anyhow::ensure!(matches!(destination.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound),
            "Reference media destination already exists.");
        std::fs::rename(&self.dir, &destination).context("Publish the completed reference download")?;
        self.dir = destination;
        self.path = self.dir.join(name);
        anyhow::ensure!(self.path.is_file(), "Published reference clip is missing");
        Ok(())
    }
}

enum Output { Inspect(Inspected), Import(ImportFile) }

#[derive(Default)]
pub(crate) struct ReferenceLink {
    preview: Option<Inspected>,
    pending: Option<(Cancel, Receiver<Result<Output>>, std::thread::JoinHandle<()>)>,
    status: Option<String>,
}

impl Drop for ReferenceLink {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl ReferenceLink {
    pub(crate) fn cancel(&mut self) {
        if let Some((cancel, _, worker)) = self.pending.take() {
            cancel.cancel();
            let _ = worker.join();
        }
    }
}

impl Preview {
    pub(crate) fn inspect_reference(&mut self, input: &str) {
        if self.no_activate { return; }
        self.chrome.reference = ReferenceLink::default();
        let url = input.trim().to_owned();
        if !supported_reference(&url) {
            self.chrome.reference.status = Some("Paste a supported HTTPS link from YouTube, TikTok or Instagram.".into());
            return;
        }
        self.start_reference("Inspecting reference…", move |cancel| inspect(url, cancel).map(Output::Inspect));
    }

    fn start_reference(&mut self, status: &str, run: impl FnOnce(&Cancel) -> Result<Output> + Send + 'static) {
        if self.no_activate || self.chrome.reference.pending.is_some() { return; }
        let (send, recv) = channel();
        let cancel = Cancel::default();
        let active = cancel.clone();
        let worker = match std::thread::Builder::new().name("plastic-reference-import".into())
            .spawn(move || { let _ = send.send(run(&active)); }) {
            Ok(worker) => worker,
            Err(error) => {
                self.chrome.reference.status = Some(format!("Could not start reference worker: {error}"));
                return;
            }
        };
        self.chrome.reference.pending = Some((cancel, recv, worker));
        self.chrome.reference.status = Some(status.into());
    }

    pub(crate) fn poll_reference_link(&mut self) -> bool {
        let state = &mut self.chrome.reference;
        let Some((_, recv, _)) = &state.pending else { return false };
        let reply = match recv.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("reference worker stopped")),
        };
        if let Some((_, _, worker)) = state.pending.take() { let _ = worker.join(); }
        let status = match reply {
            Ok(Output::Inspect(preview)) => { state.preview = Some(preview); None }
            Ok(Output::Import(mut file)) => {
                let result = (|| {
                    let remote = plastic_media::probe::probe(&file.path)?;
                    let video = remote.video.context("Downloaded reference has no video")?;
                    let duration = Time::try_from_secs(remote.duration).context("Invalid reference duration")?;
                    let name = state.preview.as_ref().context("Reference preview was closed")?.title.clone();
                    file.publish(&self.dir)?;
                    let id = &file.id;
                    let path = file.path.strip_prefix(&self.dir)?.to_owned();
                    let mut next = self.project.clone();
                    ops::add_media(&mut next, id, Media { name, path, kind: MediaKind::Video {
                        width: video.width, height: video.height, duration, has_audio: remote.audio.is_some(),
                    } })?;
                    file.keep = true;
                    Ok::<_, anyhow::Error>(next)
                })();
                match result {
                    Ok(next) => {
                        self.chrome.reference.preview = None;
                        self.commit_snapshot(next);
                        Some("Imported reference into the Library · Undo to remove".into())
                    }
                    Err(error) => Some(format!("Could not import reference: {error:#}")),
                }
            }
            Err(error) => Some(format!("{error:#}")),
        };
        self.chrome.reference.status = status;
        true
    }

    pub(crate) fn reference_card(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let state = &self.chrome.reference;
        if state.preview.is_none() && state.status.is_none() { return None; }
        let close = t::keyboard_button(text_button("reference-close", "Cancel / Close"))
            .on_click(cx.listener(|this, _, _, cx| { this.chrome.reference = ReferenceLink::default(); cx.notify(); }));
        let start = t::keyboard_button(text_button("reference-import", "Import"))
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(preview) = &this.chrome.reference.preview else { return };
                let (dir, url) = (this.dir.clone(), preview.url.clone());
                this.start_reference("Downloading reference…", move |cancel| import(&dir, &url, cancel).map(Output::Import));
                cx.notify();
            }));
        Some(div().id("reference-card").flex_none().p(px(t::XS)).bg(rgb(t::SURFACE))
            .when_some(state.preview.as_ref(), |card, preview| card.child(div().truncate().child(preview.title.clone()))
                .when_some(preview.duration, |card, duration| card.child(short_time(duration)))
                .when_some(preview.picture.clone(), |card, picture| card.child(
                    img(picture).h(px(70.)).w_full().object_fit(gpui::ObjectFit::Contain))))
            .when_some(state.status.clone(), |card, status| card.child(div().truncate().child(status)))
            .child(flex_row().gap(px(t::XS)).child(close)
                .when(state.pending.is_none() && state.preview.is_some(), |row| row.child(start)))
            .into_any_element())
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_reference.rs"]
mod tests;
