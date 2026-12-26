use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use gpui::AnyElement;
use plastic_core::model::{Content, Item};
use plastic_core::time::Time;
use std::path::Path;

#[derive(Clone)]
pub(crate) struct MediaSave {
    input: PathBuf,
    range: Option<(Time, Time, bool)>,
    proof_source: Option<Arc<std::fs::File>>,
}

impl MediaSave {
    pub(crate) fn asset(project: &Project, dir: &Path, media: &str) -> Option<Self> {
        let input = project.media_path(dir, media)?;
        input.is_file().then_some(Self { input, range: None, proof_source: None })
    }

    pub(crate) fn clip(project: &Project, dir: &Path, item: &Item) -> Option<Self> {
        let (media, src_in, speed, audio_only) = match &item.content {
            Content::Video { media, src_in, speed, .. } => (media, *src_in, *speed, false),
            Content::Audio { media, src_in, speed, .. } => (media, *src_in, *speed, true),
            Content::Image { media, .. } => return Self::asset(project, dir, media),
            _ => return None,
        };
        let mut save = Self::asset(project, dir, media)?;
        let (start, end) = plastic_core::motion::source_span(speed, src_in, item.start, item.end, (item.start, item.end));
        (start >= Time::ZERO && end > start).then(|| {
            save.range = Some((start, end, audio_only));
            save
        })
    }

    fn pin_project_source(&mut self, dir: &Path) -> Result<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let root = dir.canonicalize()?;
        let source = self.input.canonicalize()?;
        anyhow::ensure!(source.starts_with(&root), "Choose a file in this project");
        let handle = std::fs::File::open(&source)?;
        let opened = handle.metadata()?;
        let current = self.input.canonicalize()?;
        let resolved = current.metadata()?;
        anyhow::ensure!(current.starts_with(&root) && opened.is_file()
            && (opened.dev(), opened.ino()) == (resolved.dev(), resolved.ino()), "Source changed");
        self.input = source;
        self.proof_source = Some(Arc::new(handle));
        Ok(root)
    }

    pub(crate) fn filename(&self) -> String {
        if let Some((_, _, audio)) = self.range {
            let stem = self.input.file_stem().and_then(|part| part.to_str()).unwrap_or("media");
            format!("{stem}-clip.{}", if audio { "wav" } else { "mp4" })
        } else {
            self.input.file_name().and_then(|part| part.to_str()).unwrap_or("media").into()
        }
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        export_progress::run(path, false, &Default::default(), |staged| {
            let Some((start, end, audio_only)) = self.range else {
                if let Some(source) = &self.proof_source {
                    std::io::copy(&mut source.as_ref(), &mut std::fs::File::create_new(staged)?)?;
                } else {
                    std::fs::copy(&self.input, staged).context("copy source asset")?;
                }
                return Ok(());
            };
            let command = || -> Result<_> {
                let mut cmd = std::process::Command::new("ffmpeg");
                cmd.args(["-nostdin", "-hide_banner", "-v", "error", "-ss", &start.secs().to_string()]);
                if let Some(source) = &self.proof_source {
                    std::io::Seek::rewind(&mut source.as_ref())?;
                    cmd.stdin(source.try_clone()?).args(["-protocol_whitelist", "fd", "-i", "fd:"]);
                } else {
                    cmd.arg("-i").arg(&self.input);
                }
                cmd.args(["-t", &(end - start).secs().to_string()]);
                Ok(cmd)
            };
            if !audio_only {
                return plastic_media::encode::h264_file(staged, || {
                    let mut cmd = command()?;
                    cmd.args(["-map", "0:v:0", "-map", "0:a:0?",
                    "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-f", "mp4"]);
                    Ok(cmd)
                }).context("encode source range");
            }
            let out = command()?.args(["-map", "0:a:0", "-c:a", "pcm_s16le", "-f", "wav"])
                .arg(staged).output().context("start clip encoder")?;
            anyhow::ensure!(out.status.success(), "encode source range: {}", String::from_utf8_lossy(&out.stderr).trim());
            Ok(())
        })
    }

    pub(crate) fn prompt(mut self, editor: &mut Preview, window: &Window, cx: &mut Context<Preview>) {
        if editor.no_activate {
            if !app::proof_build() { return; }
            let Ok(root) = self.pin_project_source(&editor.dir) else {
                editor.note = Some("Background proofs can save only sources owned by this project.".into());
                return;
            };
            let filename = format!("proof-{}", self.filename());
            editor.chrome.media_save = Some((self, root.join(filename)));
            return;
        }
        let name = self.filename();
        let destination = cx.prompt_for_new_path(editor.dir.parent().unwrap_or(&editor.dir), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = destination.await else { return };
            let _ = this.update_in(cx, |_, window, cx| self.publish(path, window, cx));
        }).detach();
    }

    fn publish(self, path: PathBuf, window: &Window, cx: &mut Context<Preview>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { self.write(&path).map(|()| path) }).await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.note = Some(match result {
                    Ok(path) => format!("Saved {}", path.display()),
                    Err(error) => format!("Could not save media: {error:#}"),
                });
                cx.notify();
            });
        }).detach();
    }
}

impl Preview {
    pub(crate) fn media_save_confirmation(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, path) = self.chrome.media_save.as_ref()?;
        self.chrome.measured.clear_actions();
        let cancel = self.chrome.measured.editor_action(
            t::keyboard_button(text_button("media-save-cancel", "Cancel")), "media_save_cancel", cx,
            |this, _, cx| {
                this.chrome.media_save = None;
                cx.notify();
            });
        let confirm = self.chrome.measured.editor_action(
            t::keyboard_button(text_button("media-save-confirm", "Save")), "media_save_confirm", cx,
            |this, window, cx| {
                if let Some((save, out)) = this.chrome.media_save.take() {
                    save.publish(out, window, cx);
                }
                cx.notify();
            });
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex()
            .items_center().justify_center()
            .child(div().w(px(388.)).p(px(20.)).bg(rgb(t::DIALOG)).rounded(px(t::LG))
                .child(heading("Save media"))
                .child(path.file_name()?.to_string_lossy().into_owned())
                .child(flex_row().justify_end().gap(px(t::SM)).child(cancel).child(confirm)))
            .into_any_element())
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_media_save.rs"]
mod tests;

#[cfg(test)]
#[path = "v1_videotoolbox_save.rs"]
mod v1_videotoolbox_save;
