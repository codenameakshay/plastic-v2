use super::*;
use crate::chrome::{flex_row, heading, short_time, text_button};
use crate::theme as t;
use gpui::AnyElement;
use plastic_core::model::{Content, Item, MediaKind};
use plastic_core::time::Time;
use std::path::Path;

pub(crate) struct Replacement {
    original: Item,
    media: Option<String>,
    source_start: Time,
    error: Option<String>,
}

pub(crate) fn range_for(item: &Item, kind: &MediaKind, start: Time) -> Option<(Time, Time)> {
    let (rate, duration) = match (&item.content, kind) {
        (Content::Video { speed, .. }, MediaKind::Video { duration, .. })
        | (Content::Audio { speed, .. }, MediaKind::Audio { duration })
        | (Content::Audio { speed, .. }, MediaKind::Video { duration, has_audio: true, .. }) => (speed.constant(&item.id).ok()?, *duration),
        _ => return None,
    };
    let length = Time::try_from_secs((item.end - item.start).secs() * f64::from(rate))?;
    let end = Time(start.0.checked_add(length.0)?);
    (length > Time::ZERO && start >= Time::ZERO && end <= duration).then_some((start, end))
}

pub(crate) fn replacement_content(content: &mut Content, id: String, start: Time, end: Time, kind: &MediaKind) -> bool {
    match content {
        Content::Video { media, src_in, speed, audio, audio_source, .. } if audio_source.is_none() => {
            *media = id;
            *src_in = start;
            speed.source_end = Some(end);
            if !matches!(kind, MediaKind::Video { has_audio: true, .. }) { *audio = None; }
            true
        }
        Content::Video { .. } => false,
        Content::Audio { media, src_in, speed, .. } => {
            *media = id;
            *src_in = start;
            speed.source_end = Some(end);
            true
        }
        _ => false,
    }
}

fn preview_matches(id: &str, preview_id: Option<&str>, candidate_path: Option<&Path>, preview_path: Option<&Path>) -> bool {
    preview_id == Some(id) && candidate_path.is_some() && candidate_path == preview_path
}

/// Why this clip keeps its file, whatever the replacement is.
pub(crate) fn refusal(project: &Project, item: &Item) -> Option<&'static str> {
    if editing::track_locked(project, &item.id) {
        Some("Unlock the track before replacing this clip.")
    } else if item.bound_matte().is_some() {
        Some("This clip is a cutout of another clip. Replace that clip instead.")
    } else if matches!(&item.content, Content::Video { audio_source: Some(_), .. }) {
        Some("This clip has detached or processed audio; replace it after relinking the source audio.")
    } else {
        None
    }
}

impl Preview {
    pub(crate) fn can_replace_clip(&self, item: &Item) -> bool {
        refusal(&self.project, item).is_none()
            && self.project.media.values().any(|media| range_for(item, &media.kind, Time::ZERO).is_some())
    }

    pub(crate) fn begin_clip_replacement(&mut self, id: &str, window: &mut Window) {
        let Some((row, index)) = ops::find(&self.project, id) else { return };
        let original = &self.project.tracks[row].items[index];
        if !self.can_replace_clip(original) { return; }
        self.chrome.clip_menu = None;
        self.chrome.replacement = Some(Replacement {
            original: original.clone(), media: None, source_start: Time::ZERO, error: None,
        });
        self.pause();
        self.close_source_preview(window);
        window.focus(&self.focus);
    }

    fn choose_replacement(&mut self, id: &str, window: &mut Window) {
        self.close_source_preview(window);
        self.show_source_preview(id);
        if self.source_preview.is_some() && let Some(draft) = &mut self.chrome.replacement {
            draft.media = Some(id.into());
            draft.source_start = Time::ZERO;
            draft.error = None;
        }
    }

