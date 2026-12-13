//! Stock photos, videos and audio for edits. Pexels (free key: PEXELS_API_KEY or the Keychain item
//! `pexels-api-key`) gives modern photos and vertical video; without a key, Openverse gives
//! CC-licensed and public-domain photos. Openverse also gives CC music and sound effects.
//! Results carry a direct URL for `plastic media add`.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const OPENVERSE: &str = "https://api.openverse.org/v1/images/";
const OPENVERSE_AUDIO: &str = "https://api.openverse.org/v1/audio/";
const PEXELS: &str = "https://api.pexels.com";
const PEXELS_KEYCHAIN: &str = "pexels-api-key";

#[derive(clap::Args)]
pub(crate) struct Args {
    /// What to look for, e.g. "man styling hair mirror".
    query: String,
    /// Frame shape: tall suits 9:16 reels.
    #[arg(long, value_parser = ["tall", "wide", "square"])]
    aspect: Option<String>,
    /// How many results, 1 to 20.
    #[arg(long, default_value_t = 12)]
    limit: usize,
    /// Search stock video clips instead of photos (Pexels key required).
    #[arg(long, conflicts_with = "audio")]
    video: bool,
    /// Search CC-licensed music and sound effects (Openverse: Jamendo, Freesound, ccMixter) instead of photos.
    #[arg(long)]
    audio: bool,
    /// With --audio: only music. Sound effects (mostly Freesound) carry no category, so search them without one.
    #[arg(long, value_parser = ["music"], requires = "audio")]
    category: Option<String>,
    /// Openverse only: also allow licenses that forbid commercial use or edits (NC and ND).
    #[arg(long)]
    any_license: bool,
    /// Write a contact sheet of the results to this PNG, 4 per row in result order (needs ffmpeg).
    #[arg(long)]
    sheet: Option<PathBuf>,
}

