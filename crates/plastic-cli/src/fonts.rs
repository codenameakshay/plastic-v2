//! Google Fonts: `plastic fonts search` (with a specimen sheet) and `plastic fonts install`, and the
//! `search_fonts` and `install_font` MCP tools. Metadata comes from the public, keyless Google Fonts
//! JSON; files come from the Google Fonts CSS API, which hands a non-browser client plain TTF links.
//! Fonts are installed into the macOS user font folder, so Chromium (code graphics), cosmic-text
//! (native `<text>`) and every other app can see them.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

const METADATA: &str = "https://fonts.google.com/metadata/fonts";
const CSS: &str = "https://fonts.googleapis.com/css2";
/// Every font file the CSS names must live here; the CSS is untrusted input.
const FILE_HOST: &str = "https://fonts.gstatic.com/";
const PREFIX: &str = "plastic-";
const CATEGORIES: [&str; 5] = ["sans-serif", "serif", "display", "handwriting", "monospace"];
const METADATA_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const MAX_LIMIT: usize = 60;
const MAX_CONCURRENT_DOWNLOADS: usize = 8;
const SPECIMEN: &str = include_str!("../../../tools/fonts/specimen.mjs");

#[derive(clap::Subcommand)]
pub(crate) enum Cmd {
    /// Search Google Fonts by name or category, optionally with one specimen image of the results.
    Search(SearchArgs),
    /// Download a family from Google Fonts and install it for this user (~/Library/Fonts).
    Install(InstallArgs),
}

#[derive(clap::Args)]
pub(crate) struct SearchArgs {
    /// Part of a family name, e.g. "poppins". Without one, lists the most popular fonts in the category.
    query: Option<String>,
    #[arg(long, value_parser = CATEGORIES)]
    category: Option<String>,
    /// How many results, 1 to 60.
    #[arg(long, default_value_t = 20)]
    limit: usize,
    /// Write one specimen PNG, a row per result in result order, black on white.
    #[arg(long)]
    sheet: Option<PathBuf>,
    /// Sample text for the specimen rows; the family name by default.
    #[arg(long)]
    text: Option<String>,
}

#[derive(clap::Args)]
pub(crate) struct InstallArgs {
    /// The family name, e.g. "Poppins" or "Playfair Display".
    family: String,
    /// Comma-separated styles, e.g. 400,700,400italic. Default: every style the family has.
    #[arg(long, value_delimiter = ',')]
    styles: Vec<String>,
}

pub(crate) fn run(cmd: Cmd) -> Result<Value> {
    match cmd {
        Cmd::Search(args) => search(&args),
        Cmd::Install(args) => install(&args.family, &args.styles),
    }
}

/// One face: a weight and whether it is italic. Field order gives the CSS API's required order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Style {
    italic: bool,
    weight: u16,
}

impl Style {
    /// "400", "700i", "700italic", "regular" and "italic".
    fn parse(text: &str) -> Result<Style> {
        let t = text.trim().to_ascii_lowercase();
        let (digits, italic) = match t.strip_suffix("italic").or_else(|| t.strip_suffix('i')) {
            Some(rest) => (rest, true),
            None => (t.as_str(), false),
        };
        let weight = match digits {
            "" | "regular" => 400,
            d => d.parse::<u16>().ok().filter(|w| (1..=1000).contains(w))
                .with_context(|| format!("{text:?} is not a style; use a weight like 400 or 700, with i or italic for italics"))?,
        };
        Ok(Style { italic, weight })
    }

