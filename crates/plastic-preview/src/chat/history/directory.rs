use anyhow::{Result, ensure};
use std::ffi::{CStr, c_char, c_int};
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

// Darwin and Linux sys/fcntl.h.
#[cfg(target_os = "macos")]
const FLAGS: [c_int; 6] = [0x100000, 0x100, 0x1000000, 0x4, 0x200, 0x800];
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const FLAGS: [c_int; 6] = [0o40000, 0o100000, 0o2000000, 0o4000, 0o100, 0o200];
#[cfg(all(target_os = "linux", not(any(target_arch = "aarch64", target_arch = "arm"))))]
const FLAGS: [c_int; 6] = [0o200000, 0o400000, 0o2000000, 0o4000, 0o100, 0o200];
const O_DIRECTORY: c_int = FLAGS[0];
const O_NOFOLLOW: c_int = FLAGS[1];
const O_CLOEXEC: c_int = FLAGS[2];
const O_NONBLOCK: c_int = FLAGS[3];
const O_CREAT: c_int = FLAGS[4];
const O_EXCL: c_int = FLAGS[5];
const O_WRONLY: c_int = 1;
#[cfg(target_os = "macos")]
type Mode = u16;
#[cfg(target_os = "linux")]
type Mode = u32;

unsafe extern "C" {
    fn openat(dir: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
    fn mkdirat(dir: c_int, path: *const c_char, mode: Mode) -> c_int;
    fn renameat(from_dir: c_int, from: *const c_char, to_dir: c_int, to: *const c_char) -> c_int;
    fn unlinkat(dir: c_int, path: *const c_char, flags: c_int) -> c_int;
}

pub(super) struct Directory(File);

impl Directory {
    pub(super) fn open(project: &Path, create: bool) -> std::io::Result<Self> {
        let root = Self(OpenOptions::new().read(true).custom_flags(O_DIRECTORY | O_NOFOLLOW).open(project)?);
        root.child(c".plastic", create)?.child(c"chat", create)
    }

    fn child(&self, name: &CStr, create: bool) -> std::io::Result<Self> {
        if create {
            // SAFETY: name is a fixed NUL-terminated component and the directory is live.
            let result = unsafe { mkdirat(self.0.as_raw_fd(), name.as_ptr(), 0o700) };
            if result != 0 {
                let error = Error::last_os_error();
                if error.kind() != ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
        self.open_at(name, O_DIRECTORY).map(Self)
    }

    fn open_at(&self, name: &CStr, flags: c_int) -> std::io::Result<File> {
        // SAFETY: The directory and basename are live. The mode is promoted for openat.
        let fd = unsafe { openat(self.0.as_raw_fd(), name.as_ptr(), flags | O_NOFOLLOW | O_CLOEXEC, 0o600_i32) };
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: openat returned a new owned descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// Waits for another save in this folder. The lock ends with this value. A disk without locks saves without one.
    pub(super) fn lock(&self) {
        let _ = self.0.lock();
    }

    pub(super) fn turn_lock(&self, create: bool) -> std::io::Result<File> {
        self.open_at(c"turn.lock", O_WRONLY | O_NONBLOCK | if create { O_CREAT } else { 0 })
    }

    pub(super) fn read(&self, name: &CStr) -> Result<File> {
        let file = self.open_at(name, O_NONBLOCK)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file() && meta.nlink() == 1, "Expected a regular conversation file with one link");
        Ok(file)
    }

    pub(super) fn stage(&self, name: &CStr) -> Result<File> {
        Ok(self.open_at(name, O_WRONLY | O_CREAT | O_EXCL)?)
    }

    pub(super) fn publish(&self, from: &CStr, to: &CStr) -> Result<()> {
        let dir = self.0.as_raw_fd();
        // SAFETY: These are basenames within the same live directory. renameat doesn't follow either leaf.
        if unsafe { renameat(dir, from.as_ptr(), dir, to.as_ptr()) } != 0 {
            return Err(Error::last_os_error().into());
        }
        Ok(())
    }

    pub(super) fn remove(&self, name: &CStr) -> Result<()> {
        // SAFETY: The basename and its directory are live. unlinkat does not follow the leaf.
        if unsafe { unlinkat(self.0.as_raw_fd(), name.as_ptr(), 0) } != 0 {
            return Err(Error::last_os_error().into());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) fn names(&self) -> Result<Vec<String>> {
        let entries = std::fs::read_dir(format!("/proc/self/fd/{}", self.0.as_raw_fd()))?;
        let mut names = Vec::new();
        for entry in entries {
            if let Ok(name) = entry?.file_name().into_string() {
                names.push(name);
            }
        }
        Ok(names)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn names(&self) -> Result<Vec<String>> {
        use std::ffi::c_void;
        use std::os::fd::IntoRawFd;

        // Darwin's 64-bit dirent ABI (sys/dirent.h).
        #[repr(C)]
        struct Entry {
            inode: u64,
            seek_offset: u64,
            record_length: u16,
            name_length: u16,
            kind: u8,
            name: [u8; 1024],
        }
        unsafe extern "C" {
            fn fdopendir(fd: c_int) -> *mut c_void;
            #[cfg_attr(target_arch = "x86_64", link_name = "readdir$INODE64")]
            fn readdir(dir: *mut c_void) -> *const Entry;
            fn closedir(dir: *mut c_void) -> c_int;
            fn __error() -> *mut c_int;
        }
        struct Entries(*mut c_void);
        impl Drop for Entries {
            fn drop(&mut self) {
                // SAFETY: fdopendir returned this stream and no other code closes it.
                unsafe { closedir(self.0) };
            }
        }
        let clone = self.0.try_clone()?;
        // SAFETY: clone is a live directory descriptor transferred only on success.
        let stream = unsafe { fdopendir(clone.as_raw_fd()) };
        if stream.is_null() {
            return Err(Error::last_os_error().into());
        }
        let _ = clone.into_raw_fd();
        let entries = Entries(stream);
        let mut names = Vec::new();
        loop {
            // SAFETY: errno is thread-local and the stream remains live until Entries drops.
            let entry = unsafe {
                *__error() = 0;
                readdir(entries.0)
            };
            if entry.is_null() {
                let error = Error::last_os_error();
                return if error.raw_os_error() == Some(0) { Ok(names) } else { Err(error.into()) };
            }
            // SAFETY: readdir's record lives until the next call. Read only the
            // reported name bytes, not the full fixed-size C struct.
            let name = unsafe {
                std::slice::from_raw_parts(std::ptr::addr_of!((*entry).name).cast::<u8>(),
                    usize::from((*entry).name_length))
            };
            if let Ok(name) = std::str::from_utf8(name) {
                names.push(name.to_owned());
            }
        }
    }
}
