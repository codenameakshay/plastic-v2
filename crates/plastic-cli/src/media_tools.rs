//! `media scenes|grab|filmstrip`: look at a source file without a project.

use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::{MediaKind, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(clap::Args)]
pub(crate) struct AddArgs {
    #[arg(value_parser = crate::library::resolve_project)]
    pub(crate) project: PathBuf,
    pub(crate) file: PathBuf,
    /// Additional local files or URLs.
    pub(crate) files: Vec<PathBuf>,
    #[arg(long)]
    pub(crate) id: Option<String>,
    #[arg(long)]
    pub(crate) track: Option<String>,
    #[arg(long, default_value_t = 0.0)]
    pub(crate) at: f64,
    /// Seconds an image stays on screen.
    #[arg(long, default_value_t = 5.0)]
    pub(crate) still: f64,
    /// Keep local originals in place, except files in temp, Downloads, or the library.
    #[arg(long = "no-copy", conflicts_with = "copy")]
    pub(crate) no_copy: bool,
    /// Copy local files into the project media folder.
    #[arg(long)]
    pub(crate) copy: bool,
    /// Size a playback proxy when needed; keep the original unchanged.
    #[arg(long, value_parser = ["720", "1080", "720p", "1080p"])]
    pub(crate) res: Option<String>,
    /// Print the result after posters exist, then finish derivatives before exiting.
    #[arg(long)]
    pub(crate) no_wait: bool,
    /// Import without automatically creating a playback proxy.
    #[arg(long, conflicts_with = "proxy_later")]
    pub(crate) no_proxy: bool,
    /// Build the playback proxy in a detached job after importing.
    #[arg(long)]
    pub(crate) proxy_later: bool,
    /// Cap the playback proxy at this frame rate.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=240))]
    pub(crate) fps: Option<u32>,
    #[command(flatten)]
    pub(crate) download: crate::agent_cli::DownloadOptions,
}

pub(crate) fn add(options: AddArgs) -> Result<Value> {
    add_with_output(options, |_| Ok(()))
}

pub(crate) fn add_with_output(options: AddArgs, emit: impl FnOnce(&Value) -> Result<()>) -> Result<Value> {
    ensure!(!(options.copy && options.no_copy), "--copy conflicts with --no-copy");
    ensure!(!(options.no_proxy && options.proxy_later), "--no-proxy conflicts with --proxy-later");
    ensure!(options.id.is_none() || options.files.is_empty(), "--id is only available when adding one file");
    let root = options.project.canonicalize()?;
    check_local_history(&root)?;
    Project::load(&root)?;
    let resolution = options.res.as_deref().map(|res| res.trim_end_matches('p').parse::<u32>()).transpose()?;
    let derivatives = |report: &mut Value, posters_only: bool, cache: Option<Result<Option<(ImportCache, fs::File)>>>| {
        let run = || -> Result<()> {
            let id = report["media"].as_str().context("missing added media ID")?;
            let proxy = !options.no_proxy && !posters_only
                && matches!(Project::load(&root)?.media.get(id).map(|m| &m.kind), Some(MediaKind::Video { .. }));
            if proxy {
                drop(cache);
                let update = proxy_import(&root, id, resolution, options.fps, options.proxy_later)?;
                let fields = report.as_object_mut().context("invalid media import report")?;
                fields.extend(update);
            } else {
                let cache = cache.unwrap_or_else(|| ImportCache::lock(&root, true));
                import_derivatives(&root, report, posters_only, None, cache)?;
            }
            Ok(())
        };
        if let Err(error) = run() {
            report["derivative_error"] = json!(format!("{error:#}"));
        }
    };
    let add_one = |input: &Path| -> Result<Value> {
        // Serialize the project revision read and the publication of its cache references.
        // ImportCache::lock first passes shared writer admission, then waits on the cache lock
        // only after releasing the project lock.
        let cache = ImportCache::lock(&root, true);
        let mut report = if input.to_str().is_some_and(|file| {
            file.starts_with("http://") || file.starts_with("https://") || file.starts_with("file:///")
        }) {
            let dir = root.join("media");
            ensure!(
                real_directory(&dir)? || matches!(dir.symlink_metadata(), Err(ref e) if e.kind() == std::io::ErrorKind::NotFound),
                "media directory must not be a symlink"
            );
            crate::agent_cli::add_media(
                &root, vec![input.to_owned()], options.id.clone(), options.track.clone(),
                (options.at, options.still), false, &options.download,
            )?
        } else {
            let source = input.canonicalize().with_context(|| format!("resolve {}", input.display()))?;
            if !source.starts_with(&root) && (options.copy || must_copy(&source)) {
                let (file, pending) = plastic_core::history::with_asset_write(&root, || {
                    copy_into_bundle(&source, &root)
                })?;
                retain_copy_on_commit(&root, &file, pending, crate::add_media_cmd(
                    &root, &file, options.id.clone(), options.track.clone(), options.at, options.still,
                ))?
            } else {
                crate::add_media_cmd(&root, &source, options.id.clone(), options.track.clone(), options.at, options.still)?
            }
        };
        if !options.proxy_later {
            derivatives(&mut report, options.no_wait, Some(cache));
        } else {
            drop(cache);
        }
        Ok(report)
    };
    let finish = |report: &mut Value| {
        derivatives(report, false, None);
        for error in [report["derivative_error"].as_str(), report["proxy_status"]["error"].as_str()].into_iter().flatten() {
            eprintln!("media derivative: {error}");
        }
    };
    if options.files.is_empty() {
        let mut report = add_one(&options.file)?;
        if options.proxy_later {
            finish(&mut report);
        } else if options.no_wait {
            let output = emit(&report);
            finish(&mut report);
            output?;
        }
        return Ok(report);
    }
    let (mut added, mut skipped) = (Vec::new(), Vec::new());
    for input in std::iter::once(&options.file).chain(&options.files) {
        match add_one(input) {
            Ok(row) => added.push(row),
            Err(error) => skipped.push(json!({"input": input, "error": format!("{error:#}")})),
        }
    }
    if options.proxy_later {
        for report in &mut added { finish(report); }
    } else if options.no_wait {
        let output = emit(&json!({"ok":skipped.is_empty(),"added":added,"skipped":skipped}));
        for report in &mut added { finish(report); }
        output?;
    }
    Ok(json!({"ok":skipped.is_empty(),"added":added,"skipped":skipped}))
}

#[derive(Serialize, Deserialize)]
struct ProxyImport {
    project: PathBuf,
    media: String,
    source: PathBuf,
    stamp: FileStamp,
    duration: f64,
    resolution: Option<u32>,
    fps: Option<u32>,
}

const PROGRESS_ENV: &str = "PLASTIC_IMPORT_PROXY_JOB";
const REAL_FFMPEG_ENV: &str = "PLASTIC_IMPORT_REAL_FFMPEG";
const PROXY_REQUEST: &str = "request.json";
const PROXY_RESULT: &str = "result.json";
const PROXY_LOCK: &str = "worker.lock";
const PROXY_PROGRESS: &str = "ffmpeg.progress";

fn proxy_job_root() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    ensure!(home.is_absolute(), "HOME must be an absolute path");
    Ok(home.join("Library/Application Support/plastic/proxy-jobs"))
}