    fn key(self) -> String {
        format!("{}{}", self.weight, if self.italic { "italic" } else { "" })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Family {
    name: String,
    /// sans-serif, serif, display, handwriting or monospace.
    category: String,
    styles: Vec<Style>,
    /// Google's popularity rank, 1 is the most used.
    rank: u64,
}

/// Google's metadata JSON, which may start with a `)]}'` guard line.
fn parse_metadata(body: &str) -> Result<Vec<Family>> {
    let body = body.trim_start();
    let body = body.strip_prefix(")]}'").unwrap_or(body);
    let root: Value = serde_json::from_str(body).context("read the Google Fonts metadata")?;
    let list = root["familyMetadataList"].as_array().context("Google Fonts metadata has no familyMetadataList")?;
    let mut families: Vec<Family> = list.iter().filter_map(|f| {
        let name = f["family"].as_str()?.to_owned();
        if f["isOpenSource"].as_bool() == Some(false) {
            return None;
        }
        let mut styles: Vec<Style> = f["fonts"].as_object()?.keys().filter_map(|k| Style::parse(k).ok()).collect();
        styles.sort();
        styles.dedup();
        let category = f["category"].as_str().unwrap_or("").to_ascii_lowercase().replace(' ', "-");
        let rank = f["popularity"].as_u64().or_else(|| f["defaultSort"].as_u64()).unwrap_or(u64::MAX);
        (!styles.is_empty()).then_some(Family { name, category, styles, rank })
    }).collect();
    families.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.name.cmp(&b.name)));
    ensure!(!families.is_empty(), "the Google Fonts metadata lists no families");
    Ok(families)
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// Name contains the query (ignoring case and spaces) and the category matches; most popular first.
fn filter<'a>(families: &'a [Family], query: Option<&str>, category: Option<&str>, limit: usize) -> Vec<&'a Family> {
    let query = query.map(squash).filter(|q| !q.is_empty());
    families.iter()
        .filter(|f| category.is_none_or(|c| f.category == c))
        .filter(|f| query.as_ref().is_none_or(|q| squash(&f.name).contains(q.as_str())))
        .take(limit)
        .collect()
}

/// Regular if the family has it, else the nearest upright weight, else the nearest italic.
fn specimen_style(styles: &[Style]) -> Style {
    let near = |italic: bool| styles.iter().filter(|s| s.italic == italic).min_by_key(|s| s.weight.abs_diff(400)).copied();
    near(false).or_else(|| near(true)).unwrap_or(Style { italic: false, weight: 400 })
}

fn encode_family(name: &str) -> String {
    name.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        b' ' => "+".to_owned(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn css_url(family: &str, styles: &[Style]) -> String {
    let mut styles = styles.to_vec();
    styles.sort();
    styles.dedup();
    let axes = if styles.iter().any(|s| s.italic) {
        let tuples: Vec<_> = styles.iter().map(|s| format!("{},{}", u8::from(s.italic), s.weight)).collect();
        format!("ital,wght@{}", tuples.join(";"))
    } else {
        let weights: Vec<_> = styles.iter().map(|s| s.weight.to_string()).collect();
        format!("wght@{}", weights.join(";"))
    };
    format!("{CSS}?family={}:{axes}", encode_family(family))
}

/// The CSS API answers a non-browser client with one `@font-face` per requested style and a TTF link.
fn parse_css(css: &str) -> BTreeMap<Style, String> {
    let mut found = BTreeMap::new();
    for block in css.split("@font-face").skip(1) {
        let block = block.split('}').next().unwrap_or("");
        let value = |name: &str| {
            let rest = block.split_once(&format!("{name}:"))?.1;
            Some(rest.split(';').next()?.trim())
        };
        let italic = value("font-style").is_some_and(|s| s == "italic" || s == "oblique");
        let weight = value("font-weight").and_then(|w| w.split_whitespace().next()?.parse::<u16>().ok()).unwrap_or(400);
        let url = block.split_once("url(").and_then(|(_, rest)| rest.split_once(')'))
            .map(|(url, _)| url.trim().trim_matches(['"', '\'']));
        if let Some(url) = url.filter(|u| u.starts_with(FILE_HOST) && !u.chars().any(|c| c.is_whitespace() || c.is_control())) {
            found.entry(Style { italic, weight }).or_insert_with(|| url.to_owned());
        }
    }
    found
}

fn curl(url: &str) -> Result<Vec<u8>> {
    let out = Command::new("curl")
        .args(["-q", "-fsSL", "--globoff", "--proto", "=https", "--proto-redir", "=https", "--max-time", "60", "--retry", "2", "-A", "plastic-fonts", "--"])
        .arg(url).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .output().context("run curl")?;
    ensure!(out.status.success(), "Could not fetch {url}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).context("HOME is required to find the font folders")
}

fn cache_dir() -> Result<PathBuf> {
    Ok(home()?.join("Library/Caches/plastic/fonts"))
}

fn user_fonts_dir() -> Result<PathBuf> {
    Ok(home()?.join("Library/Fonts"))
}

/// The family list, cached for a day. A stale copy beats no copy when the network is down.
fn families() -> Result<Vec<Family>> {
    let file = cache_dir()?.join("metadata.json");
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok());
    if age.is_some_and(|a| a < METADATA_MAX_AGE)
        && let Ok(list) = std::fs::read_to_string(&file).map_err(anyhow::Error::from).and_then(|t| parse_metadata(&t))
    {
        return Ok(list);
    }
    match curl(METADATA).and_then(|bytes| {
        let text = String::from_utf8(bytes).context("Google Fonts metadata is not UTF-8")?;
        let list = parse_metadata(&text)?;
        Ok((text, list))
    }) {
        Ok((text, list)) => {
            write_atomic(&file, text.as_bytes(), "json")?;
            Ok(list)
        }
        Err(error) => match std::fs::read_to_string(&file).map_err(anyhow::Error::from).and_then(|t| parse_metadata(&t)) {
            Ok(list) => Ok(list),
            Err(_) => Err(error),
        },
    }
}

fn find_family<'a>(families: &'a [Family], name: &str) -> Result<&'a Family> {
    let wanted = squash(name);
    if let Some(family) = families.iter().find(|f| squash(&f.name) == wanted) {
        return Ok(family);
    }
    let near: Vec<_> = filter(families, Some(name), None, 5).iter().map(|f| f.name.as_str()).collect();
    if near.is_empty() {
        bail!("No Google Fonts family named {name:?}. Find names with `plastic fonts search <part of the name>`.")
    }
    bail!("No Google Fonts family named {name:?}. Did you mean: {}?", near.join(", "))
}

