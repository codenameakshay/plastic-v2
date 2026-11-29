#[path = "../../plastic-preview/src/d1b_caption_source.rs"]
mod editor;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Project, TrackKind};
use plastic_core::time::Time;
use std::fs;
use support::{Fixture, passed, run};

#[test]
fn d1b_editor_reuses_source_words_after_unsaved_trim() {
    let f = Fixture::new();
    f.transcript();
    let before = Project::load(&f.project).unwrap();
    let mut live = before.clone();
    let clip = &mut live.tracks[1].items[0];
    clip.start = Time::from_millis(3000);
    clip.end = Time::from_millis(4500);
    let Content::Video { src_in, .. } = &mut clip.content else { panic!("expected a clip") };
    *src_in = Time::from_millis(750);
    let transcript = f.project.join("transcript.json");
    let words = fs::read(&transcript).unwrap();
    let home = f.path("home");
    assert!(!home.join("Library/Application Support/plastic/models").exists());
    // An empty PATH rejects even the FFmpeg mix that would precede recognition.
    let staged = f.path("editor.plastic");
    let args = editor::stage(&live, &f.project, &staged).unwrap();
    passed(run(f.command().args(args).env("PATH", f.path("missing-tools")), None));
    let generated = Project::load(&staged).unwrap();
    let captions = generated.tracks.iter().find(|track| track.kind == TrackKind::Caption).unwrap();
    assert_eq!(captions.items.len(), 2);
    for (item, (text, start, end)) in captions.items.iter().zip([
        ("proof", 3000, 3250),
        ("works", 4250, 4500),
    ]) {
        assert!(matches!(&item.content, Content::Caption { text: got, .. } if got == text));
        assert_eq!(item.start, Time::from_millis(start));
        assert_eq!(item.end, Time::from_millis(end));
    }
    assert_eq!(Project::load(&f.project).unwrap(), before);
    assert_eq!(fs::read(&transcript).unwrap(), words);

    live.media.get_mut("source").unwrap().path = f.path("replacement.mp4");
    let replaced = f.path("replacement.plastic");
    let args = editor::stage(&live, &f.project, &replaced).unwrap();
    let result = run(f.command().args(args).env("PATH", f.path("missing-tools")), None);
    assert!(!result.status.success(), "must not caption a replacement using the old source's words");
    assert!(!replaced.join("transcript.json").exists());
}
