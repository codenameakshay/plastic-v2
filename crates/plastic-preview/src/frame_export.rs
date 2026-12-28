use super::*;
use image::ImageEncoder as _;
use std::path::Path;

gpui::actions!(file, [ExportFrame]);

struct FileMenuAction(Box<dyn gpui::Action>);
impl gpui::Global for FileMenuAction {}

struct DeferredMenus(Vec<gpui::Menu>);
impl gpui::Global for DeferredMenus {}

pub fn install(cx: &mut App, install_menu: bool) {
    cx.bind_keys([gpui::KeyBinding::new("cmd-shift-e", ExportFrame, None)]);
    let menus = crate::native_menus::install(cx);
    if app::proof_build()
        && let Some(action) = menus.iter().find(|menu| menu.name == "File")
            .and_then(|menu| menu.items.iter().find_map(|item| match item {
                gpui::MenuItem::Action { name, action, .. } if name == "Export Frame…" => Some(action.boxed_clone()),
                _ => None,
            }))
    {
        cx.set_global(FileMenuAction(action));
    }
    if install_menu {
        install_native(cx, menus);
    } else if !app::proof_build() {
        cx.set_global(DeferredMenus(menus));
    }
}

fn install_native(cx: &App, menus: Vec<gpui::Menu>) {
    cx.set_menus(menus);
    #[cfg(target_os = "macos")]
    crate::native_menus::mac::finish_install();
}

pub(crate) fn install_after_activation(cx: &mut App) -> bool {
    if cx.try_global::<DeferredMenus>().is_none() {
        return false;
    }
    let menus = cx.remove_global::<DeferredMenus>().0;
    install_native(cx, menus);
    true
}

pub(crate) fn registered_menu_action(cx: &App) -> Result<Box<dyn gpui::Action>> {
    cx.try_global::<FileMenuAction>().map(|menu| menu.0.boxed_clone())
        .context("File menu has no Export Frame action")
}

impl Preview {
    pub fn ask_frame_path(&mut self) {
        if self.prompt.is_some() || self.close_prompt.visible() {
            return;
        }
        if self.shown != self.target || self.shown_missing_graphics || self.error.is_some() {
            self.note = Some("Wait for the frame to finish rendering".into());
            return;
        }
        let Some(frame) = self.image.clone() else {
            return;
        };
        self.pause();
        let base = self.dir.parent().unwrap_or(&self.dir);
        let suggested = base.join(format!("frame-{}.png", self.shown));
        self.ask(
            "Export frame path",
            &suggested.to_string_lossy(),
            String::new(),
            move |path| DialogEdit::ExportFrame(path, frame.clone()),
        );
    }

    pub fn export_displayed_frame(&mut self, path: &str, frame: &RenderImage) {
        let result = (|| {
            anyhow::ensure!(!path.trim().is_empty(), "Enter a frame output path");
            let path = self
                .dir
                .parent()
                .unwrap_or(&self.dir)
                .join(path.trim())
                .with_extension("png");
            plastic_render::export::ensure_output_does_not_replace_project_input(&self.project, &self.dir, &path)?;
            let (bgra, (width, height)) = frame_pixels(frame)?;
            write_frame_png(&path, bgra, width, height)?;
            Ok::<_, anyhow::Error>(path)
        })();
        self.note = Some(result.map_or_else(
            |error| format!("Frame export failed: {error:#}"),
            |path| format!("Exported frame to {}", path.display()),
        ));
    }
}

pub(crate) fn frame_pixels(frame: &RenderImage) -> Result<(&[u8], (u32, u32))> {
    let bgra = frame.as_bytes(0).context("Preview frame unavailable")?;
    let size = frame.size(0);
    Ok((bgra, (size.width.into(), size.height.into())))
}

pub(crate) fn write_frame_png(path: &Path, pixels: &[u8], width: u32, height: u32) -> Result<()> {
    let encode = |file| -> Result<()> {
        image::codecs::png::PngEncoder::new(file).write_image(
            &to_bgra(pixels),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )?;
        Ok(())
    };
    #[cfg(target_os = "macos")]
    return nofollow::publish(path, encode);
    #[cfg(not(target_os = "macos"))]
    {
        let cancel = plastic_media::cancel::Cancel::new();
        export_progress::run(path, false, &cancel, |staged| encode(std::fs::File::create_new(staged)?))
    }
}

#[cfg(target_os = "macos")]
mod nofollow {
    use super::*;
    use std::ffi::{CString, c_char, c_int, c_uint};
    use std::fs::{File, OpenOptions};
    use std::io::Error;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    // Darwin's sys/fcntl.h and sys/stdio.h.
    const O_WRONLY: c_int = 0x1;
    const O_CREAT: c_int = 0x200;
    const O_EXCL: c_int = 0x800;
    const O_DIRECTORY: c_int = 0x100000;
    const O_CLOEXEC: c_int = 0x1000000;
    const O_NOFOLLOW_ANY: c_int = 0x20000000;
    const RENAME_EXCL: c_uint = 0x4;
    const RENAME_NOFOLLOW_ANY: c_uint = 0x10;