fn looks_like_font(bytes: &[u8]) -> bool {
    bytes.len() > 1000 && matches!(&bytes[..4], [0, 1, 0, 0] | b"true" | b"OTTO" | b"ttcf")
}

fn is_valid_cached_font(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|bytes| looks_like_font(&bytes))
}

fn unique_part(dest: &Path, ext: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stem = dest.file_stem().map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned());
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dest.with_file_name(format!("{stem}.part-{}-{n}.{ext}", std::process::id()))
}

fn write_atomic(dest: &Path, bytes: &[u8], ext: &str) -> Result<()> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = unique_part(dest, ext);
    let written = std::fs::write(&part, bytes)
        .with_context(|| format!("write {}", part.display()))
        .and_then(|()| std::fs::rename(&part, dest).with_context(|| format!("write {}", dest.display())));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

fn run_bounded<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Result<R> + Sync) -> Vec<Result<R>> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    if items.is_empty() {
        return Vec::new();
    }
    let workers = items.len().min(MAX_CONCURRENT_DOWNLOADS);
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Result<R>>>> = (0..items.len()).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|_| scope.spawn(|| loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= items.len() { break; }
            let value = work(&items[i]);
            *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(value);
        })).collect();
        for handle in handles {
            let _ = handle.join();
        }
    });
    slots.into_iter().map(|slot| {
        slot.into_inner().unwrap_or_else(|e| e.into_inner())
            .unwrap_or_else(|| Err(anyhow::anyhow!("download thread panicked")))
    }).collect()
}

/// Downloads the files with bounded concurrency. Each lands as a unique `.part` file and is renamed when valid.
fn download_all(jobs: &[(String, PathBuf)]) -> Vec<Result<()>> {
    run_bounded(jobs, |(url, dest)| {
        let bytes = curl(url)?;
        ensure!(looks_like_font(&bytes), "{url} did not return a font file");
        write_atomic(dest, &bytes, "ttf")
    })
}

/// Resolves each wanted style of one family to a TTF link with a single CSS request.
fn style_urls(family: &str, wanted: &[Style]) -> Result<BTreeMap<Style, String>> {
    let css = curl(&css_url(family, wanted))?;
    let found = parse_css(&String::from_utf8_lossy(&css));
    for style in wanted {
        ensure!(found.contains_key(style), "Google Fonts returned no file for {family} {}", style.key());
    }
    Ok(found)
}