fn proxy_import(
    root: &Path, id: &str, resolution: Option<u32>, fps: Option<u32>, detach: bool,
) -> Result<serde_json::Map<String, Value>> {
    let p = Project::load(root)?;
    let MediaKind::Video { duration, .. } = p.media.get(id).context("added media no longer exists")?.kind
        else { bail!("only video can have a proxy") };
    let source = p.media_path(root, id).context("added media has no source")?.canonicalize()?;
    let stamp = source_stamp(&source).context("missing proxy source")?;
    let request = ProxyImport {
        project: root.to_owned(), media: id.to_owned(), source, stamp,
        duration: duration.secs(), resolution, fps,
    };
    let dir = if detach {
        let jobs = proxy_job_root()?;
        fs::create_dir_all(&jobs)?;
        ensure!(real_directory(&jobs)?, "proxy job directory is not a regular directory");
        crate::TempDir::new_in(&jobs)?
    } else {
        crate::TempDir::new()?
    };
    let path = dir.0.canonicalize()?;
    let ffmpeg = ffmpeg_path()?;
    let executable = crate::executable()?;
    symlink(&executable, path.join("ffmpeg"))?;
    let search = std::env::join_paths(std::iter::once(path.clone())
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())))?;
    fs::write(path.join(PROXY_REQUEST), serde_json::to_vec(&request)?)?;
    let lease = fs::File::create_new(path.join(PROXY_LOCK))?;
    lease.lock()?;
    let mut cmd = if detach && cfg!(target_os = "macos") {
        let mut cmd = Command::new("/usr/sbin/taskpolicy");
        cmd.args(["-b", "/usr/bin/nice", "-n", "10"]).arg(&executable);
        cmd
    } else {
        Command::new(&executable)
    };
    cmd.arg("--media-proxy-worker").arg(&path)
        .env("PATH", search)
        .env(PROGRESS_ENV, &path)
        .env(REAL_FFMPEG_ENV, ffmpeg)
        .stdin(Stdio::from(lease))
        .stdout(Stdio::null());
    if detach {
        crate::mcp_worker::keep_temp_dir(&mut cmd);
        let log = path.join("proxy.log");
        let job = path.file_name().and_then(OsStr::to_str).context("missing job ID")?;
        let mut child = cmd.process_group(0).stderr(Stdio::from(fs::File::create(&log)?))
            .spawn().context("start background proxy worker")?;
        dir.keep();
        std::thread::spawn(move || { let _ = child.wait(); });
        eprintln!("proxy {id}: queued as {job} (0%, ETA unknown)");
        return Ok(serde_json::Map::from_iter([
            ("proxy_status".into(), json!({"state": "queued", "jobId": job, "logPath": log})),
        ]));
    }
    let status = cmd.stderr(Stdio::inherit()).status().context("run proxy worker")?;
    ensure!(status.success(), "proxy worker exited with {status}");
    serde_json::from_reader(fs::File::open(path.join(PROXY_RESULT))?).context("read proxy worker result")
}

fn ffmpeg_path() -> Result<PathBuf> {
    let path = std::env::var_os("PATH").context("PATH is not set")?;
    let cwd = std::env::current_dir()?;
    std::env::split_paths(&path)
        .map(|dir| cwd.join(dir).join("ffmpeg"))
        .find(|path| fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .context("find ffmpeg on PATH")
}

/// Supply FFmpeg's progress channel without changing proxy encoder arguments
/// or changing PATH in the caller or MCP server.
pub(crate) fn proxy_ffmpeg(args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let path = PathBuf::from(std::env::var_os(PROGRESS_ENV).context("missing proxy worker directory")?);
    let ffmpeg = PathBuf::from(std::env::var_os(REAL_FFMPEG_ENV).context("missing original ffmpeg executable")?);
    let args: Vec<_> = args.collect();
    let mut command = Command::new(ffmpeg);
    if args.last().and_then(|arg| Path::new(arg).file_name()).and_then(OsStr::to_str)
        .is_some_and(|name| name.starts_with('.') && name.ends_with(".partial.mov"))
    {
        command.arg("-progress").arg(path.join(PROXY_PROGRESS)).arg("-nostats");
    }
    Err(command.args(args).exec()).context("run ffmpeg for proxy import")
}

fn proxy_progress(dir: &Path, duration: f64) -> (u64, Option<u64>) {
    let Ok(log) = fs::read_to_string(dir.join(PROXY_PROGRESS)) else { return (0, None) };
    let Some(last_newline) = log.rfind('\n') else { return (0, None) };
    let mut records = log[..last_newline].rsplit('\n');
    if !records.by_ref().any(|line| line.starts_with("progress=")) { return (0, None); }
    let mut time = None;
    let mut speed = None;
    for line in records.take_while(|line| !line.starts_with("progress=")) {
        if let Some(us) = line.trim().strip_prefix("out_time_us=").and_then(|n| n.parse::<f64>().ok()) {
            time = Some(us / 1e6);
        } else if let Some(rate) = line.trim().strip_prefix("speed=").and_then(|rate| rate.trim().strip_suffix('x'))
            .and_then(|rate| rate.parse::<f64>().ok()).filter(|rate| rate.is_finite() && *rate > 0.0)
        {
            speed = Some(rate);
        }
    }
    let Some(time) = time.filter(|t| t.is_finite() && duration > 0.0) else { return (0, None) };
    let pct = ((100.0 * time / duration).floor() as u64).min(99);
    let eta = speed.map(|speed| ((duration - time).max(0.0) / speed).ceil() as u64);
    (pct, eta)
}

fn read_proxy_request(dir: &Path) -> Result<ProxyImport> {
    serde_json::from_reader(fs::File::open(dir.join(PROXY_REQUEST))?).context("read proxy job request")
}

pub(crate) fn proxy_worker(dir: &Path) -> Result<()> {
    let request = read_proxy_request(dir)?;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let media = request.media.clone();
    let duration = request.duration;
    let monitor_dir = dir.to_owned();
    let monitor = std::thread::spawn(move || {
        let mut last = None;
        loop {
            let progress = proxy_progress(&monitor_dir, duration);
            if last != Some(progress) {
                let eta = progress.1.map_or_else(|| "unknown".to_owned(), |n| format!("{n}s"));
                eprintln!("proxy {media}: {}%, ETA {eta}", progress.0);
                last = Some(progress);
            }
            if rx.recv_timeout(std::time::Duration::from_secs(1)) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                break;
            }
        }
    });
    let result = (|| -> Result<Value> {
        let p = Project::load(&request.project)?;
        let check_source = |p: &Project| -> Result<()> {
            let current = p.media_path(&request.project, &request.media).context("media was removed during proxy creation")?;
            ensure!(current.canonicalize()? == request.source && source_stamp(&current) == Some(request.stamp),
                "media changed during proxy creation; import it again");
            Ok(())
        };
        check_source(&p)?;
        let mut result = json!({"media": request.media});
        // The encoder already holds a per-media proxy lock. Do not hold the
        // catalog-wide import lock for the duration of an encode.
        let proxy = prepare_import_proxy(&request, &p, &mut result);
        let cache = ImportCache::lock(&request.project, true);
        check_source(&Project::load(&request.project)?)?;
        if let Err(error) = import_derivatives(&request.project, &mut result, false, proxy, cache) {
            result["derivative_error"] = json!(format!("{error:#}"));
        }
        Ok(result)
    })();
    drop(tx);
    monitor.join().map_err(|_| anyhow::anyhow!("proxy progress worker panicked"))?;
    let mut result = result.unwrap_or_else(|error| json!({"media": request.media, "proxy_status": {
        "state": "unavailable", "error": format!("{error:#}")
    }}));
    result["proxy_status"].as_object().and_then(|status| status.get("error")).and_then(Value::as_str)
        .map_or_else(|| eprintln!("proxy {}: 100%, ETA 0s", request.media),
            |error| eprintln!("proxy {}: {error}", request.media));
    result.as_object_mut().context("invalid proxy result")?.remove("media");
    crate::agent_install::atomic_write(&dir.join(PROXY_RESULT), &serde_json::to_vec(&result)?)
}