    unsafe extern "C" {
        fn openat(dir: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
        fn renameatx_np(dir: c_int, from: *const c_char, to_dir: c_int, to: *const c_char, flags: c_uint) -> c_int;
        fn unlinkat(dir: c_int, path: *const c_char, flags: c_int) -> c_int;
    }

    struct Stage<'a> {
        dir: &'a File,
        name: CString,
        published: bool,
    }

    impl Drop for Stage<'_> {
        fn drop(&mut self) {
            if !self.published {
                // SAFETY: The borrowed directory and NUL-terminated basename are live.
                unsafe { unlinkat(self.dir.as_raw_fd(), self.name.as_ptr(), 0) };
            }
        }
    }

    pub(super) fn publish(path: &Path, encode: impl FnOnce(File) -> Result<()>) -> Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dest = CString::new(path.file_name().context("frame path has no filename")?.as_encoded_bytes())?;
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // Open the actual directory once. All later operations stay in that directory,
        // even if a path component is renamed or replaced during encoding.
        let dir = OpenOptions::new().read(true).custom_flags(O_DIRECTORY | O_NOFOLLOW_ANY)
            .open(parent).with_context(|| format!("open frame directory {}", parent.display()))?;
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let temporary = CString::new(format!(".plastic-frame-{}-{serial}", std::process::id()))?;
        let flags = O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW_ANY;
        // SAFETY: The directory descriptor and C string are live; O_CREAT takes a promoted mode.
        let fd = unsafe { openat(dir.as_raw_fd(), temporary.as_ptr(), flags, 0o600 as c_int) };
        if fd < 0 {
            return Err(Error::last_os_error()).context("create frame staging file");
        }
        let mut stage = Stage { dir: &dir, name: temporary, published: false };
        // SAFETY: openat returned a new owned descriptor.
        encode(unsafe { File::from_raw_fd(fd) })?;
        // SAFETY: Both basenames are NUL-terminated and relative to this live directory.
        let renamed = unsafe { renameatx_np(dir.as_raw_fd(), stage.name.as_ptr(), dir.as_raw_fd(),
            dest.as_ptr(), RENAME_EXCL | RENAME_NOFOLLOW_ANY) };
        if renamed != 0 {
            return Err(Error::last_os_error()).with_context(|| format!("publish frame to {}", path.display()));
        }
        // The rename consumed the staging name. Do not unlink a later file with the same name.
        stage.published = true;
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn u6d_frame_export_uses_the_displayed_portrait_raster() {
        let scratch = panels::u1_inspector_color::Scratch::new();
        let png = scratch.path().canonicalize().unwrap().join("portrait.png");
        let frame = RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::from_pixel(
            3, 5, image::Rgba([17, 93, 212, 255]),
        ))]);
        let (bgra, (width, height)) = frame_pixels(&frame).unwrap();
        write_frame_png(&png, bgra, width, height).unwrap();
        let image = image::open(png).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (3, 5));
        assert_eq!(image.get_pixel(2, 4).0, [212, 93, 17, 255]);
    }

    #[test]
    fn frame_export_preserves_an_existing_file_and_symlink() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-frame-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let fixture = Fixture(dir.canonicalize().unwrap());
        let png = fixture.0.join("out.png");
        let pixel = [17, 93, 212, 255];
        write_frame_png(&png, &pixel, 1, 1).unwrap();
        assert_eq!(image::open(&png).unwrap().into_rgba8().get_pixel(0, 0).0, [212, 93, 17, 255]);

        let original = std::fs::read(&png).unwrap();
        let link = fixture.0.join("link.png");
        std::os::unix::fs::symlink(&png, &link).unwrap();
        for path in [&png, &link] {
            assert!(write_frame_png(path, &[0, 0, 0, 255], 1, 1).is_err());
            assert_eq!(std::fs::read(&png).unwrap(), original);
        }
        assert_eq!(std::fs::read_link(&link).unwrap(), png);
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 2);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn frame_export_rejects_symlinked_parent_and_dangling_destination() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let dir = scratch.path.canonicalize()?;
        let outside = dir.join("original");
        std::fs::create_dir(&outside)?;
        let alias = dir.join("alias");
        std::os::unix::fs::symlink(&outside, &alias)?;
        let missing = outside.join("new.png");
        let dangling = dir.join("dangling.png");
        std::os::unix::fs::symlink(&missing, &dangling)?;
        let pixel = [17, 93, 212, 255];
        for path in [alias.join("new.png"), dangling.clone()] {
            assert!(write_frame_png(&path, &pixel, 1, 1).is_err(), "{path:?}");
            assert_eq!(std::fs::read_dir(&outside)?.count(), 0);
        }
        assert_eq!(std::fs::read_link(dangling)?, missing);
        write_frame_png(&missing, &pixel, 1, 1)?;
        assert_eq!(image::open(missing)?.into_rgba8().get_pixel(0, 0).0, [212, 93, 17, 255]);
        Ok(())
    }
}