fn search(args: &SearchArgs) -> Result<Value> {
    ensure!((1..=MAX_LIMIT).contains(&args.limit), "--limit must be 1 to {MAX_LIMIT}");
    if let Some(category) = args.category.as_deref() {
        ensure!(CATEGORIES.contains(&category), "unknown category {category:?}; choose {}", CATEGORIES.join(", "));
    }
    let all = families()?;
    let matches = filter(&all, args.query.as_deref(), args.category.as_deref(), args.limit);
    let total = filter(&all, args.query.as_deref(), args.category.as_deref(), usize::MAX).len();
    let results: Vec<Value> = matches.iter().enumerate().map(|(i, f)| {
        let weights: Vec<u16> = { let mut w: Vec<_> = f.styles.iter().filter(|s| !s.italic).map(|s| s.weight).collect(); w.dedup(); w };
        json!({
            "n": i + 1, "family": f.name, "category": f.category,
            "styles": f.styles.iter().map(|s| s.key()).collect::<Vec<_>>(),
            "weights": weights, "italic": f.styles.iter().any(|s| s.italic), "popularity_rank": f.rank,
        })
    }).collect();
    let mut report = json!({
        "query": args.query, "category": args.category, "matches": total, "results": results,
        "hint": "Install one with `plastic fonts install <family> --styles 400,700` (MCP install_font), then use its name as fontFamily.",
    });
    if let Some(sheet) = args.sheet.as_ref().filter(|_| !matches.is_empty()) {
        match specimen(&matches, args.text.as_deref(), sheet) {
            Ok(failed) => {
                report["sheet"] = json!(sheet);
                report["sheet_order"] = json!("One row per family in result order n = 1, 2, 3...; family name small on the left.");
                if !failed.is_empty() {
                    report["sheet_missing"] = json!(failed);
                }
            }
            Err(error) => report["sheet_error"] = json!(format!("{error:#}")),
        }
    }
    Ok(report)
}

fn specimen_cache_path(cache: &Path, family: &str, style: Style) -> PathBuf {
    cache.join(installed_name(family, style))
}

/// Draws the specimen PNG; returns the families whose font file could not be downloaded.
fn specimen(matches: &[&Family], text: Option<&str>, out: &Path) -> Result<Vec<String>> {
    let cache = cache_dir()?;
    let rows: Vec<(&Family, Style, PathBuf)> = matches.iter().map(|family| {
        let style = specimen_style(&family.styles);
        (*family, style, specimen_cache_path(&cache, &family.name, style))
    }).collect();
    // One CSS request per missing family, then all the downloads, with bounded concurrency.
    let todo: Vec<_> = rows.iter().filter(|(_, _, file)| !is_valid_cached_font(file)).collect();
    let urls: Vec<Result<String>> = run_bounded(&todo, |(family, style, _)| {
        style_urls(&family.name, &[*style]).map(|found| found[style].clone())
    });
    let mut failed = Vec::new();
    let (mut jobs, mut names) = (Vec::new(), Vec::new());
    for ((family, _, file), url) in todo.iter().zip(urls) {
        match url {
            Ok(url) => {
                jobs.push((url, file.clone()));
                names.push(family.name.clone());
            }
            Err(_) => failed.push(family.name.clone()),
        }
    }
    failed.extend(names.into_iter().zip(download_all(&jobs)).filter_map(|(name, result)| result.is_err().then_some(name)));
    let scratch = crate::TempDir::new()?;
    let spec_path = scratch.0.join("spec.json");
    let script = scratch.0.join("specimen.mjs");
    let renderer = plastic_media::code::runtime_root().join("tools/code-render");
    ensure!(renderer.join("browser.mjs").is_file(), "the code renderer is missing at {}; set PLASTIC_HOME", renderer.display());
    if let Some(dir) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    let spec = json!({
        "renderer": renderer, "out": std::path::absolute(out)?, "text": text,
        "rows": rows.iter().enumerate().map(|(i, (family, _, file))| json!({
            "n": i + 1, "family": family.name, "file": file.is_file().then_some(file),
        })).collect::<Vec<_>>(),
    });
    std::fs::write(&spec_path, serde_json::to_vec(&spec)?)?;
    std::fs::write(&script, SPECIMEN)?;
    let mut cmd = Command::new("node");
    cmd.arg(&script).arg(&spec_path);
    let _browser_scratch = plastic_media::code::BrowserScratch::for_command(&mut cmd)?;
    let res = cmd.stdin(Stdio::null()).output().context("run node for the specimen sheet (install Node)")?;
    ensure!(res.status.success() && out.is_file(), "specimen failed: {}", String::from_utf8_lossy(&res.stderr).trim());
    failed.sort();
    failed.dedup();
    Ok(failed)
}

