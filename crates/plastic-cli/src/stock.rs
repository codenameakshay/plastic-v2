//! Stock photos, videos and audio for edits. Pexels (free key: PEXELS_API_KEY or the Keychain item
//! `pexels-api-key`) gives modern photos and vertical video; without a key, Openverse gives
//! CC-licensed and public-domain photos. Openverse also gives CC music and sound effects.
//! Results carry a direct URL for `plastic media add`.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
        url.push_str(&format!("&aspect_ratio={aspect}"));
    }
    if !a.any_license {
        url.push_str("&license_type=commercial,modification");
    }
    url
}

fn audio_url(a: &Args) -> String {
    let mut url = format!("{OPENVERSE_AUDIO}?q={}&page_size={}&mature=false", encode(a.query.trim()), a.limit.clamp(1, 20));
    if let Some(category) = &a.category {
        url.push_str(&format!("&category={category}"));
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
    out.as_object_mut().map(|o| { o.remove("thumbnail"); o.remove("width"); o.remove("height"); });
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

fn pexels_photo(n: usize, r: &Value) -> Value {
    let by = r["photographer"].as_str().unwrap_or("unknown");
    json!({
        "n": n, "url": r["src"]["large2x"], "original": r["src"]["original"], "thumbnail": r["src"]["medium"],
        "width": r["width"], "height": r["height"], "title": r["alt"], "source": "pexels", "page": r["url"],
        "license": "Pexels License", "credit": format!("Photo by {by} on Pexels"),
    })
}

/// The smallest file at least 1080 px on its short side, else the largest.
fn pexels_video(n: usize, r: &Value) -> Value {
    let files: Vec<&Value> = r["video_files"].as_array().into_iter().flatten()
        .filter(|f| f["link"].is_string() && f["file_type"].as_str().is_none_or(|t| t == "video/mp4")).collect();
    let short = |f: &Value| f["width"].as_u64().unwrap_or(0).min(f["height"].as_u64().unwrap_or(0));
    let pick = files.iter().filter(|f| short(f) >= 1080).min_by_key(|f| short(f))
        .or_else(|| files.iter().max_by_key(|f| short(f)));
    let by = r["user"]["name"].as_str().unwrap_or("unknown");
    json!({
        "n": n, "url": pick.map(|f| f["link"].clone()), "thumbnail": r["image"], "width": pick.map(|f| f["width"].clone()),
        "height": pick.map(|f| f["height"].clone()), "seconds": r["duration"], "source": "pexels", "page": r["url"],
        "license": "Pexels License", "credit": format!("Video by {by} on Pexels"),
    })
}

pub(crate) fn run(a: Args) -> Result<Value> {
    ensure!(!a.query.trim().is_empty(), "stock search needs a query");
    let key = if a.audio { None } else { pexels_key() };
    let (provider, results): (&str, Vec<Value>) = match &key {
        None if a.audio => {
            let reply: Value = serde_json::from_slice(&curl(&audio_url(&a), None)?).context("Openverse reply")?;
            ("openverse", reply["results"].as_array().into_iter().flatten().enumerate().map(|(i, r)| audio_result(i + 1, r)).collect())
        }
        Some(key) => {
            let reply: Value = serde_json::from_slice(&curl(&pexels_url(&a), Some(&format!("Authorization: {key}")))?).context("Pexels reply")?;
            let list = if a.video { &reply["videos"] } else { &reply["photos"] };
            let make = if a.video { pexels_video } else { pexels_photo };
            ("pexels", list.as_array().into_iter().flatten().enumerate().map(|(i, r)| make(i + 1, r)).collect())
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
    if let Some(sheet) = a.sheet.as_ref().filter(|_| !a.audio) {
        if !results.is_empty() {
            match contact_sheet(&results, sheet) {
                Ok(()) => {
                    report["sheet"] = json!(sheet);
                    report["sheet_order"] = json!("4 per row, left to right then top to bottom, in result order n = 1, 2, 3...");
                }
                Err(error) => report["sheet_error"] = json!(format!("{error:#}")),
            }
        }
    }
    Ok(report)
}

/// Thumbnails tiled 4 across in result order; a dead thumbnail becomes a grey tile.
fn contact_sheet(results: &[Value], out: &Path) -> Result<()> {
    let dir = crate::TempDir::new()?;
    let cols = 4.min(results.len());
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-y"]);
    for r in results {
        let file = dir.0.join(format!("{:03}.img", r["n"].as_u64().unwrap_or(0)));
        let fetched = r["thumbnail"].as_str().or(r["url"].as_str())
            .and_then(|url| curl(url, None).ok())
            .filter(|bytes| bytes.len() > 100)
            .map(|bytes| std::fs::write(&file, bytes).is_ok())
            .unwrap_or(false);
        if fetched {
            cmd.arg("-i").arg(&file);
        } else {
            cmd.args(["-f", "lavfi", "-i", "color=c=0x404040:s=300x400:d=1"]);
        }
    }
    let mut graph = String::new();
    for i in 0..results.len() {
        graph.push_str(&format!(
            "[{i}:v]scale=296:396:force_original_aspect_ratio=decrease,pad=300:400:(ow-iw)/2:(oh-ih)/2:color=0x202020,format=rgb24,setsar=1[t{i}];"
        ));
    }
    if results.len() == 1 {
        graph.push_str("[t0]null[out]");
    } else {
        let tiles: String = (0..results.len()).map(|i| format!("[t{i}]")).collect();
        let layout: Vec<String> = (0..results.len()).map(|i| format!("{}_{}", (i % cols) * 300, (i / cols) * 400)).collect();
        graph.push_str(&format!("{tiles}xstack=inputs={}:layout={}:fill=0x202020[out]", results.len(), layout.join("|")));
    }
    let status = cmd.args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1"]).arg(out)
        .stdin(Stdio::null()).status().context("run ffmpeg for the stock contact sheet")?;
    ensure!(status.success() && out.is_file(), "ffmpeg could not build the contact sheet");
    Ok(())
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

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let scratch = crate::TempDir::new()?;
    let sheet = scratch.0.join("stock.png");
    let report = run(Args {
        query: args["query"].as_str().context("query is required")?.to_owned(),
        aspect: args["aspect"].as_str().map(str::to_owned),
        limit: args["limit"].as_u64().map_or(12, |n| n as usize),
        video: args["video"].as_bool().unwrap_or(false),
        audio: args["audio"].as_bool().unwrap_or(false),
        category: args["category"].as_str().map(str::to_owned),
        any_license: args["anyLicense"].as_bool().unwrap_or(false),
        sheet: Some(sheet.clone()),
    })?;
    let mut out = crate::mcp::text(&report);
    if sheet.is_file() {
        out.push(crate::mcp_tools::image(&sheet)?);
    }
    Ok(out)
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
    fn credits_results_and_picks_a_1080_video_file() {
        let r = openverse_result(3, &json!({"url": "https://x/y.jpg", "title": "Jar", "creator": "Ann", "license": "by", "license_version": "2.0"}));
        assert_eq!(r["credit"], "\"Jar\" by Ann (BY 2.0)");
        let v = pexels_video(1, &json!({"user": {"name": "Bo"}, "duration": 9, "video_files": [
            {"link": "https://v/4k.mp4", "width": 2160, "height": 3840, "file_type": "video/mp4"},
            {"link": "https://v/hd.mp4", "width": 1080, "height": 1920, "file_type": "video/mp4"},
            {"link": "https://v/sd.mp4", "width": 540, "height": 960, "file_type": "video/mp4"}]}));
        assert_eq!(v["url"], "https://v/hd.mp4");
        assert_eq!(v["credit"], "Video by Bo on Pexels");
    }
}