fn curl(url: &str, header: Option<&str>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("curl");
    cmd.args(["-q", "-fsSL", "--globoff", "--proto", "=https", "--max-time", "30", "--retry", "2", "-A", "plastic-stock"]);
    if header.is_some() {
        // The key header comes in on stdin so it never shows in a process listing.
        cmd.args(["-H", "@-"]);
    }
    let mut child = cmd.arg("--").arg(url)
        .stdin(if header.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().context("run curl")?;
    if let Some(header) = header {
        child.stdin.take().context("curl stdin")?.write_all(format!("{header}\n").as_bytes())?;
    }
    let out = child.wait_with_output()?;
    ensure!(out.status.success(), "Could not fetch {url}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

fn pexels_key() -> Option<String> {
    let key = std::env::var("PEXELS_API_KEY").ok().or_else(|| {
        let out = Command::new("security").args(["find-generic-password", "-s", PEXELS_KEYCHAIN, "-w"])
            .stdin(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    })?;
    let key = key.trim().to_owned();
    (!key.is_empty() && !key.contains(['\r', '\n'])).then_some(key)
}

fn encode(value: &str) -> String {
    value.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn openverse_url(a: &Args) -> String {
    let mut url = format!("{OPENVERSE}?q={}&page_size={}&mature=false", encode(a.query.trim()), a.limit.clamp(1, 20));
    if let Some(aspect) = &a.aspect {
        url.push_str(&format!("&aspect_ratio={}", encode(aspect)));
    }
    if !a.any_license {
        url.push_str("&license_type=commercial,modification");
    }
    url
}

fn audio_url(a: &Args) -> String {
    let mut url = format!("{OPENVERSE_AUDIO}?q={}&page_size={}&mature=false", encode(a.query.trim()), a.limit.clamp(1, 20));
    if let Some(category) = &a.category {
        url.push_str(&format!("&category={}", encode(category)));
    }
    if !a.any_license {
        url.push_str("&license_type=commercial,modification");
    }
    url
}

fn audio_result(n: usize, r: &Value) -> Value {
    let mut out = openverse_result(n, r);
    out["seconds"] = r["duration"].as_f64().map_or(Value::Null, |ms| json!(ms / 1000.0));
    out["format"] = r["filetype"].clone();
    if let Some(o) = out.as_object_mut() { o.remove("thumbnail"); o.remove("width"); o.remove("height"); }
    out
}

fn pexels_url(a: &Args) -> String {
    let path = if a.video { "/videos/search" } else { "/v1/search" };
    let mut url = format!("{PEXELS}{path}?query={}&per_page={}", encode(a.query.trim()), a.limit.clamp(1, 20));
    if let Some(aspect) = &a.aspect {
        let orientation = match aspect.as_str() { "tall" => "portrait", "wide" => "landscape", _ => "square" };
        url.push_str(&format!("&orientation={orientation}"));
    }
    url
}

fn openverse_result(n: usize, r: &Value) -> Value {
    let creator = r["creator"].as_str().unwrap_or("unknown");
    let license = format!("{} {}", r["license"].as_str().unwrap_or("").to_uppercase(), r["license_version"].as_str().unwrap_or("")).trim().to_owned();
    json!({
        "n": n, "url": r["url"], "thumbnail": r["thumbnail"], "width": r["width"], "height": r["height"],
        "title": r["title"], "source": r["source"], "page": r["foreign_landing_url"], "license": license,
        "credit": format!("\"{}\" by {creator} ({license})", r["title"].as_str().unwrap_or("Untitled")),
    })
}

fn pexels_photo(r: &Value) -> Option<Value> {
    let url = r["src"]["large2x"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| r["src"]["original"].as_str().filter(|s| !s.is_empty()))?;
    let by = r["photographer"].as_str().unwrap_or("unknown");
    Some(json!({
        "url": url, "original": r["src"]["original"], "thumbnail": r["src"]["medium"],
        "width": r["width"], "height": r["height"], "title": r["alt"], "source": "pexels", "page": r["url"],
        "license": "Pexels License", "credit": format!("Photo by {by} on Pexels"),
    }))
}

/// The smallest file at least 1080 px on its short side, else the largest.
fn pexels_video(r: &Value) -> Option<Value> {
    let files: Vec<&Value> = r["video_files"].as_array().into_iter().flatten()
        .filter(|f| f["link"].as_str().is_some_and(|s| !s.is_empty()) && f["file_type"].as_str().is_none_or(|t| t == "video/mp4"))
        .collect();
    let short = |f: &Value| f["width"].as_u64().unwrap_or(0).min(f["height"].as_u64().unwrap_or(0));
    let pick = *files.iter().filter(|f| short(f) >= 1080).min_by_key(|f| short(f))
        .or_else(|| files.iter().max_by_key(|f| short(f)))?;
    let by = r["user"]["name"].as_str().unwrap_or("unknown");
    Some(json!({
        "url": pick["link"], "thumbnail": r["image"], "width": pick["width"],
        "height": pick["height"], "seconds": r["duration"], "source": "pexels", "page": r["url"],
        "license": "Pexels License", "credit": format!("Video by {by} on Pexels"),
    }))
}

fn pexels_results(list: &Value, video: bool) -> Vec<Value> {
    let make: fn(&Value) -> Option<Value> = if video { pexels_video } else { pexels_photo };
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(make)
        .enumerate()
        .map(|(i, mut item)| {
            item["n"] = json!(i + 1);
            item
        })
        .collect()
}

pub(crate) fn run(a: Args) -> Result<Value> {
    ensure!(!a.query.trim().is_empty(), "stock search needs a query");
    ensure!(!(a.video && a.audio), "choose either video or audio, not both");
    ensure!(a.category.is_none() || a.audio, "category is only valid with audio");
    if let Some(aspect) = &a.aspect {
        ensure!(matches!(aspect.as_str(), "tall" | "wide" | "square"), "aspect must be tall, wide, or square");
    }
    if let Some(category) = &a.category {
        ensure!(category == "music", "category must be music");
    }
    let key = if a.audio { None } else { pexels_key() };
    let (provider, results): (&str, Vec<Value>) = match &key {
        None if a.audio => {
            let reply: Value = serde_json::from_slice(&curl(&audio_url(&a), None)?).context("Openverse reply")?;
            ("openverse", reply["results"].as_array().into_iter().flatten().enumerate().map(|(i, r)| audio_result(i + 1, r)).collect())
        }
        Some(key) => {
            let reply: Value = serde_json::from_slice(&curl(&pexels_url(&a), Some(&format!("Authorization: {key}")))?).context("Pexels reply")?;
            let list = if a.video { &reply["videos"] } else { &reply["photos"] };
            ("pexels", pexels_results(list, a.video))
        }
        None if a.video => bail!("Stock video needs a free Pexels key (pexels.com/api): set PEXELS_API_KEY or run \
            security add-generic-password -s {PEXELS_KEYCHAIN} -a $USER -w <key>"),
        None => {
            let reply: Value = serde_json::from_slice(&curl(&openverse_url(&a), None)?).context("Openverse reply")?;
            ("openverse", reply["results"].as_array().into_iter().flatten().enumerate().map(|(i, r)| openverse_result(i + 1, r)).collect())
        }
    };
    let mut report = json!({
        "query": a.query, "provider": provider, "results": results,
        "hint": "Add one with `plastic media add <project> <url>` (MCP download_media). Keep the credit for the description or end card.",
    });
    if key.is_none() && !a.audio {
        report["note"] = json!("Openverse results are CC-licensed archive photos. A free Pexels key adds modern stock photos and vertical video.");
    }
    if let Some(sheet) = a.sheet.as_ref().filter(|_| !a.audio) && !results.is_empty() {
        match contact_sheet(&results, sheet) {
            Ok(()) => {
                report["sheet"] = json!(sheet);
                report["sheet_order"] = json!("4 per row, left to right then top to bottom, in result order n = 1, 2, 3...");
            }
            Err(error) => report["sheet_error"] = json!(format!("{error:#}")),
        }
    }
    Ok(report)
}

fn is_raster_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || (bytes.len() >= 14 && bytes.starts_with(b"BM"))
        || bytes.starts_with(b"II*\0")
        || bytes.starts_with(b"MM\0*")
}

fn probe_tile(path: &Path) -> (bool, bool) {
    let Ok(bytes) = std::fs::read(path) else { return (false, false) };
    if !is_raster_image(&bytes) {
        return (false, false);
    }
    match Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => (out.status.success(), out.stderr.is_empty()),
        Err(_) => (false, false),
    }
}

fn run_contact_sheet(tiles: &[Option<PathBuf>], staged: &Path) -> Result<Output> {
    let cols = 4.min(tiles.len());
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-y"]);
    for tile in tiles {
        if let Some(path) = tile {
            cmd.arg("-i").arg(path);
        } else {
            cmd.args(["-f", "lavfi", "-i", "color=c=0x404040:s=300x400:d=1"]);
        }
    }
    let mut graph = String::new();
    for i in 0..tiles.len() {
        graph.push_str(&format!(
            "[{i}:v]scale=296:396:force_original_aspect_ratio=decrease,pad=300:400:(ow-iw)/2:(oh-ih)/2:color=0x202020,format=rgb24,setsar=1[t{i}];"
        ));
    }
    if tiles.len() == 1 {
        graph.push_str("[t0]null[out]");
    } else {
        let inputs: String = (0..tiles.len()).map(|i| format!("[t{i}]")).collect();
        let layout: Vec<String> = (0..tiles.len()).map(|i| format!("{}_{}", (i % cols) * 300, (i / cols) * 400)).collect();
        graph.push_str(&format!("{inputs}xstack=inputs={}:layout={}:fill=0x202020[out]", tiles.len(), layout.join("|")));
    }
    cmd.args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1", "-update", "1"])
        .arg(staged)
        .stdin(Stdio::null())
        .output()
        .context("run ffmpeg for the stock contact sheet")
}

fn build_contact_sheet(tiles: &[Option<PathBuf>], out: &Path) -> Result<()> {
    ensure!(!tiles.is_empty(), "contact sheet needs at least one tile");
    let parent = match out.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(dir) => {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
            dir
        }
        None => Path::new("."),
    };
    let stage = crate::TempDir::new_in(parent)?;
    let staged = stage.0.join("sheet.png");
    let mut output = run_contact_sheet(tiles, &staged)?;
    if !(output.status.success() && staged.is_file()) && tiles.iter().any(Option::is_some) {
        let probed: Vec<Option<(PathBuf, bool, bool)>> = tiles.iter().map(|tile| {
            tile.as_ref().map(|p| {
                let (ok, clean) = probe_tile(p);
                (p.clone(), ok, clean)
            })
        }).collect();
        let retry: Vec<Option<PathBuf>> = probed.iter()
            .map(|p| p.as_ref().filter(|t| t.1).map(|t| t.0.clone()))
            .collect();
        if retry.as_slice() != tiles {
            let _ = std::fs::remove_file(&staged);
            output = run_contact_sheet(&retry, &staged)?;
        }
        if !(output.status.success() && staged.is_file()) {
            let strict: Vec<Option<PathBuf>> = probed.iter()
                .map(|p| p.as_ref().filter(|t| t.1 && t.2).map(|t| t.0.clone()))
                .collect();
            if strict != retry {
                let _ = std::fs::remove_file(&staged);
                output = run_contact_sheet(&strict, &staged)?;
            }
        }
    }
    if !(output.status.success() && staged.is_file()) {
        let err = String::from_utf8_lossy(&output.stderr);
        let err = err.trim();
        if err.is_empty() {
            bail!("ffmpeg could not build the contact sheet");
        }
        bail!("ffmpeg could not build the contact sheet: {err}");
    }
    std::fs::rename(&staged, out).with_context(|| format!("write {}", out.display()))?;
    Ok(())
}

/// Thumbnails tiled 4 across in result order; a dead thumbnail becomes a grey tile.
fn contact_sheet(results: &[Value], out: &Path) -> Result<()> {
    let dir = crate::TempDir::new()?;
    let mut tiles = Vec::with_capacity(results.len());
    for (i, r) in results.iter().enumerate() {
        let file = dir.0.join(format!("{i:03}.img"));
        let fetched = r["thumbnail"].as_str().or(r["url"].as_str())
            .and_then(|url| curl(url, None).ok())
            .filter(|bytes| is_raster_image(bytes))
            .is_some_and(|bytes| std::fs::write(&file, bytes).is_ok());
        tiles.push(fetched.then_some(file));
    }
    build_contact_sheet(&tiles, out)
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("search_stock_images",
        "Search stock photos, with video true stock video clips, or with audio CC-licensed music and sound effects (Openverse: Jamendo, Freesound). Photos and video use Pexels when a key is set (modern photos and vertical video), else Openverse (CC-licensed photos). Returns direct URLs, license and credit, plus a contact sheet to pick from (4 per row, in result order). Add a pick with download_media.",
        json!({
            "query": { "type": "string", "description": "What to look for, e.g. man styling hair in mirror" },
            "aspect": { "type": "string", "enum": ["tall", "wide", "square"], "description": "tall suits 9:16 reels" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Default 12" },
            "video": { "type": "boolean", "description": "Search stock video clips (needs a Pexels key)" },
            "audio": { "type": "boolean", "description": "Search music and sound effects instead; results give seconds and a credit" },
            "category": { "type": "string", "enum": ["music"], "description": "With audio: only music. Search sound effects such as whoosh without a category." },
            "anyLicense": { "type": "boolean", "description": "Openverse only: also allow non-commercial and no-derivatives licenses" }
        }), &["query"], None)
}

fn opt_string(args: &Value, key: &str) -> Result<Option<String>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => bail!("{key} must be a string"),
    }
}

fn opt_bool(args: &Value, key: &str) -> Result<bool> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        _ => bail!("{key} must be a boolean"),
    }
}

