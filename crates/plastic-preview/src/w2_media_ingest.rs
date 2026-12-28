use super::*;
use crate::chrome::flex_row;
use crate::theme as t;
use gpui::AnyElement;
use plastic_media::cancel::Cancel;
use std::path::Path;

pub(crate) enum Conversion {
    Image,
    Video,
}

impl Conversion {
    pub(crate) fn for_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "heic" | "heif" | "tif" | "tiff" | "bmp" => Some(Self::Image),
            "avi" | "wmv" | "flv" | "mts" | "m2ts" => Some(Self::Video),
            _ => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Image => "Converting image",
            Self::Video => "Converting media",
        }
    }

    fn publish(self, dir: &Path, input: &Path, cancel: &Cancel, send: Sender<Result<PathBuf>>) {
        let _ = send.send(self.run(dir, input, cancel));
    }

    pub(crate) fn run(self, dir: &Path, input: &Path, cancel: &Cancel) -> Result<PathBuf> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        cancel.check()?;
        let parent = dir.canonicalize()?.join("media");
        match std::fs::create_dir(&parent) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        anyhow::ensure!(parent.symlink_metadata()?.is_dir() && parent.canonicalize()? == parent,
            "project media directory must not be a symlink");
        let extension = match self {
            Self::Image => "png",
            Self::Video => "mp4",
        };
        let stem = input.file_stem().context("source filename")?.to_string_lossy();
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let name = format!("{stem}-converted-{}-{serial}.{extension}", std::process::id());
        let out = parent.join(name);
        export_progress::run(&out, false, cancel, |staged| {
            let command = || {
                let mut cmd = std::process::Command::new("ffmpeg");
                cmd.args(["-nostdin", "-hide_banner", "-v", "error", "-i"]).arg(input);
                cmd
            };
            if matches!(self, Self::Video) {
                return plastic_media::encode::h264_file(staged, || {
                    let mut cmd = command();
                    cmd.args(["-map", "0:v:0", "-map", "0:a:0?", "-threads", "2",
                        "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-pix_fmt", "yuv420p",
                        "-c:a", "aac", "-f", "mp4"]);
                    Ok(cmd)
                });
            }
            let result = command().args(["-map", "0:v:0", "-frames:v", "1", "-c:v", "png", "-f", "image2"])
                .arg(staged).output()?;
            anyhow::ensure!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr).trim());
            anyhow::ensure!(staged.metadata()?.len() > 0, "conversion produced no media");
            Ok(())
        })?;
        Ok(out)
    }
}

pub(crate) struct IngestCard {
    input: String,
    pending: &'static str,
    result: Receiver<Result<PathBuf>>,
    place: bool,
    cancel: Cancel,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Drop for IngestCard {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}


impl Preview {
    pub(crate) fn proof_ingest_media(&mut self, name: &std::path::Path) -> Result<()> {
        anyhow::ensure!(name.components().all(|c| matches!(c, std::path::Component::Normal(_))),
            "conversion proof expects a project-relative file");
        let root = self.dir.canonicalize()?;
        let path = root.join(name).canonicalize()?;
        anyhow::ensure!(path.starts_with(root) && path.is_file() && Conversion::for_path(&path).is_some(),
            "choose a convertible file owned by the project");
        self.ingest_files(&[path]);
        Ok(())
    }

    pub(crate) fn ingest_files(&mut self, paths: &[PathBuf]) {
        self.ingest_files_with(paths, true);
    }

    pub(crate) fn ingest_catalog(&mut self, paths: &[PathBuf]) {
        self.ingest_files_with(paths, false);
    }

    fn ingest_files_with(&mut self, paths: &[PathBuf], place: bool) {
        let mut unchanged = Vec::new();
        for path in paths {
            let Some(conversion) = Conversion::for_path(path) else {
                unchanged.push(path.clone());
                continue;
            };
            let Ok(path) = path.canonicalize() else {
                continue;
            };
            let input = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let pending = conversion.label();
            let dir = self.dir.clone();
            let (send, result) = channel();
            let cancel = Cancel::new();
            let worker_cancel = cancel.clone();
            match std::thread::Builder::new().name("plastic-media-ingest".into())
                .spawn(move || conversion.publish(&dir, &path, &worker_cancel, send))
            {
                Ok(worker) => self.chrome.ingest.push(IngestCard {
                    input, pending, result, place, cancel, worker: Some(worker),
                }),
                Err(error) => self.chrome.ingest_errors.push((input, format!("Could not start conversion: {error}"))),
            }
        }
        if !unchanged.is_empty() { self.add_files_to_project(&unchanged, place); }
    }