/// Installed font file for one style, e.g. `~/Library/Fonts/plastic-PlayfairDisplay-700italic.ttf`.
fn installed_name(family: &str, style: Style) -> String {
    let mut stem: String = family.chars().filter(char::is_ascii_alphanumeric).collect();
    if stem.is_empty() {
        stem = "font".into();
    }
    format!("{PREFIX}{stem}-{}.ttf", style.key())
}

fn install(name: &str, styles: &[String]) -> Result<Value> {
    let all = families()?;
    let family = find_family(&all, name)?;
    let wanted: Vec<Style> = if styles.iter().all(|s| s.trim().is_empty()) {
        family.styles.clone()
    } else {
        let mut parsed = styles.iter().filter(|s| !s.trim().is_empty()).map(|s| Style::parse(s)).collect::<Result<Vec<_>>>()?;
        parsed.sort();
        parsed.dedup();
        for style in &parsed {
            ensure!(family.styles.contains(style), "{} has no {} style. It has: {}", family.name, style.key(),
                family.styles.iter().map(|s| s.key()).collect::<Vec<_>>().join(", "));
        }
        parsed
    };
    let dir = user_fonts_dir()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let dest = |s: Style| dir.join(installed_name(&family.name, s));
    let (have, todo): (Vec<Style>, Vec<Style>) = wanted.iter().partition(|s| is_valid_cached_font(&dest(**s)));
    if !todo.is_empty() {
        let urls = style_urls(&family.name, &todo)?;
        let jobs: Vec<_> = todo.iter().map(|s| (urls[s].clone(), dest(*s))).collect();
        let errors: Vec<_> = jobs.iter().zip(download_all(&jobs)).filter_map(|((_, d), r)| r.err().map(|e| format!("{}: {e:#}", d.display()))).collect();
        ensure!(errors.is_empty(), "could not install {}: {}", family.name, errors.join("; "));
    }
    let top = top_weight(&wanted);
    Ok(json!({
        "family": family.name,
        "css_font_family": family.name,
        "styles": wanted.iter().map(|s| s.key()).collect::<Vec<_>>(),
        "installed": todo.iter().map(|s| dest(*s)).collect::<Vec<_>>(),
        "skipped": have.iter().map(|s| dest(*s)).collect::<Vec<_>>(),
        "use": format!("fontFamily: {:?}, fontWeight: {top}", family.name),
        "license": "Open-source font from Google Fonts (most are SIL Open Font License 1.1).",
        "note": RESTART_NOTE,
    }))
}

fn top_weight(wanted: &[Style]) -> u16 {
    wanted.iter().map(|s| s.weight).max().unwrap_or(400)
}

const RESTART_NOTE: &str = "Code graphics that name the font draw with it at once, also in an editor window that is already open, and graphics drawn before the install redraw. Native <text> items in an editor window that was already open keep the fonts it saw at launch: quit and reopen it for those.";

pub(crate) fn search_spec() -> Value {
    crate::mcp::tool_spec("search_fonts",
        "Search Google Fonts (open-source) by name or category, with a specimen image: one row per result, family name on the left, sample text on the right. Look at the image, then install the pick with install_font and use its name as fontFamily.",
        json!({
            "query": { "type": "string", "description": "Part of a family name, e.g. poppins. Omit to list the most popular in the category." },
            "category": { "type": "string", "enum": CATEGORIES, "description": "handwriting suits brush and script looks; display suits headlines" },
            "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT, "description": "Default 20" },
            "text": { "type": "string", "description": "Sample text for the specimen rows. Default: each family's name." }
        }), &[], None)
}

pub(crate) fn search_call(args: &Value) -> Result<Vec<Value>> {
    let opt_str = |key: &str| -> Result<Option<String>> {
        match &args[key] {
            Value::Null => Ok(None),
            Value::String(s) => Ok(Some(s.clone())),
            _ => bail!("{key} must be a string"),
        }
    };
    let limit = match &args["limit"] {
        Value::Null => 20,
        value => usize::try_from(value.as_u64().with_context(|| format!("limit must be an integer from 1 to {MAX_LIMIT}"))?)?,
    };
    let scratch = crate::TempDir::new()?;
    let sheet = scratch.0.join("fonts.png");
    let report = search(&SearchArgs {
        query: opt_str("query")?,
        category: opt_str("category")?,
        limit,
        sheet: Some(sheet.clone()),
        text: opt_str("text")?,
    })?;
    let mut out = crate::mcp::text(&report);
    if sheet.is_file() {
        out.push(crate::mcp_tools::image(&sheet)?);
    }
    Ok(out)
}

