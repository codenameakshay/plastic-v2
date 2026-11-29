use std::path::{Path, PathBuf};

pub(super) const LIMIT: usize = 8;

pub(super) fn add(files: &mut Vec<PathBuf>, paths: &[PathBuf]) {
    for path in paths {
        if files.len() == LIMIT {
            break;
        }
        if let Ok(path) = path.canonicalize()
            && path.to_str().is_some() && path.is_file() && !files.contains(&path)
        {
            files.push(path);
        }
    }
}

pub(super) fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub(super) fn image(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["png", "jpeg", "jpg", "webp", "gif"].iter().any(|image| ext.eq_ignore_ascii_case(image))
    })
}

fn local_absolute(path: &Path) -> bool {
    path.is_absolute() && path.to_str().is_some_and(|path| {
        !path.starts_with("//") && !path.chars().any(char::is_control)
    })
}

pub(super) fn local_file(path: &Path) -> bool {
    local_absolute(path) && path.is_file()
}

pub(super) fn playable(path: &Path) -> bool {
    local_file(path) && path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["mov", "mp4", "m4v", "mp3", "wav", "m4a", "aif", "aiff", "caf", "aac", "flac"]
            .iter().any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}

#[cfg(target_os = "macos")]
pub(super) fn preview_request(path: &Path, background: bool) -> Option<std::process::Command> {
    if background || !playable(path) {
        return None;
    }
    let mut command = std::process::Command::new("/usr/bin/qlmanage");
    command.arg("-p").arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Some(command)
}

#[cfg(target_os = "macos")]
pub(super) fn preview(path: &Path, background: bool) -> std::io::Result<()> {
    if let Some(mut command) = preview_request(path, background) {
        // Reap Quick Look when its preview closes, without blocking the editor.
        let mut child = command.spawn()?;
        std::thread::spawn(move || { let _ = child.wait(); });
    }
    Ok(())
}

pub(super) fn reveal(path: &Path, select_in_finder: impl FnOnce(&Path)) -> bool {
    if !local_file(path) {
        return false;
    }
    select_in_finder(path);
    true
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn u4_quick_look_previews_unimported_media_only_on_request() {
    let scratch = super::tests::Scratch::new();
    let audio = scratch.0.join("voice take.WAV");
    let video = scratch.0.join("clip.mov");
    let image = scratch.0.join("thumb.png");
    for path in [&audio, &video, &image] { std::fs::write(path, []).unwrap(); }
    for path in [&audio, &video] {
        let request = preview_request(path, false).expect("local audio/video Quick Look request");
        assert_eq!(request.get_program(), "/usr/bin/qlmanage");
        assert_eq!(request.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new("-p"), path.as_os_str()]);
        assert!(preview_request(path, true).is_none(), "background is silent");
    }
    for path in [&image, &scratch.0, &scratch.0.join("missing.mp4"), Path::new("relative.mov")] {
        assert!(preview_request(path, false).is_none());
    }
}

pub(super) fn linked_files(text: &str) -> impl Iterator<Item = (&str, &Path)> {
    let mut segments = text.split("](<").peekable();
    std::iter::from_fn(move || loop {
        let before = segments.next()?;
        let after = *segments.peek()?;
        let Some((_, label)) = before.rsplit_once('[') else { continue };
        let Some((raw, _)) = after.split_once(">)") else { continue };
        let path = Path::new(raw);
        if local_absolute(path) {
            return Some((label, path));
        }
    }).take(LIMIT)
}