    pub(crate) fn finish_clip_replacement(&mut self, confirm: bool, window: &mut Window) {
        let Some(draft) = self.chrome.replacement.take() else { return };
        let preview_identity = self.source_preview.as_ref().map(|preview| {
            let (id, path) = preview.replacement_identity();
            (id.to_owned(), path.to_owned())
        });
        self.close_source_preview(window);
        if !confirm { return; }
        let Some(id) = draft.media else { return };
        let candidate_path = self.project.media_path(&self.dir, &id).and_then(|path| path.canonicalize().ok());
        let preview_path = preview_identity.as_ref().and_then(|(_, path)| {
            if self.no_activate { Some(path.clone()) } else { path.canonicalize().ok() }
        });
        if !preview_matches(&id, preview_identity.as_ref().map(|(preview_id, _)| preview_id.as_str()),
            candidate_path.as_deref(), preview_path.as_deref())
        {
            self.note = Some("The preview changed. Select and preview the replacement again.".into());
            return;
        }
        let original = draft.original;
        let Some((row, index)) = ops::find(&self.project, &original.id) else { return };
        let track = &self.project.tracks[row];
        if track.locked || track.items[index] != original {
            self.note = Some("The clip changed. Start the replacement again.".into());
            return;
        }
        let Some(kind) = self.project.media.get(&id).map(|media| &media.kind) else { return };
        let Some((start, end)) = range_for(&original, kind, draft.source_start) else { return };
        if !self.project.media_path(&self.dir, &id).is_some_and(|path| path.is_file()) {
            self.note = Some("Replacement media is missing.".into());
            return;
        }
        let mut next = self.project.clone();
        if !replacement_content(&mut next.tracks[row].items[index].content, id, start, end, kind) {
            self.note = Some("This clip has detached or processed audio; replace it after relinking the source audio.".into());
            return;
        }
        let problems = next.problems();
        if !problems.is_empty() {
            self.note = Some(format!("Could not replace clip: {}", problems.join("; ")));
            return;
        }
        self.commit_snapshot(next);
    }