pub(crate) fn install_spec() -> Value {
    crate::mcp::tool_spec("install_font",
        "Download a Google Fonts family and install it for this user (~/Library/Fonts). Returns the file paths and the exact font-family name to use. Safe to repeat: files already installed are skipped.",
        json!({
            "family": { "type": "string", "description": "Family name from search_fonts, e.g. Poppins" },
            "styles": { "type": "array", "items": { "type": "string" }, "description": "e.g. [\"400\",\"700\",\"400italic\"]. Default: every style the family has." }
        }), &["family"], None)
}

pub(crate) fn install_call(args: &Value) -> Result<Vec<Value>> {
    let styles: Vec<String> = match &args["styles"] {
        Value::Null => Vec::new(),
        Value::String(s) => s.split(',').map(str::to_owned).collect(),
        value => serde_json::from_value(value.clone()).context("styles must be an array of strings like \"700\"")?,
    };
    let report = install(args["family"].as_str().context("family is required")?, &styles)?;
    Ok(crate::mcp::text(&report))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#")]}'
{"axisRegistry": [], "familyMetadataList": [
 {"family": "Caveat", "category": "Handwriting", "popularity": 90, "isOpenSource": true,
  "fonts": {"400": {}, "500": {}, "700": {}}},
 {"family": "Poppins", "category": "Sans Serif", "popularity": 8, "isOpenSource": true,
  "fonts": {"400": {}, "400i": {}, "700": {}, "700i": {}}},
 {"family": "Playfair Display", "category": "Serif", "popularity": 40,
  "fonts": {"400": {}, "400i": {}, "900": {}}},
 {"family": "Closed Brand", "category": "Sans Serif", "popularity": 1, "isOpenSource": false, "fonts": {"400": {}}},
 {"family": "No Styles", "category": "Display", "popularity": 2, "fonts": {}}
]}"#;

    #[test]
    fn fonts_metadata_parses_past_the_guard_line_and_sorts_by_popularity() {
        let list = parse_metadata(SAMPLE).unwrap();
        let names: Vec<_> = list.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Poppins", "Playfair Display", "Caveat"]);
        assert_eq!(list[0].category, "sans-serif");
        assert_eq!(list[2].category, "handwriting");
        assert_eq!(list[0].styles.iter().map(|s| s.key()).collect::<Vec<_>>(), ["400", "700", "400italic", "700italic"]);
        assert!(parse_metadata("not json").is_err());
        assert!(parse_metadata(")]}'\n{\"familyMetadataList\": []}").is_err());
    }

    #[test]
    fn fonts_search_filters_by_name_and_category() {
        let list = parse_metadata(SAMPLE).unwrap();
        let names = |q, c, n| filter(&list, q, c, n).iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(Some("PLAY"), None, 20), ["Playfair Display"]);
        assert_eq!(names(Some("playfair display"), None, 20), ["Playfair Display"]);
        assert_eq!(names(Some("playfairdisplay"), None, 20), ["Playfair Display"]);
        assert_eq!(names(None, Some("handwriting"), 20), ["Caveat"]);
        assert_eq!(names(None, None, 2), ["Poppins", "Playfair Display"]);
        assert!(names(Some("poppins"), Some("serif"), 20).is_empty());
    }

    #[test]
    fn fonts_style_names_parse_and_print() {
        let s = |t| Style::parse(t).unwrap();
        assert_eq!(s("700"), Style { italic: false, weight: 700 });
        assert_eq!(s("400i"), Style { italic: true, weight: 400 });
        assert_eq!(s("600Italic"), Style { italic: true, weight: 600 });
        assert_eq!(s("regular"), s("400"));
        assert_eq!(s("italic"), s("400italic"));
        assert_eq!(s("700italic").key(), "700italic");
        assert!(Style::parse("bold").is_err());
        assert!(Style::parse("0").is_err());
    }

    #[test]
    fn fonts_css_url_orders_italic_axis_first() {
        let s = |t| Style::parse(t).unwrap();
        assert_eq!(css_url("Poppins", &[s("700"), s("600")]), format!("{CSS}?family=Poppins:wght@600;700"));
        assert_eq!(css_url("Playfair Display", &[s("400italic"), s("700"), s("400")]),
            format!("{CSS}?family=Playfair+Display:ital,wght@0,400;0,700;1,400"));
    }

    #[test]
    fn fonts_css_response_maps_each_style_to_its_ttf() {
        let css = "/* latin */\n@font-face {\n  font-family: 'Poppins';\n  font-style: italic;\n  font-weight: 400;\n  src: url(https://fonts.gstatic.com/s/poppins/v24/a.ttf) format('truetype');\n}\n\
            @font-face {\n  font-family: 'Poppins';\n  font-style: normal;\n  font-weight: 700;\n  src: url(https://fonts.gstatic.com/s/poppins/v24/b.ttf) format('truetype');\n}\n\
            @font-face {\n  font-style: normal;\n  font-weight: 100 900;\n  src: url(https://evil.example/c.ttf) format('truetype');\n}";
        let found = parse_css(css);
        assert_eq!(found.len(), 2, "a link outside fonts.gstatic.com is dropped");
        assert_eq!(found[&Style { italic: true, weight: 400 }], "https://fonts.gstatic.com/s/poppins/v24/a.ttf");
        assert_eq!(found[&Style { italic: false, weight: 700 }], "https://fonts.gstatic.com/s/poppins/v24/b.ttf");
    }

    #[test]
    fn fonts_specimen_uses_regular_or_the_nearest_weight() {
        let s = |t| Style::parse(t).unwrap();
        assert_eq!(specimen_style(&[s("300"), s("400"), s("700")]), s("400"));
        assert_eq!(specimen_style(&[s("500"), s("700")]), s("500"));
        assert_eq!(specimen_style(&[s("700italic")]), s("700italic"));
    }

    #[test]
    fn fonts_install_names_are_prefixed_and_safe() {
        let s = |t| Style::parse(t).unwrap();
        assert_eq!(installed_name("Playfair Display", s("700italic")), "plastic-PlayfairDisplay-700italic.ttf");
        assert_eq!(installed_name("../x", s("400")), "plastic-x-400.ttf");
    }

    #[test]
    fn fonts_unknown_family_suggests_near_names() {
        let list = parse_metadata(SAMPLE).unwrap();
        assert_eq!(find_family(&list, "poppins").unwrap().name, "Poppins");
        let error = find_family(&list, "playf").unwrap_err().to_string();
        assert!(error.contains("Playfair Display"), "{error}");
        assert!(find_family(&list, "zzz").unwrap_err().to_string().contains("plastic fonts search"));
    }

    #[test]
    fn fonts_search_validates_category_and_mcp_limit() {
        let err = search(&SearchArgs {
            query: None, category: Some("script".into()), limit: 5, sheet: None, text: None,
        }).unwrap_err();
        assert!(err.to_string().contains("handwriting"), "{err:#}");
        assert!(search_call(&json!({ "limit": "ten" })).is_err());
        assert!(search_call(&json!({ "limit": -1 })).is_err());
    }

    #[test]
    fn fonts_css_parser_rejects_urls_with_whitespace() {
        let css = "@font-face {\n  font-weight: 400;\n  src: url(https://fonts.gstatic.com/a b.ttf) format('truetype');\n}";
        assert!(parse_css(css).is_empty());
    }

    #[test]
    fn fonts_specimen_cache_path_stays_inside_cache_dir_and_top_weight_ignores_italic_order() {
        let s = |t| Style::parse(t).unwrap();
        let cache = Path::new("/tmp/font-cache");
        for bad in ["../escape", "/etc/passwd", "a/b/c"] {
            let path = specimen_cache_path(cache, bad, s("400"));
            assert_eq!(path.parent(), Some(cache), "path escaped cache: {}", path.display());
        }
        assert_eq!(top_weight(&[s("400"), s("700"), s("400italic")]), 700);
        let scratch = crate::TempDir::new().unwrap();
        let dest = scratch.0.join("nested/metadata.json");
        write_atomic(&dest, b"{}", "json").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"{}");
        assert_eq!(std::fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
    }
}