fn opt_limit(args: &Value) -> Result<usize> {
    match args.get("limit") {
        None | Some(Value::Null) => Ok(12),
        Some(v) => match v.as_u64() {
            Some(n @ 1..=20) => Ok(n as usize),
            _ => bail!("limit must be an integer from 1 to 20"),
        },
    }
}

fn mcp_reply(mut report: Value, sheet: &Path) -> Result<Vec<Value>> {
    if let Some(obj) = report.as_object_mut() {
        obj.remove("sheet");
    }
    let mut out = crate::mcp::text(&report);
    if sheet.is_file() {
        out.push(crate::mcp_tools::image(sheet)?);
    }
    Ok(out)
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let query = args.get("query").and_then(Value::as_str).context("query is required")?.to_owned();
    let aspect = opt_string(args, "aspect")?;
    let limit = opt_limit(args)?;
    let video = opt_bool(args, "video")?;
    let audio = opt_bool(args, "audio")?;
    let category = opt_string(args, "category")?;
    let any_license = opt_bool(args, "anyLicense")?;
    let scratch = crate::TempDir::new()?;
    let sheet = scratch.0.join("stock.png");
    let report = run(Args {
        query,
        aspect,
        limit,
        video,
        audio,
        category,
        any_license,
        sheet: Some(sheet.clone()),
    })?;
    mcp_reply(report, &sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(video: bool) -> Args {
        Args { query: "hair clay jar".into(), aspect: Some("tall".into()), limit: 50, video, audio: false, category: None, any_license: false, sheet: None }
    }

    #[test]
    fn builds_searches_for_both_providers() {
        assert_eq!(openverse_url(&args(false)), format!("{OPENVERSE}?q=hair%20clay%20jar&page_size=20&mature=false&aspect_ratio=tall&license_type=commercial,modification"));
        let audio = Args { query: "lofi".into(), audio: true, category: Some("music".into()), limit: 5, ..args(false) };
        assert_eq!(audio_url(&audio), format!("{OPENVERSE_AUDIO}?q=lofi&page_size=5&mature=false&category=music&license_type=commercial,modification"));
        assert_eq!(audio_result(1, &json!({"duration": 2344, "filetype": "mp3", "title": "Whoosh", "creator": "Ann", "license": "by", "license_version": "4.0"}))["seconds"], 2.344);
        assert_eq!(pexels_url(&args(true)), format!("{PEXELS}/videos/search?query=hair%20clay%20jar&per_page=20&orientation=portrait"));
    }

    #[test]
    fn openverse_urls_encode_aspect_and_category() {
        let injected_aspect = Args { aspect: Some("tall&mature=true".into()), ..args(false) };
        assert!(openverse_url(&injected_aspect).contains("aspect_ratio=tall%26mature%3Dtrue"));
        let injected_category = Args { audio: true, category: Some("music&mature=true".into()), ..args(false) };
        assert!(audio_url(&injected_category).contains("category=music%26mature%3Dtrue"));
    }

    #[test]
    fn credits_results_and_picks_a_1080_video_file() {
        let r = openverse_result(3, &json!({"url": "https://x/y.jpg", "title": "Jar", "creator": "Ann", "license": "by", "license_version": "2.0"}));
        assert_eq!(r["credit"], "\"Jar\" by Ann (BY 2.0)");
        let v = pexels_video(&json!({"user": {"name": "Bo"}, "duration": 9, "video_files": [
            {"link": "https://v/4k.mp4", "width": 2160, "height": 3840, "file_type": "video/mp4"},
            {"link": "https://v/hd.mp4", "width": 1080, "height": 1920, "file_type": "video/mp4"},
            {"link": "https://v/sd.mp4", "width": 540, "height": 960, "file_type": "video/mp4"}]})).unwrap();
        assert_eq!(v["url"], "https://v/hd.mp4");
        assert_eq!(v["credit"], "Video by Bo on Pexels");
    }

    #[test]
    fn mcp_call_validates_arguments_before_network() {
        let cases = [
            (json!({"query": "jar", "aspect": "portrait"}), "aspect must be"),
            (json!({"query": "jar", "aspect": "tall&mature=true"}), "aspect must be"),
            (json!({"query": "jar", "video": true, "audio": true}), "choose either video or audio"),
            (json!({"query": "jar", "category": "music"}), "category is only valid with audio"),
            (json!({"query": "jar", "audio": true, "category": "sfx"}), "category must be music"),
            (json!({"query": "jar", "limit": 0}), "limit must be"),
            (json!({"query": "jar", "limit": 21}), "limit must be"),
            (json!({"query": "jar", "limit": "5"}), "limit must be"),
            (json!({"query": "jar", "video": "true"}), "video must be a boolean"),
            (json!({"query": "jar", "audio": "false"}), "audio must be a boolean"),
            (json!({"query": "jar", "aspect": 123}), "aspect must be a string"),
            (json!({"query": "jar", "category": true}), "category must be a string"),
            (json!({"query": "jar", "anyLicense": "yes"}), "anyLicense must be a boolean"),
        ];
        for (case, expected) in cases {
            let err = mcp_call(&case).unwrap_err().to_string();
            assert!(err.contains(expected), "expected {expected:?} for {case}, got {err:?}");
        }
    }

    #[test]
    fn pexels_filters_undownloadable_entries_with_contiguous_numbers() {
        assert!(pexels_video(&json!({"user": {"name": "A"}, "video_files": []})).is_none());
        assert!(pexels_video(&json!({"user": {"name": "A"}, "video_files": [
            {"link": "https://v/playlist.m3u8", "width": 1080, "height": 1920, "file_type": "application/x-mpegURL"}
        ]})).is_none());
        let videos = pexels_results(&json!([
            {"user": {"name": "Skip1"}, "video_files": []},
            {"user": {"name": "First"}, "duration": 5, "video_files": [
                {"link": "https://v/1.mp4", "width": 1080, "height": 1920, "file_type": "video/mp4"}
            ]},
            {"user": {"name": "Skip2"}, "video_files": [
                {"link": "https://v/hls.m3u8", "width": 1080, "height": 1920, "file_type": "application/x-mpegURL"}
            ]},
            {"user": {"name": "Second"}, "duration": 8, "video_files": [
                {"link": "https://v/2.mp4", "width": 720, "height": 1280, "file_type": "video/mp4"}
            ]},
        ]), true);
        assert_eq!(videos.len(), 2);
        assert_eq!(videos[0]["n"], 1);
        assert_eq!(videos[0]["url"], "https://v/1.mp4");
        assert_eq!(videos[1]["n"], 2);
        assert_eq!(videos[1]["url"], "https://v/2.mp4");

        assert!(pexels_photo(&json!({"photographer": "A", "src": {"medium": "https://p/m.jpg"}})).is_none());
        let photos = pexels_results(&json!([
            {"photographer": "Skip", "src": {"large2x": "", "original": null}},
            {"photographer": "Fallback", "src": {"original": "https://p/orig.jpg"}},
            {"photographer": "Primary", "src": {"large2x": "https://p/2x.jpg", "original": "https://p/o2.jpg"}},
        ]), false);
        assert_eq!(photos.len(), 2);
        assert_eq!(photos[0]["n"], 1);
        assert_eq!(photos[0]["url"], "https://p/orig.jpg");
        assert_eq!(photos[1]["n"], 2);
        assert_eq!(photos[1]["url"], "https://p/2x.jpg");
    }

    #[test]
    fn is_raster_image_accepts_raster_and_rejects_html_and_svg() {
        let temp = crate::TempDir::new().unwrap();
        let png = temp.0.join("tiny.png");
        crate::write_png(&png, 2, 2, &[255u8; 2 * 2 * 4]).unwrap();
        assert!(is_raster_image(&std::fs::read(&png).unwrap()));
        assert!(is_raster_image(b"\xFF\xD8\xFF\xE0jpeg"));
        assert!(is_raster_image(b"GIF89adata"));
        assert!(is_raster_image(b"RIFF1234WEBPdata"));
        assert!(is_raster_image(b"BM0123456789abcd"));
        assert!(is_raster_image(b"II*\0data"));
        assert!(is_raster_image(b"MM\0*data"));

        let html = format!("<html><body><h1>502 Bad Gateway</h1>{}</body></html>", "x".repeat(120));
        assert!(html.len() > 100);
        assert!(!is_raster_image(html.as_bytes()));

        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>", "<rect width=\"10\" height=\"10\"/>".repeat(6));
        assert!(svg.len() > 100);
        assert!(!is_raster_image(svg.as_bytes()));
    }

    #[test]
    fn build_contact_sheet_creates_nested_dirs_and_recovers_from_bad_tiles() {
        let temp = crate::TempDir::new().unwrap();
        let valid = temp.0.join("valid.png");
        crate::write_png(&valid, 4, 4, &[200u8; 4 * 4 * 4]).unwrap();
        let valid_bytes = std::fs::read(&valid).unwrap();

        let html = temp.0.join("error.img");
        std::fs::write(&html, format!("<html><body>502 Bad Gateway {}</body></html>", "x".repeat(120))).unwrap();

        let corrupt = temp.0.join("corrupt.png");
        std::fs::write(&corrupt, &valid_bytes[..20]).unwrap();

        let out = temp.0.join("nested/dir/sheet.png");
        build_contact_sheet(&[Some(valid), Some(html), Some(corrupt), None], &out).unwrap();
        let sheet_bytes = std::fs::read(&out).unwrap();
        assert!(sheet_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn mcp_reply_strips_sheet_path_and_keeps_image() {
        let temp = crate::TempDir::new().unwrap();
        let sheet = temp.0.join("stock.png");
        crate::write_png(&sheet, 4, 4, &[180u8; 4 * 4 * 4]).unwrap();
        let reply = mcp_reply(
            json!({"query": "jar", "sheet": &sheet, "sheet_order": "4 per row"}),
            &sheet,
        ).unwrap();
        assert_eq!(reply.len(), 2);
        let parsed: Value = serde_json::from_str(reply[0]["text"].as_str().unwrap()).unwrap();
        assert!(parsed.get("sheet").is_none());
        assert_eq!(parsed["sheet_order"], "4 per row");
        assert_eq!(reply[1]["type"], "image");
    }
}