    pub(crate) fn poll_ingest(&mut self) {
        let mut ready = Vec::new();
        let mut pending = Vec::new();
        for mut file in self.chrome.ingest.drain(..) {
            let result = match file.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    pending.push(file);
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("worker did not finish")),
            };
            if let Some(worker) = file.worker.take() { let _ = worker.join(); }
            ready.push((file.input.clone(), result, file.place));
        }
        self.chrome.ingest = pending;
        for (name, result, place) in ready {
            match result {
                Ok(path) => {
                    self.add_files_to_project(std::slice::from_ref(&path), place);
                    if self.project.media.keys().any(|id| {
                        self.project
                            .media_path(&self.dir, id)
                            .and_then(|path| path.canonicalize().ok())
                            .as_ref()
                            == Some(&path)
                    }) {
                        self.chrome.converted_media.insert(path);
                        self.note = Some(format!("Converted {name}"));
                    }
                }
                Err(error) => self.chrome.ingest_errors.push((name, format!("{error:#}"))),
            }
        }
        let count = self.chrome.ingest_errors.len();
        if count > 8 { self.chrome.ingest_errors.drain(..count - 8); }
    }

    pub(crate) fn stop_ingest_workers(&mut self) {
        for file in &self.chrome.ingest { file.cancel.cancel(); }
        for mut file in self.chrome.ingest.drain(..) {
            if let Some(worker) = file.worker.take() { let _ = worker.join(); }
        }
    }

    pub(crate) fn ingest_cards(&self) -> Option<AnyElement> {
        if self.chrome.ingest.is_empty() && self.chrome.ingest_errors.is_empty() { return None; }
        let line = |name: String, status: String| {
            flex_row()
                .justify_between()
                .gap(px(t::XS))
            .text_size(px(t::META)).child(div().truncate().child(name))
                .child(div().text_color(rgb(t::SECONDARY)).child(status))
        };
        Some(div().max_h(px(96.)).id("media-ingest").overflow_y_scroll().px(px(t::LG)).py(px(t::XS))
                .children(
                    self.chrome
                        .ingest
                        .iter()
                        .map(|card| line(card.input.clone(), card.pending.into())),
                )
                .children(
                    self.chrome
                        .ingest_errors
                        .iter()
                        .enumerate()
                        .map(|(i, (name, error))| {
                line(name.clone(), "Conversion failed".into()).id(("ingest-error", i)).tooltip(t::tip(error.clone()))
                                .child(
                                    self.chrome
                                        .measured
                                        .mark(format!("library_conversion_error_{i}")),
                                )
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_videotoolbox_ingest_preserves_picture_and_audio() -> Result<()> {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let root = std::env::temp_dir().join(format!("plastic-v1-ingest-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let root = Scratch(root);
        let input = root.0.join("odd-size.avi");
        let made = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=s=319x179:r=12:d=1",
                "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1",
                "-c:v", "ffv1", "-pix_fmt", "bgr0", "-c:a", "pcm_s16le"])
            .arg(&input).output()?;
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));

        let out = Conversion::for_path(&input).unwrap().run(&root.0, &input, &Cancel::new())?;
        assert_eq!(out.extension().unwrap(), "mp4");
        let info = plastic_media::probe::probe(&out)?;
        let video = info.video.unwrap();
        assert_eq!(video.codec, "h264");
        assert_eq!((video.width, video.height), (320, 180));
        let audio = info.audio.unwrap();
        assert_eq!(audio.codec, "aac");
        assert_eq!(audio.sample_rate, 48000);
        let idx = plastic_media::probe::pts_index(&out)?;
        assert_eq!(idx.len(), 12);
        for i in 0..idx.len() {
            assert!((idx.time(i).secs() - i as f64 / 12.0).abs() < 0.000_001);
        }
        let files = std::fs::read_dir(root.0.join("media"))?.collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(files.len(), 1, "ingest left a staging entry");
        Ok(())
    }

    #[test]
    fn unregistered_converted_media_is_not_deleted_on_result_drop() -> Result<()> {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("plastic-ingest-result-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let _scratch = Scratch(root.clone());
        let input = root.join("pixel.ppm");
        std::fs::write(&input, b"P6\n1 1\n255\n\xff\x00\x00")?;
        let (send, receive) = channel();
        drop(receive);
        Conversion::Image.publish(&root, &input, &Cancel::new(), send);
        let outputs = std::fs::read_dir(root.join("media"))?.collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(outputs.len(), 1);
        assert!(std::fs::read(outputs[0].path())?.starts_with(b"\x89PNG\r\n\x1a\n"));
        Ok(())
    }
}