    pub(crate) fn clip_replacement_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let draft = self.chrome.replacement.as_ref()?;
        self.chrome.measured.clear_actions();
        let mut assets: Vec<_> = self.project.media.iter().filter(|(id, asset)|
            range_for(&draft.original, &asset.kind, Time::ZERO).is_some()
                && self.project.media_path(&self.dir, id).is_some_and(|path| path.is_file())).collect();
        assets.sort_by(|(a, left), (b, right)| (&left.name, a).cmp(&(&right.name, b)));
        let candidates = assets.into_iter().enumerate().map(|(index, (id, asset))| {
            let id = id.clone();
            let button = t::keyboard_button(text_button(("replace-asset", index), asset.name.clone())).w_full();
            self.chrome.measured.editor_action(button, format!("replace_asset_{index}"), cx, move |this, window, cx| {
                this.choose_replacement(&id, window);
                cx.notify();
            })
        });
        let cancel = self.chrome.measured.editor_action(t::keyboard_button(text_button("replace-cancel", "Cancel")),
            "replace_cancel", cx, |this, window, cx| {
                this.finish_clip_replacement(false, window);
                cx.notify();
            });
        let range = draft.media.as_ref().and_then(|id| range_for(&draft.original, &self.project.media.get(id)?.kind, draft.source_start));
        let actions = range.map(|(start, end)| {
            let confirm = self.chrome.measured.editor_action(t::keyboard_button(text_button("replace-confirm", "Replace")),
                "replace_confirm", cx, |this, window, cx| {
                    this.finish_clip_replacement(true, window);
                    cx.notify();
                });
            let use_position = self.chrome.measured.editor_action(t::keyboard_button(text_button("replace-use", "Set in point here")),
                "replace_use_position", cx, |this, _, cx| {
                    if let Some(cursor) = this.replacement_source_cursor()
                        && let Some(draft) = &mut this.chrome.replacement
                        && let Some(kind) = draft.media.as_ref().and_then(|id| this.project.media.get(id)).map(|asset| &asset.kind)
                    {
                        if range_for(&draft.original, kind, cursor).is_some() {
                            draft.source_start = cursor;
                            draft.error = None;
                        } else {
                            draft.error = Some("Not enough source remains after this point.".into());
                        }
                    }
                    cx.notify();
                });
            let preview = self.chrome.measured.editor_action(t::keyboard_button(text_button("replace-preview", "Play range")),
                "replace_preview_range", cx, move |this, _, cx| {
                    this.play_replacement_range(start, end);
                    cx.notify();
                });
            (format!("Part of the source to use: {} – {}", short_time(start.secs()), short_time(end.secs())),
                use_position, preview, confirm)
        });
        let (source_range, controls, confirm) = if let Some((range, point, preview, confirm)) = actions {
            (range, Some(flex_row().gap(px(t::SM)).child(point).child(preview)), Some(confirm))
        } else { ("Choose compatible media".into(), None, None) };
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099))
            .flex().items_center().justify_center()
            .child(div().w(px(490.)).max_w_full().max_h_full().p(px(18.)).rounded(px(t::LG))
                .bg(rgb(t::DIALOG)).child(heading("Replace clip"))
                .child(div().id("replacement-assets").max_h(px(100.)).overflow_y_scroll().children(candidates))
                .child(self.source_transport(false, cx))
                .child(div().text_color(rgb(t::SECONDARY)).child(source_range))
                .children(draft.error.iter().map(|error| div().text_color(rgb(t::WARNING)).child(error.clone())))
                .children(controls)
                .child(flex_row().justify_end().pt(px(t::SM)).gap(px(t::SM)).child(cancel).children(confirm)))
            .into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Gain, MatteRef};

    #[test]
    fn replacement_preserves_muted_audio_and_matte_state() {
        let mut content = crate::tests::project().tracks[0].items[0].content.clone();
        let matte = MatteRef { media: "mask".into(), first: Time::from_millis(250), invert: true };
        let Content::Video { media, audio, look, .. } = &mut content else { unreachable!() };
        *media = "old".into();
        *audio = None;
        look.matte = Some(matte.clone());

        assert!(replacement_content(&mut content, "new".into(), Time::from_millis(100), Time::from_millis(2100),
            &MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(3000), has_audio: true }));
        let Content::Video { media, src_in, speed, audio, look, .. } = content else { unreachable!() };
        assert_eq!(media, "new");
        assert_eq!(src_in, Time::from_millis(100));
        assert_eq!(speed.source_end, Some(Time::from_millis(2100)));
        assert_eq!(audio, None, "replacement must not resurrect muted or detached audio");
        assert_eq!(look.matte, Some(matte), "replacement must retain unrelated matte edits");
    }

    #[test]
    fn replacement_preserves_enabled_audio_gain_and_refuses_source_overrides() {
        let mut content = crate::tests::project().tracks[0].items[0].content.clone();
        let Content::Video { audio, .. } = &mut content else { unreachable!() };
        let gain = Gain { volume: 65, muted: Some(false), ..Gain::UNITY };
        *audio = Some(gain);
        assert!(replacement_content(&mut content, "new".into(), Time::ZERO, Time::from_millis(2000),
            &MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(3000), has_audio: true }));
        let Content::Video { audio, .. } = &content else { unreachable!() };
        assert_eq!(*audio, Some(gain));

        let Content::Video { media, audio_source, .. } = &mut content else { unreachable!() };
        *media = "current-video".into();
        *audio_source = Some("processed-audio".into());
        assert!(!replacement_content(&mut content, "other-video".into(), Time::ZERO, Time::from_millis(2000),
            &MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(3000), has_audio: true }));
        let Content::Video { media, audio_source, .. } = content else { unreachable!() };
        assert_eq!(media, "current-video");
        assert_eq!(audio_source.as_deref(), Some("processed-audio"));
    }

    #[test]
    fn replacement_commit_requires_the_same_previewed_asset() {
        let path = Path::new("/media/a.mp4");
        assert!(preview_matches("asset-a", Some("asset-a"), Some(path), Some(path)));
        assert!(!preview_matches("asset-a", Some("asset-b"), Some(path), Some(path)));
        assert!(!preview_matches("asset-a", Some("asset-a"), Some(path), Some(Path::new("/media/relinked.mp4"))));
        assert!(!preview_matches("asset-a", None, Some(path), None));
    }
}
