use plastic_core::{bundle::import_bundle, model::Content, motion::text_fx, time::Time};
use serde_json::json;
use std::path::PathBuf;

#[test]
fn imports_title_animation_with_unset_optional_timing() {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { std::fs::remove_dir_all(&self.0).unwrap(); }
    }
    let path = std::env::temp_dir().join(format!("plastic-title-import-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let dir = Scratch(path);
    let input = json!({
        "format": plastic_core::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
        "project": {"id": "p", "name": "P", "aspectRatio": "16:9", "media": [],
            "tracks": [{"id": "t", "name": "Titles", "type": "video", "order": 0}],
            "timelineItems": [{"id": "i", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2,
                "textContent": "Title",
                "textAnimation": {"preset": "fade", "time": null, "delay": null, "duration": 1, "easing": "linear"}}]}
    });
    std::fs::write(dir.0.join("project.json"), input.to_string()).unwrap();
    let project = import_bundle(&dir.0).unwrap().project;
    let Content::Text { style, .. } = &project.tracks[0].items[0].content else {
        panic!("expected the imported title")
    };
    let animation = style.animation.as_ref().expect("unset timing must not drop the entrance");
    assert_eq!((animation.time, animation.delay, animation.duration), (0.0, 0.0, Some(1.0)));
    assert_eq!(animation.extras["easing"], "linear");
    assert_eq!(text_fx(animation, Time::from_millis(500)).opacity, 0.5);
}