pub(crate) fn proxy_job_status(id: &str) -> Result<Value> {
    ensure!(id.strip_prefix("plastic-cli-").and_then(|tail| tail.split_once('-')).is_some_and(|(a, b)|
        [a, b].into_iter().all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
    ), "invalid proxy job ID");
    let dir = proxy_job_root()?.join(id);
    ensure!(real_directory(&dir)?, "unknown proxy job {id}");
    let request = read_proxy_request(&dir)?;
    let lock = fs::File::open(dir.join(PROXY_LOCK))?;
    let (progress, eta) = proxy_progress(&dir, request.duration);
    let mut view = json!({
        "jobId": id, "media": request.media, "project": request.project, "state": "running",
        "percent": progress, "eta_seconds": eta, "logPath": dir.join("proxy.log"),
    });
    match lock.try_lock_shared() {
        Ok(()) => {
            match fs::File::open(dir.join(PROXY_RESULT)) {
                Ok(file) => {
                    let result: Value = serde_json::from_reader(file)?;
                    if let Some(error) = result["proxy_status"]["error"].as_str() {
                        view["state"] = "failed".into();
                        view["error"] = error.into();
                        view["eta_seconds"] = Value::Null;
                    } else {
                        view["state"] = "done".into();
                        view["percent"] = 100.into();
                        view["eta_seconds"] = 0.into();
                    }
                    view["result"] = result;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    view["state"] = "failed".into();
                    view["error"] = "proxy worker exited before saving its result".into();
                    view["eta_seconds"] = Value::Null;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(std::fs::TryLockError::WouldBlock) => {}
        Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
    }
    Ok(view)
}

fn must_copy(path: &Path) -> bool {
    let temp = std::env::temp_dir();
    // The MCP worker runs in a private TMPDIR created directly under the
    // server's TMPDIR. Inputs in the server's temp folder are still temporary.
    let server_temp = if std::env::args_os().nth(1).as_deref() == Some(OsStr::new(crate::MCP_WORKER_ARG)) {
        temp.parent().map(Path::to_owned)
    } else {
        None
    };
    let downloads = std::env::var_os("HOME").filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Downloads"));
    [temp, crate::library::library_root(None)].into_iter()
        .chain(server_temp)
        .chain(downloads)
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| path.starts_with(root))
        || system_temp_path(path)
}

fn system_temp_path(path: &Path) -> bool {
    ["/tmp", "/private/tmp", "/var/folders", "/private/var/folders"].iter().any(|root| path.starts_with(root))
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn system_temp_roots_match_path_components() {
        for root in ["/tmp", "/private/tmp", "/var/folders", "/private/var/folders"] {
            assert!(system_temp_path(&Path::new(root).join("scratch/clip.mov")));
            assert!(!system_temp_path(Path::new(&format!("{root}-permanent/clip.mov"))));
        }
    }

    #[test]
    fn an_open_source_survives_disappearance_and_does_not_clobber_a_destination() {
        let stage = crate::TempDir::new().unwrap();
        let source = stage.0.join("source");
        let dest = stage.0.join("dest");
        fs::write(&source, b"source bytes").unwrap();
        let open = fs::File::open(&source).unwrap();
        let second = open.try_clone().unwrap();
        fs::remove_file(&source).unwrap();
        fs::write(&source, b"different bytes at the same path").unwrap();
        copy_open_file(open, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"source bytes");
        assert!(copy_open_file(second, &dest).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"source bytes");
        assert_eq!(fs::read(source).unwrap(), b"different bytes at the same path");
    }
}

fn real_directory(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(meta.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn check_local_history(root: &Path) -> Result<()> {
    match root.join(".revs").symlink_metadata() {
        Ok(meta) => ensure!(meta.is_dir(), "project history directory must not be a symlink"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(crate) fn state_dir(root: &Path, name: &str, create: bool) -> Result<Option<PathBuf>> {
    let mut dir = root.to_owned();
    for dir_name in [".plastic", name] {
        dir.push(dir_name);
        if create {
            match fs::create_dir(&dir) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        if !real_directory(&dir)? {
            ensure!(!create, "{} is not a regular directory", dir.display());
            return Ok(None);
        }
    }
    Ok(Some(dir))
}

/// Device, inode, length, mtime and ctime. Comparisons ignore the device number, because macOS can
/// renumber an APFS volume across a reboot; it stays in the saved form so existing caches still load.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct FileStamp(u64, u64, u64, i64, i64, i64, i64);

impl PartialEq for FileStamp {
    fn eq(&self, other: &Self) -> bool {
        (self.1, self.2, self.3, self.4, self.5, self.6) == (other.1, other.2, other.3, other.4, other.5, other.6)
    }
}

impl Eq for FileStamp {}

impl FileStamp {
    fn new(m: &fs::Metadata) -> Self {
        Self(m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec())
    }

    fn regular(path: &Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        meta.is_file().then(|| Self::new(&meta))
    }

    fn same_file(self, other: Self) -> bool {
        self.1 == other.1
    }
}

#[derive(Serialize, Deserialize)]
struct ImportRef {
    source: FileStamp,
    digest: String,
    proxy: Option<(PathBuf, FileStamp)>,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct ImportCache {
    #[serde(skip)]
    dir: PathBuf,
    refs: BTreeMap<String, ImportRef>,
    files: BTreeMap<String, FileStamp>,
}

impl ImportCache {
    fn directory(root: &Path, create: bool) -> Result<Option<PathBuf>> {
        state_dir(root, "import-cache-v1", create)
    }

    fn read(dir: PathBuf) -> Result<Self> {
        let index = dir.join("index.json");
        let mut cache = match index.symlink_metadata() {
            Ok(meta) if meta.is_file() => serde_json::from_slice(&fs::read(index)?)?,
            Ok(_) => bail!("import cache index must be a regular file"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        cache.dir = dir;
        Ok(cache)
    }

    fn lock(root: &Path, create: bool) -> Result<Option<(Self, fs::File)>> {
        let pending = plastic_core::history::with_asset_write(root, || {
            let Some(dir) = Self::directory(root, create)? else { return Ok(None) };
            let path = dir.join("lock");
            let lock = match fs::File::create_new(&path) {
                Ok(lock) => lock,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    ensure!(FileStamp::regular(&path).is_some(), "import cache lock must be a regular file");
                    fs::File::open(path)?
                }
                Err(e) => return Err(e.into()),
            };
            Ok(Some((dir, lock)))
        })?;
        let Some((dir, lock)) = pending else { return Ok(None) };
        lock.lock()?;
        Ok(Some((Self::read(dir)?, lock)))
    }

    pub(crate) fn load(root: &Path) -> Self {
        Self::directory(root, false).ok().flatten()
            .and_then(|dir| Self::read(dir).ok()).unwrap_or_default()
    }

    fn save(&self) -> Result<()> {
        let root = self.project_root()?;
        plastic_core::history::with_asset_write(&root, || self.save_unchecked())
    }

    fn save_unchecked(&self) -> Result<()> {
        crate::agent_install::atomic_write(&self.dir.join("index.json"), &serde_json::to_vec(self)?)
    }

    fn project_root(&self) -> Result<PathBuf> {
        self.dir.parent().and_then(Path::parent).map(Path::to_owned)
            .context("import cache is outside project state")
    }

    fn owned_file(&self, name: &str) -> Option<PathBuf> {
        let stamp = self.files.get(name)?;
        let path = self.dir.join(name);
        (FileStamp::regular(&path) == Some(*stamp) && stamp.2 > 0).then_some(path)
    }

    pub(crate) fn derivatives(&self, id: &str, source: Option<&Path>) -> Value {
        let record = self.refs.get(id).filter(|record| {
            valid_digest(&record.digest) && source.and_then(source_stamp) == Some(record.source)
        });
        let artifact = |kind| record.and_then(|r| self.owned_file(&format!("{}-{kind}.png", r.digest)));
        let mut previews = json!({ "poster": artifact("poster"), "waveform": artifact("waveform") });
        if let Some(strip) = artifact("thumbnail-strip") {
            previews["thumbnail_strip"] = json!(strip);
        }
        previews
    }

    fn generate(
        &mut self, digest: &str, kind: &str, source: &Path, stamp: FileStamp,
        write: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let name = format!("{digest}-{kind}.png");
        if self.owned_file(&name).is_some() { return Ok(()) }
        let target = self.dir.join(&name);
        let stage = crate::TempDir::new()?;
        let tmp = stage.0.join("preview.png");
        write(&tmp)?;
        ensure!(source_stamp(source) == Some(stamp), "source changed while generating {kind}");
        let root = self.project_root()?;
        plastic_core::history::with_asset_write(&root, || {
            let publish = crate::TempDir::new_in(&self.dir)?;
            let staged = publish.0.join("preview.png");
            fs::copy(&tmp, &staged)?;
            fs::File::open(&staged)?.sync_all()?;
            fs::hard_link(&staged, &target)?;
            fs::remove_file(staged)?;
            Ok(())
        })?;
        self.files.insert(name, FileStamp::regular(&target).context("import cache output disappeared")?);
        Ok(())
    }

    fn remove_refs(&mut self, root: &Path, ids: &[String], sources: &[FileStamp]) -> (Vec<PathBuf>, Vec<String>) {
        match plastic_core::history::with_asset_write(root, || {
            Ok(self.remove_refs_unchecked(ids, sources))
        }) {
            Ok(result) => result,
            Err(error) => (vec![], vec![format!("{error:#}")]),
        }
    }

    fn remove_refs_unchecked(&mut self, ids: &[String], sources: &[FileStamp]) -> (Vec<PathBuf>, Vec<String>) {
        let (mut removed, mut errors) = (Vec::new(), Vec::new());
        for id in ids {
            let Some(record) = self.refs.remove(id) else { continue };
            if valid_digest(&record.digest) && !self.refs.values().any(|r| r.digest == record.digest) {
                // Another bundle can link a published strip by path. A local
                // reference count cannot prove that it is safe to delete.
                for kind in ["poster", "waveform"] {
                    let name = format!("{}-{kind}.png", record.digest);
                    if let Some(path) = self.owned_file(&name) {
                        let stamp = self.files[&name];
                        remove_if_owned(&path, stamp, sources, &mut removed, &mut errors);
                    }
                    self.files.remove(&name);
                }
            }
            // A proxy may be another project's linked source. Removing this
            // record cannot prove that its on-disk proxy is unused.
        }
        if let Err(error) = self.save_unchecked() { errors.push(format!("{error:#}")); }
        (removed, errors)
    }
}

fn remove_if_owned(path: &Path, stamp: FileStamp, sources: &[FileStamp], removed: &mut Vec<PathBuf>, errors: &mut Vec<String>) {
    if sources.iter().any(|&source| source.same_file(stamp)) || FileStamp::regular(path) != Some(stamp) { return }
    match fs::remove_file(path) {
        Ok(()) => removed.push(path.to_owned()),
        Err(error) => errors.push(format!("{}: {error}", path.display())),
    }
}

pub(crate) fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn source_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = path.metadata().ok()?;
    metadata.is_file().then(|| FileStamp::new(&metadata))
}

pub(crate) fn source_content(path: &Path) -> Result<(FileStamp, String)> {
    ensure!(source_stamp(path).is_some(), "source is not a regular file");
    let mut file = fs::File::open(path)?;
    let stamp = FileStamp::new(&file.metadata()?);
    ensure!(source_stamp(path) == Some(stamp), "source is not a regular file");
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 { break; }
        hash.update(&buffer[..n]);
    }
    ensure!(source_stamp(path) == Some(stamp), "source changed while reading import content");
    Ok((stamp, hex::encode(hash.finalize())))
}

fn prepare_import_proxy(request: &ProxyImport, p: &Project, report: &mut Value) -> Option<(PathBuf, FileStamp)> {
    use plastic_media::proxy;
    let (root, id, source) = (&request.project, &request.media, &request.source);
    let (resolution, fps) = (request.resolution.unwrap_or(1080), request.fps);
    let prepare = || -> Result<Option<proxy::ProxyStatus>> {
        if !proxy::needs_proxy(source, resolution, fps)? { return Ok(None) }
        let reuse = |target: &Path| -> Result<bool> {
            let cache = ImportCache::load(root);
            if !cache.refs.values().any(|record| record.proxy.is_some()) { return Ok(false) }
            let Ok((stamp, digest)) = source_content(source) else { return Ok(false) };
            for (other, record) in &cache.refs {
                if other == id || record.digest != digest { continue }
                let Some(peer) = p.media_path(root, other) else { continue };
                if source_stamp(&peer) != Some(record.source) { continue }
                let Some(path) = proxy::reusable_proxy(p, root, other, resolution, fps) else { continue };
                let Some((published, proxy_stamp)) = &record.proxy else { continue };
                if *published != path || FileStamp::regular(&path) != Some(*proxy_stamp) { continue }
                let stage = crate::TempDir::new_in(target.parent().context("proxy requires a shard")?)?;
                let copy = stage.0.join("proxy.mov");
                if copy_or_clone(&path, &copy).is_err() { continue }
                ensure!(source_stamp(source) == Some(stamp), "source changed while reusing its proxy");
                if source_stamp(&peer) != Some(record.source) || FileStamp::regular(&path) != Some(*proxy_stamp) { continue }
                fs::rename(copy, target)?;
                return Ok(true);
            }
            Ok(false)
        };
        crate::proxy_cmd::build_admitted(p, root, id, resolution, fps, false, reuse).map(Some)
    };
    let before = proxy::proxy_status(p, root, id).ok();
    match prepare() {
        Ok(Some(status)) => {
            let owned = if before.as_ref() != Some(&status)
                && let proxy::ProxyStatus::Ready { path, .. } = &status
            {
                FileStamp::regular(path).map(|stamp| (path.clone(), stamp))
            } else { None };
            report["proxy_status"] = json!(status);
            owned
        }
        Ok(None) => None,
        Err(error) => {
            report["proxy_status"] = json!({"state":"unavailable","error":format!("{error:#}")});
            None
        }
    }
}

fn import_derivatives(
    root: &Path, report: &mut Value, posters_only: bool, proxy: Option<(PathBuf, FileStamp)>,
    cache: Result<Option<(ImportCache, fs::File)>>,
) -> Result<()> {
    let id = report["media"].as_str().context("added media did not return an ID")?.to_owned();
    let p = Project::load(root)?;
    let media = p.media.get(&id).context("added media no longer exists")?;
    let source = p.media_path(root, &id).context("added media has no source")?;
    let mut errors = Vec::new();
    let (mut cache, _lock) = cache?.context("missing import cache directory")?;
    let cached = cache.refs.get(&id).filter(|record| {
        valid_digest(&record.digest) && source_stamp(&source) == Some(record.source)
    });
    let (stamp, digest) = cached.map_or_else(|| source_content(&source), |r| Ok((r.source, r.digest.clone())))?;
    let proxy = proxy.or_else(|| cached.and_then(|record| record.proxy.clone()));
    if matches!(media.kind, MediaKind::Video { .. } | MediaKind::Image { .. })
        && let Err(error) = cache.generate(&digest, "poster", &source, stamp, |tmp| grab(&source, 0.0, tmp, 320))
    {
        errors.push(format!("poster: {error:#}"));
    }
    if !posters_only && matches!(media.kind, MediaKind::Video { has_audio: true, .. } | MediaKind::Audio { .. })
        && let Err(error) = cache.generate(&digest, "waveform", &source, stamp, |tmp| {
            crate::audio_tools::waveform(&source, tmp, 320, 64, None).map(|_| ())
        })
    {
        errors.push(format!("waveform: {error:#}"));
    }
    if !posters_only
        && let MediaKind::Video { duration, .. } = media.kind
        && duration.secs() > 0.5
        && let Err(error) = cache.generate(&digest, "thumbnail-strip", &source, stamp, |tmp| {
            import_thumbnail_strip(&source, duration.secs(), tmp)
        })
    {
        errors.push(format!("thumbnail strip: {error:#}"));
    }
    cache.refs.insert(id, ImportRef { source: stamp, digest, proxy });
    cache.save()?;
    ensure!(errors.is_empty(), "{}", errors.join("; "));
    Ok(())
}

fn import_thumbnail_strip(source: &Path, duration: f64, output: &Path) -> Result<()> {
    // Keep the usual half-second/one-second spacing, but bound the sprite size
    // for multi-hour recordings. A clip with one sample already has a poster.
    const MAX_TILES: usize = 256;
    let interval: f64 = if duration < 120.0 { 0.5 } else { 1.0 };
    let tiles = ((duration / interval).ceil() as usize).clamp(2, MAX_TILES);
    let fps = (1.0 / interval).min(tiles as f64 / duration);
    let cols = tiles.min(16);
    let rows = tiles.div_ceil(cols);
    let filter = format!(
        "fps={fps}:start_time=0:round=up,\
         scale='max(1,round(iw*min(1,120/max(iw,ih))))':'max(1,round(ih*min(1,120/max(iw,ih))))',setsar=1,\
         tile={cols}x{rows}:nb_frames={tiles}"
    );
    ffmpeg([
        Path::new("-v"), Path::new("error"), Path::new("-i"), source,
        Path::new("-map"), Path::new("0:v:0"), Path::new("-vf"), Path::new(&filter),
        Path::new("-frames:v"), Path::new("1"), Path::new("-threads"), Path::new("1"),
        Path::new("-update"), Path::new("1"), output,
    ])?;
    Ok(())
}

pub(crate) fn copy_or_clone(source: &Path, out: &Path) -> Result<()> {
    (|| -> Result<()> {
        let mut options = fs::File::options();
        options.read(true);
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            const O_NOFOLLOW: i32 = 0x100;
            const O_NONBLOCK: i32 = 0x4;
            options.custom_flags(O_NOFOLLOW | O_NONBLOCK);
        }
        copy_open_file(options.open(source)?, out)
    })().with_context(|| format!("copy {} to {}", source.display(), out.display()))
}

fn copy_open_file(mut source: fs::File, out: &Path) -> Result<()> {
    let before = source.metadata()?;
    ensure!(before.is_file(), "media input is not a regular file");

    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CString, c_char, c_int};
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn fclonefileat(src: c_int, dir: c_int, dst: *const c_char, flags: u32) -> c_int;
        }
        const AT_FDCWD: c_int = -2;
        let dst = CString::new(out.as_os_str().as_bytes())?;
        // SAFETY: the source descriptor and NUL-terminated destination outlive this call.
        if unsafe { fclonefileat(source.as_raw_fd(), AT_FDCWD, dst.as_ptr(), 0) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if !matches!(error.kind(), io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported) {
            return Err(error.into());
        }
    }

    let mut dest = fs::File::create_new(out)?;
    let pending = crate::PendingFiles(vec![out.to_owned()]);
    let copied = io::copy(&mut source, &mut dest)?;
    let after = source.metadata()?;
    ensure!(copied == before.len() && copied == after.len() && before.modified()? == after.modified()?,
        "source changed while copying");
    dest.set_permissions(before.permissions())?;
    dest.sync_all()?;
    pending.keep();
    Ok(())
}

fn copy_into_bundle(source: &Path, root: &Path) -> Result<(PathBuf, crate::PendingFiles)> {
    let dir = root.join("media");
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    ensure!(real_directory(&dir)?, "media directory must not be a symlink");
    let stage = crate::TempDir::new_in(&dir)?;
    let staged = stage.0.join("copy");
    copy_or_clone(source, &staged)?;
    let name = source.file_name().context("media file needs a name")?;
    let stem = source.file_stem().unwrap_or(name).to_string_lossy();
    let ext = source.extension().map(|ext| format!(".{}", ext.to_string_lossy())).unwrap_or_default();
    for n in 1.. {
        let file = dir.join(if n == 1 { name.to_owned() } else { format!("{stem}-{n}{ext}").into() });
        match fs::hard_link(&staged, &file) {
            Ok(()) => {
                let pending = crate::PendingFiles(vec![file.clone()]);
                return Ok((file, pending));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!("unbounded media filename allocation")
}

pub(crate) fn remove(project: &Path, names: Vec<String>) -> Result<Value> {
    let root = project.canonicalize()?;
    check_local_history(&root)?;
    let cache = ImportCache::lock(&root, false);
    let (mut next, rev) = Project::load_revision(&root)?;
    // A cache file can itself have been registered as media, even under an alias.
    let sources: Vec<_> = next.media.keys().filter_map(|id| source_stamp(&next.media_path(&root, id)?)).collect();
    let mut ids = Vec::with_capacity(names.len());
    for name in names {
        let id = crate::proxy_cmd::media_id(&next, &name)?.to_owned();
        plastic_core::ops::remove_media(&mut next, &id)?;
        ids.push(id);
    }
    let label = format!("media rm {}", ids.join(" "));
    let transcript = plastic_core::history::read_sidecar(&root, "transcript.json")?;
    let filtered = transcript.as_deref().map(|bytes| -> Result<_> {
        let mut rows: Vec<Value> = serde_json::from_slice(bytes).context("parse transcript")?;
        let len = rows.len();
        rows.retain(|row| !row["media"].as_str().is_some_and(|id| ids.iter().any(|removed| removed == id)));
        Ok((rows.len() != len).then_some(rows))
    }).transpose()?.flatten();
    if let Some(rows) = filtered {
        plastic_core::history::save_with_history_and_sidecar_if_revision(
            &next, &root, &label, &rev, "transcript.json", &serde_json::to_vec_pretty(&rows)?, transcript.as_deref(),
        )?;
    } else {
        crate::save(&next, &root, &label, &rev)?;
    }

    // Source files are never deleted. Only unchanged files generated by this
    // import cache are eligible for cleanup, and only after the edit commits.
    let (deleted_files, cleanup_errors) = match cache {
        Ok(Some((mut cache, _lock))) => cache.remove_refs(&root, &ids, &sources),
        Ok(None) => (vec![], vec![]),
        Err(error) => (vec![], vec![format!("{error:#}")]),
    };
    Ok(json!({
        "removed": if ids.len() == 1 { json!(ids[0]) } else { json!(ids) },
        "deleted_files": deleted_files, "cleanup_errors": cleanup_errors,
    }))
}

/// Runs ffmpeg with `-nostdin`, returns its stderr, and fails with the stderr tail on a bad exit.
pub(crate) fn ffmpeg<I, S>(args: I) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("run ffmpeg (is it installed?)")?;
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        let tail: String = stderr.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
        bail!("ffmpeg failed ({}): {tail}", out.status);
    }
    Ok(stderr)
}

/// Scene cuts of `file` in source seconds; `threshold` is ffmpeg's 0..1 scene score (0.3 is a good start).
pub fn scenes(file: &Path, threshold: f64) -> Result<Vec<f64>> {
    check_scene_threshold(threshold)?;
    let filter = format!("select='gt(scene,{threshold})',showinfo");
    let stderr = ffmpeg([OsStr::new("-i"), file.as_os_str(), "-an".as_ref(), "-vf".as_ref(), filter.as_ref(), "-f".as_ref(), "null".as_ref(), "-".as_ref()])
        .with_context(|| format!("detect scenes in {}", file.display()))?;
    Ok(stderr
        .lines()
        .filter(|l| l.contains("showinfo"))
        .filter_map(|l| {
            let rest = l.split("pts_time:").nth(1)?;
            rest.split_whitespace().next()?.parse::<f64>().ok()
        })
        .collect())
}

fn check_scene_threshold(threshold: f64) -> Result<()> {
    anyhow::ensure!(threshold > 0.0 && threshold < 1.0, "threshold {threshold} must be between 0 and 1");
    Ok(())
}

// Bump when the detector's fixed ffmpeg options or cut parsing change.
const SCENE_CACHE_VERSION: u8 = 2;

fn scene_source_stamp(m: fs::Metadata) -> (u64, u64, u64, i64, i64, i64, i64) {
    (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec())
}

fn cached_scenes(bytes: &[u8], key: &str) -> Option<Vec<f64>> {
    let (checksum, payload): (String, String) = serde_json::from_slice(bytes).ok()?;
    if checksum != hex::encode(Sha256::digest(payload.as_bytes())) {
        return None;
    }
    let (cached_key, cuts): (&str, Vec<f64>) = serde_json::from_str(&payload).ok()?;
    (cached_key == key).then_some(cuts)
}

pub(crate) fn project_scenes(project: &Path, file: &Path, threshold: f64) -> Result<Value> {
    check_scene_threshold(threshold)?;
    let source = file.canonicalize()?;
    // One slot per source and threshold, so replacing a large file does not
    // accumulate old entries. Reuse still requires the content key to match.
    let options = serde_json::to_vec(&(SCENE_CACHE_VERSION, &source, threshold))?;
    let slot = hex::encode(Sha256::digest(&options));
    let dir = project.join(".plastic/scenes");
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join(format!("{slot}.lock")))?;
    lock.lock()?;
    let mut input = fs::File::open(&source)?;
    let before = scene_source_stamp(input.metadata()?);
    let unchanged = || -> Result<()> {
        anyhow::ensure!(before == scene_source_stamp(fs::metadata(file)?), "scene source changed during scan: {}", file.display());
        Ok(())
    };
    let mut hash = Sha256::new();
    hash.update(options);
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 { break; }
        hash.update(&buffer[..n]);
    }
    let key = hex::encode(hash.finalize());
    unchanged()?;
    let path = dir.join(format!("{slot}.json"));
    if let Ok(bytes) = fs::read(&path)
        && let Some(cuts) = cached_scenes(&bytes, &key)
    {
        unchanged()?;
        return Ok(json!({"cuts": cuts, "cached": true}));
    }
    let cuts = scenes(&source, threshold)?;
    unchanged()?;
    let payload = serde_json::to_string(&(&key, &cuts))?;
    let checksum = hex::encode(Sha256::digest(payload.as_bytes()));
    let stage = crate::TempDir::new_in(&dir)?;
    let staged = stage.0.join("cuts.json");
    fs::write(&staged, serde_json::to_vec(&(checksum, payload))?)?;
    fs::rename(staged, path)?;
    Ok(json!({"cuts": cuts, "cached": false}))
}

/// Writes one frame of `file` at `at` seconds to `out` (png or jpg by extension), `width` px wide (0 keeps the source size).
pub fn grab(file: &Path, at: f64, out: &Path, width: u32) -> Result<()> {
    grab_frame(file, at, out, width, None, &[])
}

/// Scales or converts one RGBA picture, with the same result as `grab` on a PNG of it.
pub fn write_rgba(rgba: &[u8], (w, h): (u32, u32), out: &Path, width: u32) -> Result<()> {
    ensure!(w > 0 && h > 0 && rgba.len() as u64 == u64::from(w) * u64::from(h) * 4, "invalid RGBA dimensions for {}", out.display());
    let temp = crate::TempDir::new()?;
    let raw = temp.0.join("full.rgba");
    std::fs::write(&raw, rgba).with_context(|| format!("write {}", raw.display()))?;
    let size = format!("{w}x{h}");
    grab_frame(&raw, 0.0, out, width, Some(true), &["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size])
}

fn grab_frame(file: &Path, at: f64, out: &Path, width: u32, still: Option<bool>, input: &[&str]) -> Result<()> {
    if !at.is_finite() || at < 0.0 {
        bail!("time {at} must be finite and nonnegative");
    }
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !["png", "jpg", "jpeg"].contains(&ext.as_str()) {
        bail!("{} must end in .png, .jpg or .jpeg", out.display());
    }
    let tmp = partial_sibling(out, &ext);
    let result = (|| {
        let mut args: Vec<std::ffi::OsString> = vec!["-v".into(), "error".into()];
        // Input seeking skips a still image's only frame, even at 0 s, so a still never seeks:
        // filmstrips and sheets ask a photo for a frame at its midpoint (0.02 s for a 0.04 s JPEG).
        let seek = format!("{:.3}", at.abs());
        if seek != "0.000" {
            let is_still = match still {
                Some(still) => still,
                None => plastic_media::probe::probe(file)?.kind == plastic_media::probe::ProbeKind::Image,
            };
            if !is_still {
                args.extend(["-ss".into(), seek.into()]);
            }
        }
        args.extend(input.iter().map(Into::into));
        args.extend(["-i".into(), file.into(), "-an".into(), "-frames:v".into(), "1".into()]);
        if width > 0 {
            args.extend(["-vf".into(), format!("scale={width}:-2").into()]);
        }
        if ext != "png" {
            args.extend(["-q:v".into(), "2".into()]);
        }
        args.extend(["-update".into(), "1".into(), "-y".into(), tmp.clone().into()]);
        ffmpeg(args).with_context(|| format!("grab frame at {at}s from {}", file.display()))?;
        if std::fs::metadata(&tmp).map_or(true, |m| m.len() == 0) {
            bail!("no frame at {at}s in {} (past the end?)", file.display());
        }
        std::fs::rename(&tmp, out).with_context(|| format!("write {}", out.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Tiles `count` evenly spaced frames of `file` into one image (6 columns at most) and returns the source times used.
pub fn filmstrip(file: &Path, count: Option<usize>, every: Option<f64>, at: Vec<f64>, columns: Option<usize>, out: &Path, width: u32) -> Result<Vec<f64>> {
    const MAX_TILES: usize = 200;
    let width = if width == 0 { 320 } else { width };
    let probe = plastic_media::probe::probe(file)?;
    let duration = probe.duration;
    let still = probe.kind == plastic_media::probe::ProbeKind::Image;
    if !still && (!duration.is_finite() || duration <= 0.0) {
        bail!("{} has no duration", file.display());
    }
    // A photo has one frame: validate the request first, then show it once.
    let times: Vec<f64> = if !at.is_empty() {
        ensure!((1..=MAX_TILES).contains(&at.len()), "filmstrip needs 1 to {MAX_TILES} frames");
        if still {
            ensure!(at.iter().all(|&t| t.is_finite() && t >= 0.0), "filmstrip times must be finite and nonnegative");
            vec![0.0]
        } else {
            ensure!(
                at.iter().all(|&t| t.is_finite() && t >= 0.0 && t < duration),
                "filmstrip times must be inside the source duration ({duration}s)"
            );
            at
        }
    } else if let Some(every) = every {
        ensure!(every.is_finite() && every > 0.0, "--every must be positive and finite");
        if still {
            vec![0.0]
        } else {
            let n = (duration / every).ceil() as usize;
            ensure!(n <= MAX_TILES, "--every would create more than {MAX_TILES} tiles");
            (0..n).map(|i| i as f64 * every).collect()
        }
    } else {
        let count = count.unwrap_or(12);
        ensure!((1..=MAX_TILES).contains(&count), "count {count} must be between 1 and {MAX_TILES}");
        if still {
            vec![0.0]
        } else {
            (0..count).map(|i| (i as f64 + 0.5) / count as f64 * duration).collect()
        }
    };
    ensure!((1..=MAX_TILES).contains(&times.len()), "filmstrip needs 1 to {MAX_TILES} frames");
    ensure!(still || times.iter().all(|&t| t.is_finite() && t >= 0.0 && t < duration), "filmstrip times must be inside the source duration ({duration}s)");
    let count = times.len();
    let cols = columns.unwrap_or(count.min(6));
    ensure!((1..=MAX_TILES).contains(&cols), "--columns must be 1 to {MAX_TILES}");
    if let Some(dir) = out.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    let scratch = crate::TempDir::new()?;
    let tmp = &scratch.0;
    let result = (|| {
        for (i, t) in times.iter().enumerate() {
            grab_frame(file, *t, &tmp.join(format!("f{i:03}.png")), width, Some(still), &[])?;
        }
        let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
        let part = partial_sibling(out, &ext);
        let frames: Vec<PathBuf> = (0..count).map(|i| tmp.join(format!("f{i:03}.png"))).collect();
        let labels: Vec<String> = times.iter().map(|t| format!("{t:.2}s")).collect();
        let made = crate::inspect::burned_contact_sheet(&frames, &labels, cols, width, &part).context("tile filmstrip").and_then(|()| std::fs::rename(&part, out).with_context(|| format!("write {}", out.display())));
        if made.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        made
    })();
    result.map(|()| times)
}

fn partial_sibling(out: &Path, ext: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stem = out.file_stem().map_or_else(|| "out".into(), |s| s.to_string_lossy().into_owned());
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    out.with_file_name(format!("{stem}.partial-{}-{n}.{ext}", std::process::id()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn write_rgba_gives_the_bytes_that_grab_gives_for_a_png() {
        let dir = crate::TempDir::new().unwrap();
        let (w, h) = (101, 57);
        let px: Vec<u8> = (0..w * h * 4).map(|i: u32| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        let png = dir.0.join("full.png");
        crate::write_png(&png, w, h, &px).unwrap();
        for (name, width) in [("a.jpg", 0), ("b.jpg", 40), ("c.png", 40), ("d.png", 0)] {
            let (want, got) = (dir.0.join(format!("want-{name}")), dir.0.join(format!("got-{name}")));
            grab(&png, 0.0, &want, width).unwrap();
            write_rgba(&px, (w, h), &got, width).unwrap();
            assert_eq!(std::fs::read(got).unwrap(), std::fs::read(want).unwrap(), "{name}");
        }
        assert!(write_rgba(&px[4..], (w, h), &dir.0.join("short.jpg"), 0).is_err());
    }

    #[test]
    fn grabs_the_first_frame_of_a_still_image() {
        let temp = crate::TempDir::new().unwrap();
        let photo = temp.0.join("photo.jpeg");
        let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=c=red:s=64x96", "-frames:v", "1", "-y"])
            .arg(&photo).status().unwrap();
        assert!(made.success());
        let poster = temp.0.join("poster.png");
        grab(&photo, 0.0, &poster, 32).unwrap();
        assert!(fs::metadata(&poster).unwrap().len() > 0);
        let photo = temp.0.join("busy.jpeg");
        let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=64x96", "-frames:v", "1", "-y"])
            .arg(&photo).status().unwrap();
        assert!(made.success());
        assert!(plastic_media::probe::probe(&photo).unwrap().duration > 0.0);
        // A Pexels JPEG probes as 0.04 s long, and a filmstrip asks for its midpoint.
        grab(&photo, 0.02, &poster, 32).unwrap();
        let tiles = filmstrip(&photo, Some(3), None, vec![], None, &temp.0.join("strip.png"), 32).unwrap();
        assert_eq!(tiles, [0.0]);
        assert!(fs::metadata(temp.0.join("strip.png")).unwrap().len() > 0);
    }

    use super::*;

    #[test]
    fn import_cache_stamps_ignore_a_renumbered_volume() {
        let dir = test_dir("stamp-device");
        let file = dir.join("clip.mov");
        fs::write(&file, "clip").unwrap();
        let stamp = FileStamp::regular(&file).unwrap();
        // A stamp saved before macOS renumbered the volume, in the saved (array) form.
        let mut saved = serde_json::to_value(stamp).unwrap();
        saved[0] = (stamp.0 + 2).into();
        let renumbered: FileStamp = serde_json::from_value(saved).unwrap();
        assert_eq!(FileStamp::regular(&file), Some(renumbered));
        assert!(renumbered.same_file(stamp));
        fs::write(&file, "edited clip").unwrap();
        assert_ne!(FileStamp::regular(&file), Some(renumbered));
        fs::remove_dir_all(dir).unwrap();
    }

    fn test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-media-tools-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 3 s clip: red, green, blue, 1 s each, 320x180 at 30 fps.
    fn rgb_clip(dir: &Path) -> PathBuf {
        colour_clip(dir, ["red", "green", "blue"])
    }

    fn colour_clip(dir: &Path, colours: [&str; 3]) -> PathBuf {
        let out = dir.join("rgb.mp4");
        let mut args: Vec<String> = Vec::new();
        for c in colours {
            args.extend(["-f", "lavfi", "-i", &format!("color=c={c}:s=320x180:r=30:d=1")].map(String::from));
        }
        args.extend(["-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-y", out.to_str().unwrap()].map(String::from));
        ffmpeg(args).unwrap();
        out
    }

    fn dims(path: &Path) -> (u32, u32) {
        let out = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"]).arg(path).output().unwrap();
        let s = String::from_utf8(out.stdout).unwrap();
        let (w, h) = s.trim().split_once('x').unwrap();
        (w.parse().unwrap(), h.parse().unwrap())
    }

    fn pixel(path: &Path) -> Vec<u8> {
        let out = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(path).args(["-vf", "scale=1:1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap();
        out.stdout
    }

    #[test]
    fn scenes_finds_both_colour_cuts() {
        let dir = test_dir("scenes");
        let cuts = scenes(&colour_clip(&dir, ["black", "white", "red"]), 0.3).unwrap();
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        assert!((cuts[0] - 1.0).abs() < 0.1 && (cuts[1] - 2.0).abs() < 0.1, "{cuts:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn grab_writes_the_frame_at_the_time() {
        let dir = test_dir("grab");
        let clip = rgb_clip(&dir);
        let png = dir.join("g.png");
        grab(&clip, 0.5, &png, 160).unwrap();
        assert_eq!(dims(&png), (160, 90));
        let px = pixel(&png);
        assert!(px[0] > 200 && px[1] < 60 && px[2] < 60, "{px:?}");
        let jpg = dir.join("g.jpg");
        grab(&clip, 2.5, &jpg, 0).unwrap();
        assert_eq!(dims(&jpg), (320, 180));
        let px = pixel(&jpg);
        assert!(px[2] > 200 && px[0] < 60, "{px:?}");
        assert!(grab(&clip, 99.0, &dir.join("late.png"), 160).is_err());
        assert!(!dir.join("late.png").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn filmstrip_tiles_six_frames_in_one_row() {
        let dir = test_dir("strip");
        let clip = rgb_clip(&dir);
        let out = dir.join("strip.png");
        let times = filmstrip(&clip, Some(6), None, vec![], None, &out, 160).unwrap();
        assert_eq!(times.len(), 6);
        assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
        assert!(times[0] > 0.0 && times[5] < 3.0, "{times:?}");
        assert_eq!(dims(&out), (960, 90));
        let (_, _, plain) = crate::inspect::read_rgba(&out).unwrap();
        assert!(plain.chunks(4).any(|p| p[..3] != plain[..3]), "sheet is not blank");
        let wide = dir.join("wide.png");
        assert_eq!(filmstrip(&clip, Some(8), None, vec![], None, &wide, 160).unwrap().len(), 8);
        assert_eq!(dims(&wide), (960, 180));
        let nested = dir.join("new/folder/strip.png");
        filmstrip(&clip, Some(2), None, vec![], None, &nested, 160).unwrap();
        assert!(nested.exists());
        let bad_dir = dir.join("never-created/sub");
        assert!(filmstrip(&clip, Some(0), None, vec![], None, &bad_dir.join("strip.png"), 160).is_err());
        assert!(!bad_dir.exists(), "invalid filmstrip arguments must not create output folders");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simultaneous_writes_to_same_output_use_distinct_partials() {
        let out = Path::new("/tmp/frame.png");
        assert_ne!(partial_sibling(out, "png"), partial_sibling(out, "png"));
    }

    #[test]
    fn grabs_still_png_at_zero_and_sub_millisecond() {
        let temp = crate::TempDir::new().unwrap();
        let photo = temp.0.join("photo.png");
        crate::write_png(&photo, 32, 48, &[200u8; 32 * 48 * 4]).unwrap();
        let at_zero = temp.0.join("zero.png");
        grab(&photo, 0.0, &at_zero, 0).unwrap();
        assert!(fs::metadata(&at_zero).unwrap().len() > 0);
        assert_eq!(dims(&at_zero), (32, 48));
        let at_sub_ms = temp.0.join("sub-ms.png");
        grab(&photo, 0.0001, &at_sub_ms, 0).unwrap();
        assert!(fs::metadata(&at_sub_ms).unwrap().len() > 0);
        assert_eq!(dims(&at_sub_ms), (32, 48));
    }

    #[test]
    fn grabs_first_frame_of_video_at_zero() {
        let temp = crate::TempDir::new().unwrap();
        let clip = temp.0.join("testsrc.mp4");
        ffmpeg([
            Path::new("-v"), Path::new("error"),
            Path::new("-f"), Path::new("lavfi"),
            Path::new("-i"), Path::new("testsrc=duration=1:size=64x64:rate=10"),
            Path::new("-c:v"), Path::new("libx264"),
            Path::new("-pix_fmt"), Path::new("yuv420p"),
            Path::new("-y"), &clip,
        ]).unwrap();
        let out = temp.0.join("first.png");
        grab(&clip, 0.0, &out, 0).unwrap();
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(dims(&out), (64, 64));
    }

    #[test]
    fn filmstrip_on_still_photo_validates_arguments_before_collapsing() {
        let temp = crate::TempDir::new().unwrap();
        let photo = temp.0.join("photo.png");
        crate::write_png(&photo, 64, 48, &[180u8; 64 * 48 * 4]).unwrap();
        let out = temp.0.join("strip.png");
        assert!(filmstrip(&photo, Some(0), None, vec![], None, &out, 32).is_err());
        assert!(filmstrip(&photo, None, Some(-1.0), vec![], None, &out, 32).is_err());
        assert!(filmstrip(&photo, None, Some(f64::NAN), vec![], None, &out, 32).is_err());
        assert!(filmstrip(&photo, None, None, vec![-1.0], None, &out, 32).is_err());
        assert!(filmstrip(&photo, None, None, vec![f64::NAN], None, &out, 32).is_err());
        assert!(filmstrip(&photo, None, None, vec![0.0; 201], None, &out, 32).is_err());
        assert!(!out.exists());

        assert_eq!(filmstrip(&photo, Some(3), None, vec![], None, &out, 32).unwrap(), vec![0.0]);
        assert!(out.is_file());
        assert_eq!(filmstrip(&photo, None, Some(1.0), vec![], None, &out, 32).unwrap(), vec![0.0]);
        assert_eq!(filmstrip(&photo, None, None, vec![0.5, 1.5], None, &out, 32).unwrap(), vec![0.0]);
        let direct = temp.0.join("direct.png");
        grab_frame(&photo, 0.02, &direct, 32, Some(true), &[]).unwrap();
        assert!(fs::metadata(&direct).unwrap().len() > 0);
    }
}

fn retain_copy_on_commit<T>(root: &Path, file: &Path, pending: crate::PendingFiles, result: Result<T>) -> Result<T> {
    match result {
        Err(error) => {
            if plastic_core::history::is_post_commit_error(&error) || project_references_file(root, file) {
                pending.keep();
            }
            Err(error)
        }
        Ok(value) => {
            pending.keep();
            Ok(value)
        }
    }
}

fn project_references_file(root: &Path, file: &Path) -> bool {
    let Ok(project) = Project::load(root) else { return true };
    let Ok(file) = file.canonicalize() else { return true };
    project.media.values().any(|media| {
        root.join(&media.path).canonicalize().is_ok_and(|path| path == file)
    })
}

#[cfg(test)]
mod writer_tests {
    use super::*;

    #[test]
    fn media_add_refuses_unverified_editor_before_import_cache_creation() {
        let temp = crate::TempDir::new().unwrap();
        let project = temp.0.join("import.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Import writer test".into(),
            out: Some(project.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let manifest = fs::read(project.join("project.json")).unwrap();
        let editor = fs::OpenOptions::new().read(true).write(true)
            .open(project.join(".plastic/editor.lock")).unwrap();
        editor.lock().unwrap();
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/plastic-render/tests/fixtures/source-matte-person.png");

        let result = add(AddArgs {
            project: project.clone(),
            file,
            files: vec![],
            id: Some("still".into()),
            track: None,
            at: 0.0,
            still: 1.0,
            no_copy: true,
            copy: false,
            res: None,
            no_wait: false,
            no_proxy: true,
            proxy_later: false,
            fps: None,
            download: Default::default(),
        });

        assert!(format!("{:#}", result.unwrap_err()).contains("older, different, or unverified"));
        assert_eq!(fs::read(project.join("project.json")).unwrap(), manifest);
        assert!(!project.join(".plastic/import-cache-v1").exists());
        drop(editor);
    }

    #[test]
    fn import_cache_generate_does_not_replace_unowned_output() {
        let temp = crate::TempDir::new().unwrap();
        let root = temp.0.join("import.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Import cache ownership test".into(),
            out: Some(root.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let source = temp.0.join("source.mov");
        fs::write(&source, b"source").unwrap();
        let stamp = source_stamp(&source).unwrap();
        let (mut cache, _lock) = ImportCache::lock(&root, true).unwrap().unwrap();
        let digest = "a".repeat(64);
        let target = cache.dir.join(format!("{digest}-poster.png"));
        fs::write(&target, b"unowned poster").unwrap();

        let result = cache.generate(&digest, "poster", &source, stamp, |path| {
            fs::write(path, b"new poster").map_err(Into::into)
        });

        assert!(result.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"unowned poster");
        assert!(!cache.files.contains_key(&format!("{digest}-poster.png")));
    }

    #[test]
    fn copied_media_survives_error_after_project_commit() {
        let temp = crate::TempDir::new().unwrap();
        let root = temp.0.join("import.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Import rollback test".into(),
            out: Some(root.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let file = root.join("media/copied.png");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"committed media").unwrap();
        crate::add_media_cmd(&root, &file, Some("copied".into()), None, 0.0, 1.0).unwrap();
        let pending = crate::PendingFiles(vec![file.clone()]);

        let result = retain_copy_on_commit::<()>(
            &root,
            &file,
            pending,
            Err(anyhow::anyhow!("simulated post-commit failure")),
        );

        assert!(result.is_err());
        assert_eq!(fs::read(&file).unwrap(), b"committed media");
    }

    #[test]
    fn copied_media_survives_post_commit_error_after_undo_removes_current_reference() {
        let temp = crate::TempDir::new().unwrap();
        let root = temp.0.join("import.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Historical media reference test".into(),
            out: Some(root.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        for revision in 0..21 {
            let mut project = Project::load(&root).unwrap();
            project.media.insert(format!("warmup-{revision}"), plastic_core::model::Media {
                name: format!("warmup-{revision}.png"),
                path: PathBuf::from(format!("warmup-{revision}.png")),
                kind: MediaKind::Image { width: 1, height: 1 },
            });
            plastic_core::history::save_with_history(&project, &root, "warmup").unwrap();
        }
        let revisions = plastic_core::history::load_with_history(&root).unwrap().history;
        assert!(revisions.len() >= 21, "{}", revisions.len());
        let pruned_revision = revisions[revisions.len() - 2].revision.rev;
        let old_sidecar = root.join(format!(".revs/{pruned_revision}.transcript"));
        fs::create_dir(&old_sidecar).unwrap();
        fs::write(old_sidecar.join("block-prune"), b"keep directory nonempty").unwrap();

        let file = root.join("media/historical.png");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"historically referenced media").unwrap();
        let error = crate::add_media_cmd(&root, &file, Some("historical".into()), None, 0.0, 1.0)
            .unwrap_err();
        assert!(plastic_core::history::is_post_commit_error(&error), "{error:#}");
        assert!(Project::load(&root).unwrap().media.contains_key("historical"));

        plastic_core::history::undo(&root, None).unwrap();
        assert!(!Project::load(&root).unwrap().media.contains_key("historical"));
        let pending = crate::PendingFiles(vec![file.clone()]);
        let result = retain_copy_on_commit::<()>(
            &root,
            &file,
            pending,
            Err(error),
        );

        assert!(result.is_err());
        assert_eq!(fs::read(&file).unwrap(), b"historically referenced media");
    }
}
