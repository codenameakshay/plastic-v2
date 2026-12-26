//! The media library, posters, waveforms, filmstrips, insights, stock, link downloads and generated media.
use super::*;
use axum::{
    Json,
    extract::{Path as AxumPath, Query},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use plastic_core::model::{Media, MediaKind};
use plastic_core::time::Time;
use plastic_media::probe;
use plastic_media::visual_insights;
use plastic_media::whisper;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::path::Path;
use std::process::{Command, Stdio};

mod insights;
mod mac_files;

const SFX_KINDS: &[&str] = &["whoosh", "riser", "hit", "click", "pop", "ding"];
const MUSIC_MOODS: &[&str] = &["calm", "upbeat", "tense"];
const MAX_DOWNLOAD_BYTES: u64 = 500 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_DOWNLOAD_TOKENS: usize = 128;
/// Picture heights for a link, from small to large. Without one, the best is taken.
const DOWNLOAD_HEIGHTS: &[u64] = &[480, 720, 1080, 2160];

/// Prepared clip downloads served via one-time/expiring token.
fn download_tokens() -> &'static Mutex<HashMap<String, (String, PathBuf, String, u64)>> {
    static TOKENS: std::sync::OnceLock<Mutex<HashMap<String, (String, PathBuf, String, u64)>>> = std::sync::OnceLock::new();
    TOKENS.get_or_init(Default::default)
}

fn register_download_token(token: String, pid: String, path: PathBuf, filename: String, now: u64) {
    let mut tokens = lock(download_tokens());
    tokens.retain(|_, (_, existing, _, made)| {
        let keep = now.saturating_sub(*made) < 24 * 3600;
        if !keep { let _ = std::fs::remove_file(existing); }
        keep
    });
    while tokens.len() >= MAX_DOWNLOAD_TOKENS {
        let Some(oldest) = tokens.iter().min_by_key(|(_, (.., made))| *made).map(|(k, _)| k.clone()) else { break };
        if let Some((_, existing, ..)) = tokens.remove(&oldest) {
            let _ = std::fs::remove_file(existing);
        }
    }
    tokens.insert(token, (pid, path, filename, now));
}

fn cache_dir(project_dir: &Path) -> PathBuf {
    project_dir.join(".plastic/media")
}

fn etag_value(bytes: &[u8]) -> String {
    format!("\"{}\"", hex::encode(&Sha256::digest(bytes)[..12]))
}

fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers.get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|val| val.split(',').any(|part| part.trim() == etag || part.trim() == "*"))
}

fn cached_response(headers: &HeaderMap, content_type: &'static str, max_age: u32, etag: String, body: Vec<u8>) -> axum::response::Response {
    if not_modified(headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [(header::ETAG, etag), (header::CACHE_CONTROL, format!("private, max-age={max_age}"))],
        ).into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (header::CACHE_CONTROL, format!("private, max-age={max_age}")),
            (header::ETAG, etag),
        ],
        body,
    ).into_response()
}

fn http_err(status: StatusCode, msg: impl Into<String>) -> axum::response::Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

fn keychain_has(service: &str) -> bool {
    Command::new("security")
        .args(["find-generic-password", "-s", service, "-w"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn env_nonempty(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.trim().is_empty())
}

fn binary_available(name: &str) -> bool {
    let path = chat::tool_path().ok().or_else(|| std::env::var_os("PATH"));
    path.is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join(name).is_file()))
}

fn ytdlp_available() -> bool {
    if env_nonempty("PLASTIC_YT_DLP") { return true; }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && home.join("Library/Application Support/plastic/bin/yt-dlp").is_file()
    {
        return true;
    }
    binary_available("yt-dlp")
}

/// Capabilities reported as booleans only. Keys never leave the Mac.
/// Kept for a moment: every search asks for them, and each look at the keychain starts a program.
fn capabilities() -> Value {
    static KEPT: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
    let mut kept = lock(&KEPT);
    if let Some((at, value)) = &*kept && at.elapsed() < Duration::from_secs(20) { return value.clone(); }
    let value = look_up_capabilities();
    *kept = Some((Instant::now(), value.clone()));
    value
}

fn look_up_capabilities() -> Value {
    let pexels = env_nonempty("PEXELS_API_KEY") || keychain_has("pexels-api-key");
    let elevenlabs = env_nonempty("ELEVENLABS_API_KEY") || keychain_has("elevenlabs-api-key");
    let codex = binary_available("codex");
    let whisper_ready = whisper::model_path().is_file();
    let ytdlp = ytdlp_available();
    json!({
        "stock_photo": true,
        "stock_video": pexels,
        "stock_audio": true,
        "pexels": pexels,
        "elevenlabs": elevenlabs,
        "codex": codex,
        "generate_image": codex,
        "generate_voice_say": true,
        "generate_voice_elevenlabs": elevenlabs,
        "generate_sfx": true,
        "generate_music": true,
        "reference_link": ytdlp,
        "whisper": whisper_ready,
        "sfx_kinds": SFX_KINDS,
        "music_moods": MUSIC_MOODS,
        "download_heights": DOWNLOAD_HEIGHTS,
        "image_aspects": u4_generation::ASPECTS,
        "image_durations": u4_generation::DURATIONS,
    })
}

fn media_kind_str(kind: &MediaKind) -> &'static str {
    match kind {
        MediaKind::Video { .. } => "video",
        MediaKind::Audio { .. } => "audio",
        MediaKind::Image { .. } => "image",
        MediaKind::Code { .. } => "code",
    }
}

fn media_list(remote: &Arc<Remote>, project_id: &str, params: &Value) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let filter = params["filter"].as_str().unwrap_or("all");
    let search = params["search"].as_str().unwrap_or("").trim().to_lowercase();

    let mut use_counts: HashMap<String, usize> = HashMap::new();
    let mut matte_uses: HashMap<String, usize> = HashMap::new();
    for item in project.tracks.iter().flat_map(|t| &t.items) {
        for source in item.content.media_sources() {
            *use_counts.entry(source.to_owned()).or_default() += 1;
        }
        if let Some(look) = crate::panels::look_of(item)
            && let Some(matte) = &look.matte
        {
            *matte_uses.entry(matte.media.clone()).or_default() += 1;
        }
    }

    let missing_ids = relink::missing_library_media(&project, &session.dir);
    let export_missing = relink::missing_export_media(&project, &session.dir);

    let mut entries: Vec<_> = project.media.iter().collect();
    entries.sort_by(|(id_a, a), (id_b, b)| {
        browser::media_order(&a.kind).cmp(&browser::media_order(&b.kind))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| id_a.cmp(id_b))
    });

    let mut items = Vec::new();
    let mut in_filter = 0;
    for (id, media) in entries {
        let kind_ok = match filter {
            "video" => matches!(media.kind, MediaKind::Video { .. }),
            "audio" => matches!(media.kind, MediaKind::Audio { .. }),
            "graphics" => matches!(media.kind, MediaKind::Image { .. } | MediaKind::Code { .. }),
            _ => true,
        };
        if !kind_ok { continue; }
        in_filter += 1;
        let resolved = project.media_path(&session.dir, id);
        let exists = matches!(media.kind, MediaKind::Code { .. })
            || resolved.as_ref().is_some_and(|p| p.is_file());
        let (poster_key, _) = resolved.as_ref().map(|p| browser::fingerprint(p)).unwrap_or_default();
        let has_visual = resolved.as_ref().is_some_and(|p| visual_insights::cached_visual_insights(&session.dir, p).is_some());
        let has_speech = resolved.as_ref().is_some_and(|p| insights::speech(&session.dir, id, p).is_some());
        if !search.is_empty() {
            let name_hit = media.name.to_lowercase().contains(&search) || id.to_lowercase().contains(&search);
            if !name_hit && !resolved.as_ref().is_some_and(|p| insights::matches(&session.dir, id, media, p, &search)) { continue; }
        }
        let (width, height, duration, has_audio) = match &media.kind {
            MediaKind::Video { width, height, duration, has_audio } => (Some(*width), Some(*height), Some(duration.0), *has_audio),
            MediaKind::Audio { duration } => (None, None, Some(duration.0), true),
            MediaKind::Image { width, height } => (Some(*width), Some(*height), None, false),
            MediaKind::Code { .. } => (None, None, None, false),
        };
        let filename = media.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        items.push(json!({
            "id": id,
            "name": media.name,
            "kind": media_kind_str(&media.kind),
            "width": width,
            "height": height,
            "duration": duration,
            "has_audio": has_audio,
            "exists": exists,
            "missing": missing_ids.contains(id),
            "blocks_export": export_missing.contains(id),
            "used_count": use_counts.get(id).copied().unwrap_or(0),
            "used_as_matte": matte_uses.get(id).copied().unwrap_or(0),
            "has_visual_insights": has_visual,
            "has_transcript": has_speech,
            "poster_key": poster_key,
            "filename": filename,
        }));
    }

    Ok(json!({
        "media": items,
        "total": project.media.len(),
        "in_filter": in_filter,
        "missing_count": missing_ids.len(),
        "export_missing_count": export_missing.len(),
        "capabilities": capabilities(),
    }))
}

fn catalog(params: &Value) -> Result<Value> {
    let kind = params["kind"].as_str().unwrap_or("all");
    let query = params["search"].as_str().unwrap_or("").to_lowercase();
    let mut out = json!({});
    if kind == "all" || kind == "titles" {
        let titles: Vec<_> = browser::TITLES.iter()
            .filter(|p| browser::catalog_matches(&query, &[p.name, p.family, p.search]))
            .map(|p| json!({
                "id": p.name, "name": p.name, "text": p.text, "family": p.family,
                "size": p.size, "weight": p.weight, "y": p.y, "background": p.background,
            })).collect();
        out["titles"] = json!(titles);
    }
    if kind == "all" || kind == "transitions" {
        let mut groups = Vec::new();
        for &(group, presets) in crate::panels::transition_groups() {
            let items: Vec<_> = presets.iter()
                .filter(|&&(id, label)| browser::catalog_matches(&query, &[group, id, label]))
                .map(|&(id, label)| json!({
                    "id": id, "label": label,
                    "default_duration": Time::from_secs_ms(f64::from(plastic_core::motion::default_duration(id))).0,
                })).collect();
            if !items.is_empty() {
                groups.push(json!({ "group": group, "items": items }));
            }
        }
        out["transitions"] = json!(groups);
    }
    if kind == "all" || kind == "effects" {
        let built_ins: Vec<_> = crate::shader_ui::BUILT_INS.iter()
            .filter(|&&(id, label)| browser::catalog_matches(&query, &["Film and texture", id, label, "effect"]))
            .map(|&(id, label)| json!({ "id": id, "label": label, "group": "Film and texture", "built_in": true }))
            .collect();
        let shaders: Vec<_> = plastic_core::shader_presets::catalog().iter()
            .filter(|p| browser::catalog_matches(&query, &[&p.group, &p.id, &p.name, "effect shader"]))
            .map(|p| json!({ "id": p.id, "label": p.name, "group": p.group, "built_in": false }))
            .collect();
        out["effects"] = json!({ "built_ins": built_ins, "shaders": shaders });
        out["grade_layer"] = json!(browser::catalog_matches(&query, &["Color grade", "Wheels, curves, and LUTs"]));
    }
    if kind == "all" || kind == "looks" {
        let looks: Vec<_> = crate::f4_presets::looks(&query)
            .map(|l| json!({ "id": l.id, "label": l.label, "description": l.description }))
            .collect();
        out["looks"] = json!(looks);
    }
    if kind == "all" || kind == "layouts" {
        let layouts: Vec<_> = plastic_core::layout::Preset::OPTIONS.iter()
            .filter_map(|&(preset, label)| {
                let id = serde_json::to_value(preset).ok()?.as_str()?.to_owned();
                let slots = (0..8).take_while(|&i| preset.slot(i).is_some()).count();
                browser::catalog_matches(&query, &[label, "screen camera layout"])
                    .then(|| json!({ "id": id, "label": label, "slots": slots }))
            })
            .collect();
        out["layouts"] = json!(layouts);
        out["dynamic_zoom"] = json!(browser::catalog_matches(&query, &[crate::f4_layouts::LayoutChoice::DynamicZoom.label(), "camera motion"]));
    }
    Ok(out)
}

fn media_details(remote: &Arc<Remote>, project_id: &str, media_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let media = project.media.get(media_id).context("That media item is no longer in the project.")?;
    let resolved = project.media_path(&session.dir, media_id);
    let file_size = resolved.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
    let probed = resolved.as_ref().filter(|p| p.is_file()).and_then(|p| probe::probe(p).ok());
    let used_in: Vec<_> = project.tracks.iter()
        .flat_map(|track| track.items.iter().filter(|item| item.content.media_sources().any(|s| s == media_id))
            .map(move |item| json!({ "item": item.id, "name": item.name, "track": track.name, "start": item.start.0, "end": item.end.0 })))
        .collect();
    Ok(json!({
        "id": media_id,
        "name": media.name,
        "kind": media_kind_str(&media.kind),
        "filename": media.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        "exists": resolved.as_ref().is_some_and(|p| p.is_file()),
        "file_size": file_size,
        "duration": probed.as_ref().map(|p| Time::from_secs_ms(p.duration).0),
        "video": probed.as_ref().and_then(|p| p.video.as_ref()).map(|v| json!({
            "width": v.width, "height": v.height, "codec": v.codec, "fps": v.avg_fps, "hlg": v.is_hlg(),
        })),
        "audio": probed.as_ref().and_then(|p| p.audio.as_ref()).map(|a| json!({
            "codec": a.codec, "sample_rate": a.sample_rate, "channels": a.channels,
        })),
        "used_in": used_in,
    }))
}

// MARK: SSRF validation & safe link download

pub(super) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            let segs = v6.segments();
            !v6.is_loopback()
                && !v6.is_unspecified()
                && segs[..6] != [0; 6] // IPv4-compatible, such as ::127.0.0.1
                && !v6.is_multicast()
                && (segs[0] & 0xfe00) != 0xfc00 // unique local fc00::/7
                && (segs[0] & 0xffc0) != 0xfe80 // link-local fe80::/10
                && !(segs[0] == 0x2001 && segs[1] == 0x0db8) // documentation
                // These carry an IPv4 address inside, which may be a private one.
                && segs[0] != 0x2002 // 6to4
                && !(segs[0] == 0x0064 && segs[1] == 0xff9b) // NAT64
                && !(segs[0] == 0x2001 && segs[1] == 0) // Teredo
        }
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, ..] = v4.octets();
    !v4.is_loopback()
        && !v4.is_private()
        && !v4.is_link_local()
        && !v4.is_broadcast()
        && !v4.is_documentation()
        && !v4.is_multicast()
        && !v4.is_unspecified()
        && a != 0
        && !(a == 100 && (64..=127).contains(&b)) // carrier-grade NAT 100.64.0.0/10
        && !(a == 198 && matches!(b, 18 | 19)) // benchmarking 198.18.0.0/15
}

pub(super) fn parse_https_url(raw: &str) -> Result<(String, u16, String)> {
    let raw = raw.trim();
    anyhow::ensure!(raw.len() <= 2048, "That link is too long.");
    anyhow::ensure!(!raw.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\'), "That link contains invalid characters.");
    let rest = raw.strip_prefix("https://").context("Only https:// links are allowed.")?;
    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    anyhow::ensure!(!authority.is_empty(), "That link has no host name.");
    anyhow::ensure!(!authority.contains('@'), "Links with embedded credentials are not allowed.");
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let (addr, tail) = after.split_once(']').context("Invalid IPv6 address in link.")?;
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>().context("Invalid port in link.")?
        } else if tail.is_empty() { 443 } else { anyhow::bail!("Invalid host in link."); };
        (addr.to_owned(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().context("Invalid port in link.")?;
        (h.to_owned(), port)
    } else {
        (authority.to_owned(), 443)
    };
    anyhow::ensure!(!host.is_empty(), "That link has no host name.");
    Ok((host, port, path_and_query.to_owned()))
}

pub(super) fn resolve_public_url(raw: &str) -> Result<(String, u16, Vec<IpAddr>)> {
    let (host, port, _) = parse_https_url(raw)?;
    let lower = host.to_ascii_lowercase();
    anyhow::ensure!(
        lower != "localhost" && !lower.ends_with(".localhost") && !lower.ends_with(".local"),
        "Links pointing to this Mac or your local network are blocked."
    );
    if let Ok(ip) = host.parse::<IpAddr>() {
        anyhow::ensure!(is_public_ip(ip), "Links pointing to this Mac or your local network are blocked.");
        return Ok((host, port, vec![ip]));
    }
    let addrs: Vec<IpAddr> = (host.as_str(), port).to_socket_addrs()
        .context("Could not resolve the link's host name.")?
        .map(|sock| sock.ip())
        .collect();
    anyhow::ensure!(!addrs.is_empty(), "Could not resolve the link's host name.");
    for ip in &addrs {
        anyhow::ensure!(is_public_ip(*ip), "Links pointing to this Mac or your local network are blocked.");
    }
    Ok((host, port, addrs))
}

fn resolve_redirect(base: &str, location: &str) -> Result<String> {
    let location = location.trim();
    if location.contains("://") {
        let _ = parse_https_url(location)?;
        return Ok(location.to_owned());
    }
    if location.starts_with("//") {
        let candidate = format!("https:{location}");
        let _ = parse_https_url(&candidate)?;
        return Ok(candidate);
    }
    let (host, port, base_path) = parse_https_url(base)?;
    let origin = if port == 443 {
        if host.contains(':') { format!("https://[{host}]") } else { format!("https://{host}") }
    } else if host.contains(':') {
        format!("https://[{host}]:{port}")
    } else {
        format!("https://{host}:{port}")
    };
    if location.starts_with('/') {
        return Ok(format!("{origin}{location}"));
    }
    let dir = match base_path.rfind('/') {
        Some(idx) => &base_path[..=idx],
        None => "/",
    };
    Ok(format!("{origin}{dir}{location}"))
}

fn download_direct_safe(start_url: &str, out_file: &Path, max_bytes: u64, cancel: &plastic_media::cancel::Cancel) -> Result<String> {
    let mut current = start_url.to_owned();
    let header_file = out_file.with_extension("headers");
    for _ in 0..=MAX_REDIRECTS {
        cancel.check()?;
        let (host, port, ips) = resolve_public_url(&current)?;
        let pin_ip = ips[0];
        let resolve_arg = format!("{host}:{port}:{}", match pin_ip {
            IpAddr::V6(v6) => format!("[{v6}]"),
            IpAddr::V4(v4) => v4.to_string(),
        });
        let _ = std::fs::remove_file(&header_file);
        let _ = std::fs::remove_file(out_file);
        let mut curl = Command::new("/usr/bin/curl");
        curl.args([
                "-sS", "--globoff", "--proto", "=https", "--max-redirs", "0",
                "--connect-timeout", "10", "--max-time", "600",
                "--max-filesize", &max_bytes.to_string(),
                "--resolve", &resolve_arg,
                "-D",
            ])
            .arg(&header_file)
            .arg("-o")
            .arg(out_file)
            .args(["-w", "%{http_code}", "--", &current]);
        let answer = w2_reference_link::capture(&mut curl, cancel, Duration::from_secs(620)).context("Download failed")?;
        let status: u16 = String::from_utf8_lossy(&answer).trim().parse().unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let headers = std::fs::read_to_string(&header_file).unwrap_or_default();
            let location = headers.lines()
                .find_map(|line| {
                    let (name, val) = line.split_once(':')?;
                    name.trim().eq_ignore_ascii_case("location").then_some(val.trim().to_owned())
                })
                .context("Redirect had no Location header.")?;
            current = resolve_redirect(&current, &location)?;
            let _ = std::fs::remove_file(&header_file);
            continue;
        }
        let _ = std::fs::remove_file(&header_file);
        anyhow::ensure!((200..300).contains(&status), "The server answered with HTTP {status}.");
        anyhow::ensure!(out_file.is_file() && out_file.metadata()?.len() > 0, "The link returned an empty file.");
        return Ok(current);
    }
    let _ = std::fs::remove_file(&header_file);
    anyhow::bail!("Too many redirects.")
}

// MARK: HTTP art & download routes

fn poster_response(
    headers: &HeaderMap,
    project_dir: &Path,
    source: &Path,
    max_w: u32,
    max_h: u32,
    crop: bool,
) -> axum::response::Response {
    if !source.is_file() {
        return http_err(StatusCode::NOT_FOUND, "Source file is missing.");
    }
    let (key, missing) = browser::fingerprint(source);
    if missing {
        return http_err(StatusCode::NOT_FOUND, "Source file is missing.");
    }
    let cache = cache_dir(project_dir);
    let _ = std::fs::create_dir_all(&cache);
    let suffix = if crop { format!("{key}-crop-{max_w}x{max_h}") } else { key.clone() };
    let plain_path = cache.join(format!("{suffix}.png"));
    let hlg_path = cache.join(format!("{suffix}-hlg.png"));
    if let Some(bytes) = crate::media_details::read_cache(&hlg_path, 512 * 1024)
        .or_else(|| crate::media_details::read_cache(&plain_path, 512 * 1024))
    {
        let etag = etag_value(&bytes);
        return cached_response(headers, "image/png", 86_400, etag, bytes);
    }
    let hlg_size = crate::media_details::probe_hlg_size(source);
    let decoder = crate::media_details::Decoder::default();
    let (bytes, _) = crate::media_details::extract_thumbnail_png(&decoder, source, None, max_w, max_h, crop, hlg_size);
    let Some(bytes) = bytes else {
        return http_err(StatusCode::UNPROCESSABLE_ENTITY, "Could not render poster.");
    };
    let dest = if hlg_size.is_some() { hlg_path } else { plain_path };
    let tmp = dest.with_extension(format!("{}.tmp", u5_projects::unique_suffix()));
    if std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &dest)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    let etag = etag_value(&bytes);
    cached_response(headers, "image/png", 86_400, etag, bytes)
}

async fn get_project_poster(
    State(remote): State<Arc<Remote>>,
    AxumPath(project_id): AxumPath<String>,
    headers: HeaderMap,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        let Some(source) = u5_projects::thumbnail_source(&project, &session.dir) else {
            return http_err(StatusCode::NOT_FOUND, "No poster source in this project.");
        };
        poster_response(&headers, &session.dir, &source, 224, 126, true)
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Poster failed."))
}

async fn get_media_poster(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, media_id)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        let Some(source) = project.media_path(&session.dir, &media_id) else {
            return http_err(StatusCode::NOT_FOUND, "Media not found.");
        };
        poster_response(&headers, &session.dir, &source, 128, 72, false)
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Poster failed."))
}

#[derive(serde::Deserialize)]
struct StripQuery {
    from: Option<f64>,
    to: Option<f64>,
    count: Option<usize>,
}

async fn get_media_strip(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, media_id)): AxumPath<(String, String)>,
    Query(query): Query<StripQuery>,
    headers: HeaderMap,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        let Some(media) = project.media.get(&media_id) else {
            return http_err(StatusCode::NOT_FOUND, "Media not found.");
        };
        let Some(source) = project.media_path(&session.dir, &media_id).filter(|p| p.is_file()) else {
            return http_err(StatusCode::NOT_FOUND, "Source file is missing.");
        };
        let total_secs = match media.kind {
            MediaKind::Video { duration, .. } => duration.secs(),
            MediaKind::Image { .. } => 0.0,
            _ => return http_err(StatusCode::BAD_REQUEST, "Filmstrips are only available for video and images."),
        };
        let from = query.from.unwrap_or(0.0).max(0.0).min(total_secs);
        let to = query.to.unwrap_or(total_secs).max(from).min(total_secs);
        let count = query.count.unwrap_or(8).clamp(1, 36);
        let (fp, _) = browser::fingerprint(&source);
        let times: Vec<i64> = if count == 1 || (to - from).abs() < 1e-6 {
            vec![(from * 1000.0).floor() as i64; count]
        } else {
            (0..count).map(|i| {
                let t = from + (to - from) * (i as f64 + 0.5) / count as f64;
                (t * 1000.0).floor().max(0.0) as i64
            }).collect()
        };
        let key_str = format!("strip:{fp}:{:?}", times);
        let etag = etag_value(key_str.as_bytes());
        if not_modified(&headers, &etag) {
            return (
                StatusCode::NOT_MODIFIED,
                [(header::ETAG, etag), (header::CACHE_CONTROL, "private, max-age=604800".into())],
            ).into_response();
        }
        let cache = cache_dir(&session.dir);
        let _ = std::fs::create_dir_all(&cache);
        let hlg_size = crate::media_details::probe_hlg_size(&source);
        let decoder = crate::media_details::Decoder::default();
        const TILE_W: u32 = 96;
        const TILE_H: u32 = 54;
        let mut sheet = image::RgbaImage::new(TILE_W * count as u32, TILE_H);
        let mut decoded_cache: HashMap<i64, image::RgbaImage> = HashMap::new();
        for (idx, millis) in times.iter().enumerate() {
            let tile = if let Some(existing) = decoded_cache.get(millis) {
                existing.clone()
            } else {
                let name = if hlg_size.is_some() { format!("{fp}-{millis}-hlg.png") } else { format!("{fp}-{millis}.png") };
                let path = cache.join(name);
                let bytes = crate::media_details::read_cache(&path, 64 * 1024).or_else(|| {
                    let (b, _) = crate::media_details::extract_thumbnail_png(
                        &decoder, &source, Some((*millis).max(0) as u64), TILE_W, TILE_H, true, hlg_size,
                    );
                    if let Some(ref raw) = b {
                        let tmp = path.with_extension(format!("{}.tmp", u5_projects::unique_suffix()));
                        if std::fs::write(&tmp, raw).and_then(|()| std::fs::rename(&tmp, &path)).is_err() {
                            let _ = std::fs::remove_file(&tmp);
                        }
                    }
                    b
                });
                let img = bytes
                    .and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok())
                    .map(|d| image::imageops::resize(&d.to_rgba8(), TILE_W, TILE_H, image::imageops::FilterType::Triangle))
                    .unwrap_or_else(|| image::RgbaImage::new(TILE_W, TILE_H));
                decoded_cache.insert(*millis, img.clone());
                img
            };
            image::imageops::overlay(&mut sheet, &tile, (idx as u32 * TILE_W) as i64, 0);
        }
        let mut png = Vec::new();
        use image::ImageEncoder as _;
        if image::codecs::png::PngEncoder::new(&mut png).write_image(
            &sheet, sheet.width(), sheet.height(), image::ExtendedColorType::Rgba8,
        ).is_err() {
            return http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not encode filmstrip.");
        }
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png".to_owned()),
                (header::CACHE_CONTROL, "private, max-age=604800".to_owned()),
                (header::ETAG, etag),
                (axum::http::HeaderName::from_static("x-tile-width"), TILE_W.to_string()),
                (axum::http::HeaderName::from_static("x-tile-height"), TILE_H.to_string()),
                (axum::http::HeaderName::from_static("x-tile-count"), count.to_string()),
            ],
            png,
        ).into_response()
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Filmstrip failed."))
}

#[derive(serde::Deserialize)]
struct WaveQuery {
    from: Option<f64>,
    to: Option<f64>,
    bins: Option<usize>,
}

async fn get_media_wave(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, media_id)): AxumPath<(String, String)>,
    Query(query): Query<WaveQuery>,
    headers: HeaderMap,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        let Some(media) = project.media.get(&media_id) else {
            return http_err(StatusCode::NOT_FOUND, "Media not found.");
        };
        let has_audio = matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. });
        if !has_audio {
            return http_err(StatusCode::BAD_REQUEST, "This media has no audio track.");
        }
        let Some(source) = project.media_path(&session.dir, &media_id).filter(|p| p.is_file()) else {
            return http_err(StatusCode::NOT_FOUND, "Source file is missing.");
        };
        let (fp, _) = browser::fingerprint(&source);
        let etag = etag_value(format!("wave:{fp}:{:?}:{:?}:{:?}", query.from, query.to, query.bins).as_bytes());
        if not_modified(&headers, &etag) {
            return (
                StatusCode::NOT_MODIFIED,
                [(header::ETAG, etag), (header::CACHE_CONTROL, "private, max-age=604800".into())],
            ).into_response();
        }
        let cache = cache_dir(&session.dir);
        let _ = std::fs::create_dir_all(&cache);
        let peaks_path = cache.join(format!("{fp}.peaks.json"));
        let envelope = if let Some(bytes) = crate::media_details::read_cache(&peaks_path, crate::media_details::PEAK_FILE_LIMIT)
            && let Ok(parsed) = serde_json::from_slice::<Value>(&bytes)
            && let (Some(bpl), Some(levels)) = (
                parsed["bins_per_level"].as_u64(),
                parsed["levels"].as_array(),
            )
        {
            let vals: Vec<f32> = levels.iter().filter_map(|v| v.as_f64().map(|f| f as f32)).collect();
            let peaks = crate::media_details::Peaks { bins_per_level: bpl as usize, levels: vals };
            if peaks.valid() { Some(crate::media_details::Envelope::new(peaks)) } else { None }
        } else {
            None
        };
        let envelope = match envelope {
            Some(env) => env,
            None => {
                let decoder = crate::media_details::Decoder::default();
                let (Some(peaks), _) = crate::media_details::decode_envelope(&decoder, &source) else {
                    return http_err(StatusCode::UNPROCESSABLE_ENTITY, "Could not read audio waveform.");
                };
                if peaks.valid() {
                    let json_bytes = serde_json::to_vec(&json!({ "bins_per_level": peaks.bins_per_level, "levels": peaks.levels }));
                    if let Ok(bytes) = json_bytes {
                        let tmp = peaks_path.with_extension(format!("{}.tmp", u5_projects::unique_suffix()));
                        if std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, &peaks_path)).is_err() {
                            let _ = std::fs::remove_file(&tmp);
                        }
                    }
                }
                crate::media_details::Envelope::new(peaks)
            }
        };
        let bins: Vec<f32> = match (query.from, query.to) {
            (Some(from), Some(to)) => {
                if !from.is_finite() || !to.is_finite() {
                    return http_err(StatusCode::BAD_REQUEST, "Choose a finite waveform range.");
                }
                let count = query.bins.unwrap_or(64).clamp(1, 512);
                let lo = from.max(0.0);
                let hi = to.max(lo);
                (0..count).map(|i| {
                    let a = lo + (hi - lo) * i as f64 / count as f64;
                    let b = lo + (hi - lo) * (i + 1) as f64 / count as f64;
                    envelope.between(a, b)
                }).collect()
            }
            _ => envelope.card_wave().to_vec(),
        };
        let body = serde_json::to_vec(&json!({ "bins": bins })).unwrap_or_default();
        cached_response(&headers, "application/json", 604_800, etag, body)
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Waveform failed."))
}

fn content_type_for_ext(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("flac") => "audio/flac",
        Some("ogg" | "opus") => "audio/ogg",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    }
}

async fn get_media_file(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, media_id)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> axum::response::Response {
    let path = tokio::task::spawn_blocking(move || {
        let session = remote.session(&project_id).ok()?;
        session.project().0.media_path(&session.dir, &media_id)
    }).await.ok().flatten();
    match path {
        Some(path) => files::send(&path, content_type_for_ext(&path), &headers).await,
        None => http_err(StatusCode::NOT_FOUND, "That media is no longer in the project."),
    }
}

async fn get_clip_download(
    AxumPath((project_id, token)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> axum::response::Response {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let entry = {
        let mut tokens = lock(download_tokens());
        tokens.retain(|_, (.., made)| now.saturating_sub(*made) < 24 * 3600);
        tokens.get(&token).cloned()
    };
    match entry {
        Some((owner, path, ..)) if owner == project_id => files::send(&path, content_type_for_ext(&path), &headers).await,
        _ => http_err(StatusCode::NOT_FOUND, "That download link has expired."),
    }
}

// MARK: Control channel methods

fn run_stock_search(params: &Value) -> Result<Value> {
    let query = control::text(params, "query")?.trim();
    anyhow::ensure!(query.len() <= 200, "Shorten your search query.");
    let kind = params["kind"].as_str().unwrap_or("photo");
    let aspect = params["aspect"].as_str().filter(|s| !s.is_empty());
    let limit = params["limit"].as_u64().unwrap_or(12).clamp(1, 20);
    let any_license = params["any_license"].as_bool().unwrap_or(false);
    let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
    let mut cmd = Command::new(cli);
    cmd.args(["--json", "stock", "--limit", &limit.to_string()]);
    match kind {
        "video" => { cmd.arg("--video"); }
        "audio" => { cmd.arg("--audio"); }
        "music" => { cmd.args(["--audio", "--category", "music"]); }
        "photo" => {}
        _ => anyhow::bail!("Unsupported stock media type."),
    }
    if let Some(a) = aspect {
        anyhow::ensure!(matches!(a, "tall" | "wide" | "square"), "Choose tall, wide or square.");
        cmd.args(["--aspect", a]);
    }
    if any_license { cmd.arg("--any-license"); }
    cmd.arg("--").arg(query);
    let output = cmd.stdin(Stdio::null()).output().context("Search stock media")?;
    anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    let value: Value = serde_json::from_slice(&output.stdout).context("Read stock results")?;
    Ok(value)
}

fn list_voices(params: &Value) -> Result<Value> {
    let engine = params["engine"].as_str().unwrap_or("say");
    anyhow::ensure!(matches!(engine, "say" | "elevenlabs"), "Choose say or elevenlabs.");
    let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
    let mut cmd = Command::new(cli);
    cmd.args(["--json", "voices", "--engine", engine]);
    if let Some(search) = params["search"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(search.len() <= 100 && !search.starts_with('-'), "Invalid voice search.");
        cmd.args(["--search", search]);
    }
    if let Some(lang) = params["language"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(lang.len() <= 20 && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'), "Invalid language code.");
        cmd.args(["--language", lang]);
    }
    let output = cmd.stdin(Stdio::null()).output().context("List voices")?;
    anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    serde_json::from_slice(&output.stdout).context("Read voice list")
}

/// Work that must not run twice at the same time, for as long as this value lives.
pub(super) struct Busy(String);

static BUSY: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());

impl Busy {
    fn take(what: String, refusal: &'static str) -> Result<Self> {
        anyhow::ensure!(lock(&BUSY).insert(what.clone()), refusal);
        Ok(Self(what))
    }
}

/// The rules for a new image, also for the one that chat makes: the window's own, and one at a time in a project.
pub(super) fn image_turn(project: &str, dir: &Path) -> Result<Busy> {
    anyhow::ensure!(session::window_state(dir).is_none_or(|state| state["dirty"] != true),
        "The project has unsaved edits on your Mac. Save them before generating an image.");
    Busy::take(format!("image {project}"), "An image is already generating in this project.")
}

/// The text of a colour table that the user picked in the Mac's folders.
pub(super) fn mac_lut(remote: &Remote, id: &str) -> Result<String> { mac_files::lut(remote, id) }

/// A folder that the user picked for exports.
pub(super) fn mac_folder(remote: &Remote, id: &str) -> Result<PathBuf> { mac_files::folder(remote, id) }

impl Drop for Busy {
    fn drop(&mut self) { lock(&BUSY).remove(&self.0); }
}

/// A download folder that goes away whatever happens.
struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// The start of a text, for a job's title.
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 60 { line } else { format!("{}…", line.chars().take(59).collect::<String>()) }
}

fn media_ids(params: &Value) -> Result<Vec<String>> {
    let ids: Vec<_> = match &params["media"] {
        Value::Array(list) => list.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect(),
        Value::String(id) => vec![id.clone()],
        _ => vec![],
    };
    anyhow::ensure!(!ids.is_empty(), "Choose at least one media item to delete.");
    Ok(ids)
}

fn delete_media(project: &Project, ids: &[String]) -> Result<Project> {
    let mut next = project.clone();
    for id in ids {
        if let Err(error) = w2_library_cards::delete_media_from_project(&mut next, id) {
            let clips: Vec<_> = project.tracks.iter().flat_map(|track| &track.items)
                .filter(|item| item.content.media_sources().any(|source| source == id)
                    || panels::look_of(item).and_then(|look| look.matte.as_ref()).is_some_and(|matte| &matte.media == id))
                .collect();
            let name = project.media.get(id).map_or(id.as_str(), |media| &media.name);
            match clips[..] {
                [] => return Err(error),
                [clip] => anyhow::bail!("The clip \"{}\" uses \"{name}\". Delete that clip first.", clip.name),
                [first, ..] => anyhow::bail!("{} clips use \"{name}\", such as \"{}\". Delete those clips first.", clips.len(), first.name),
            }
        }
    }
    Ok(next)
}

/// The missing files, and what removing them would take off the timeline.
fn missing(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let missing = w2_project_recovery::missing_media(&project, &session.dir)?;
    let blocking = relink::missing_export_media(&project, &session.dir);
    let list: Vec<_> = missing.iter().filter_map(|id| Some((id, project.media.get(id)?))).map(|(id, media)| json!({
        "id": id, "name": media.name, "kind": media_kind_str(&media.kind), "blocks_export": blocking.contains(id),
        "filename": media.path.file_name().map(|name| name.to_string_lossy().into_owned()),
    })).collect();
    let clips = |project: &Project| project.tracks.iter().map(|track| track.items.len()).sum::<usize>();
    let (removes, refusal) = match w2_project_recovery::without_missing(&project, &missing) {
        Ok(next) => (clips(&project) - clips(&next), None),
        Err(error) => (0, Some(format!("{error:#}"))),
    };
    Ok(json!({"missing": list, "clips": removes, "refusal": refusal}))
}

/// Every cut that can take a transition, from first to last.
fn cuts(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let (project, _) = remote.session(project_id)?.project();
    let mut cuts: Vec<_> = visible_cuts(&project).collect();
    cuts.sort_by_key(|(_, cut)| cut.incoming.start);
    Ok(json!({"cuts": cuts.into_iter().map(|(row, cut)| json!({
        "id": cut.incoming.id, "at": cut.incoming.start.0, "from": cut.outgoing.name, "to": cut.incoming.name,
        "track": project.tracks[row].name, "preset": cut.transition().map(|transition| transition.preset),
    })).collect::<Vec<_>>()}))
}

/// The cuts that `transition_catalog_edit` accepts, with their rows.
fn visible_cuts(project: &Project) -> impl Iterator<Item = (usize, panels::Cut<'_>)> {
    panels::cuts(project).filter(|cut| !cut.outgoing.hidden && !cut.incoming.hidden).filter_map(|cut| {
        let (row, _) = ops::find(project, &cut.incoming.id)?;
        let track = &project.tracks[row];
        (track.visible && track.kind == plastic_core::model::TrackKind::Video).then_some((row, cut))
    })
}

/// Splits a clip where its picture changes shot.
fn split_scenes(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    let (project, _) = session.project();
    let (row, col) = ops::find(&project, &item_id).context("That clip is no longer on the timeline.")?;
    let clip = project.tracks[row].items[col].clone();
    anyhow::ensure!(!project.tracks[row].locked, "Unlock the track before splitting this clip.");
    let plastic_core::model::Content::Video { media, speed, .. } = &clip.content else { anyhow::bail!("Select a video clip.") };
    speed.constant(&clip.name)?;
    let (media, edited) = (media.clone(), session.clone());
    jobs::start(remote, "media", &format!("Finding shots in {}", clip.name), Some(&session), move |handle| {
        handle.progress(None, "Looking for changes of picture…");
        let found = handle.plastic(&["media".into(), "scenes".into(), "--".into(), edited.dir.as_os_str().into(), media.into()])?;
        let scenes: Vec<f64> = found["cuts"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let count = Mutex::new(0);
        let mut answer = handle.edit(&edited, "Split at shots (iPhone)", |current| {
            let (row, col) = ops::find(current, &item_id).context("That clip is no longer on the timeline.")?;
            anyhow::ensure!(current.tracks[row].items[col] == clip, "The clip changed while its shots were looked for. Try again.");
            let times = shot_times(&clip, &scenes, current.canvas.fps);
            anyhow::ensure!(!times.is_empty(), "This clip holds one shot.");
            *lock(&count) = times.len();
            // From the end, so the first part keeps the clip's ID for the next split.
            let ops = times.into_iter().rev().map(|at| Op::Split { item: item_id.clone(), at }).collect();
            Ok((prepare_project_edit(current, &Op::Batch { ops })?.project, Some(item_id.clone())))
        })?;
        answer["cuts"] = json!(*lock(&count));
        Ok(answer)
    })
}

/// Shot changes in source seconds as frames on the timeline, inside the clip.
fn shot_times(clip: &plastic_core::model::Item, scenes: &[f64], fps: u32) -> Vec<Time> {
    let plastic_core::model::Content::Video { src_in, speed, .. } = &clip.content else { return vec![] };
    let (from, to) = plastic_core::motion::source_span(*speed, *src_in, clip.start, clip.end, (clip.start, clip.end));
    let (from, to) = (from.min(to), from.max(to));
    let rate = f64::from(speed.rate);
    let edge = Time::of_frame(1, fps);
    let mut times: Vec<_> = scenes.iter().map(|&at| if speed.reverse { to.secs() - at } else { at - from.secs() })
        .filter(|local| local.is_finite() && *local > 0.)
        .map(|local| Time::of_frame((clip.start + Time::from_secs_ms(local / rate)).frame_ceil(fps), fps))
        .filter(|at| *at > clip.start + edge && *at < clip.end - edge).collect();
    times.sort();
    times.dedup();
    times
}

/// A picture of a public web page, added to the library.
fn capture_page(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let url = control::text(params, "url")?.trim().to_owned();
    let (host, ..) = resolve_public_url(&url)?;
    let theme = params["theme"].as_str().unwrap_or("light").to_owned();
    anyhow::ensure!(matches!(theme.as_str(), "light" | "dark"), "Choose light or dark.");
    let full = params["full_page"] == true;
    let dir = session.dir.clone();
    jobs::start(remote, "media", &format!("Picture of {host}"), Some(&session), move |handle| {
        handle.progress(None, "Opening the page on your Mac…");
        let mut args: Vec<OsString> = vec!["capture".into(), "--project".into(), dir.as_os_str().into(), "--theme".into(), theme.into()];
        if full { args.push("--full-page".into()); }
        // A page can send the browser on to this Mac or its network, where the phone has no business.
        args.push("--public-only".into());
        args.extend(["--".into(), url.into()]);
        handle.plastic(&args)
    })
}

/// A preset from the library as an edit: what to change, a time that shows it, and where it went.
struct Preset { op: Op, at: Time, note: Option<String> }

/// The one place where the phone's presets become edits, for the preview and for the edit itself.
fn preset(project: &Project, kind: &str, params: &Value) -> Result<Preset> {
    let at = parse_flicks(&params["at"], Time::ZERO);
    let id = params["preset"].as_str().or(params["kind"].as_str()).or(params["look"].as_str()).unwrap_or_default();
    let selected = params["selected"].as_str();
    let plain = |op, at| Preset { op, at, note: None };
    Ok(match kind {
        "title" => {
            let preset = *browser::TITLES.iter().find(|p| p.name == id).context("Choose a title preset.")?;
            plain(browser::title_insert(project, at, preset), at)
        }
        "transition" => {
            anyhow::ensure!(panels::transition_groups().iter().any(|(_, list)| list.iter().any(|(known, _)| *known == id)), "Choose a supported transition.");
            let (row, at) = if let Some(cut) = params["cut"].as_str() {
                visible_cuts(project).find(|(_, found)| found.incoming.id == cut).map(|(row, found)| (row, found.incoming.start))
                    .context("That cut is no longer there. Choose another one.")?
            } else if let Some((row, _)) = selected.and_then(|item| ops::find(project, item)) {
                (row, at)
            } else {
                // Nothing is selected, so the nearest cut on any track is meant, also under a title.
                visible_cuts(project).min_by_key(|(_, cut)| cut.incoming.start.0.abs_diff(at.0)).map(|(row, _)| (row, at))
                    .context("There is no cut between two clips yet.")?
            };
            let (op, shows) = panels::transition_catalog_edit(project, row, at, Time::from_millis(500), id)
                .context("Move the playhead onto a cut on an unlocked video track, or choose a cut.")?;
            plain(op, shows)
        }
        "grade" => plain(browser::color_grade_layer(project, at).context("Could not add a color grade layer.")?, at),
        "effect" => {
            let made = if let Some(&(_, label)) = crate::shader_ui::BUILT_INS.iter().find(|(known, _)| *known == id) {
                crate::shader_ui::effect_layer(project, at, selected, id, label)
            } else {
                let preset = plastic_core::shader_presets::get(id).context("Choose a supported effect.")?;
                crate::shader_ui::shader_layer(project, at, selected, preset)
            };
            let (op, at, note) = made.context("Select a clip or put the playhead over one.")?;
            Preset { op, at, note: Some(note) }
        }
        "look" => {
            let look = f4_presets::looks("").find(|look| look.id == id).context("Choose a supported color look.")?;
            let ids: Vec<String> = params["items"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect();
            let (op, at, clips) = f4_presets::look_edits(project, &ids, look, at).context(f4_presets::NO_LOOK_TARGET)?;
            let note = if id == "none" { "Look removed".to_owned() } else { format!("{} applied", look.label) };
            Preset { op, at, note: Some(if clips > 1 { format!("{note} on {clips} clips") } else { note }) }
        }
        "layout" => {
            let choice = if id == "dynamic-zoom" { f4_layouts::LayoutChoice::DynamicZoom } else {
                f4_layouts::LayoutChoice::Arrangement(plastic_core::layout::Preset::OPTIONS.iter().map(|&(preset, _)| preset)
                    .find(|preset| serde_json::to_value(preset).is_ok_and(|value| value == id)).context("Choose a supported layout preset.")?)
            };
            let (op, at) = choice.edit(project, at)?;
            plain(op, at)
        }
        _ => anyhow::bail!("Choose a preset."),
    })
}

fn apply_preset(remote: &Arc<Remote>, kind: &str, label: &str, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    session.change_extra(remote, control::text(params, "op")?, label, |current| {
        let made = preset(current, kind, params)?;
        let state = prepare_project_edit(current, &made.op)?;
        Ok((state.project, state.selected, json!({"note": made.note})))
    })
}

#[derive(serde::Deserialize)]
struct PresetQuery { kind: String, id: String, at: i64, item: Option<String>, items: Option<String>, cut: Option<String> }

/// The user's own frame with a preset on it, as the window's Preview button shows it.
async fn get_preset_preview(
    State(remote): State<Arc<Remote>>, AxumPath(project_id): AxumPath<String>, Query(query): Query<PresetQuery>,
) -> axum::response::Response {
    // Each preview starts a renderer. One after the other keeps the Mac usable.
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = TURN.lock().await;
    let drawn = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let session = remote.session(&project_id)?;
        let (project, _) = session.project();
        let items: Vec<_> = query.items.iter().flat_map(|items| items.split(',')).filter(|id| !id.is_empty()).collect();
        let made = preset(&project, &query.kind, &json!({"preset": query.id, "at": query.at, "selected": query.item, "items": items, "cut": query.cut}))?;
        let sample = f4_presets::Sample::new(&project, made.at, &made.op)?;
        let (width, height) = sample.size();
        let rgba = sample.rgba(&session.dir, width, height)?;
        let mut png = Vec::new();
        use image::ImageEncoder as _;
        image::codecs::png::PngEncoder::new(&mut png).write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)?;
        Ok(png)
    }).await;
    match drawn {
        Ok(Ok(png)) => ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], png).into_response(),
        Ok(Err(error)) => http_err(StatusCode::UNPROCESSABLE_ENTITY, format!("{error:#}")),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not draw this preview."),
    }
}

/// A few words in one of this Mac's voices, so a voice can be heard before it is used.
async fn get_voice_sample(AxumPath(voice): AxumPath<String>, headers: HeaderMap) -> axum::response::Response {
    let made = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        let list = list_voices(&json!({"engine": "say"}))?;
        let known = list["voices"].as_array().into_iter().flatten().find(|known| known["name"] == voice.as_str()).context("That voice is no longer on your Mac.")?;
        let file = std::env::temp_dir().join(format!("plastic-voice-{}.m4a", hex::encode(&Sha256::digest(&voice)[..8])));
        if !file.is_file() {
            let words = known["sample"].as_str().filter(|words| !words.is_empty()).unwrap_or("Hello. This is how I sound.");
            let part = file.with_extension(format!("{}.m4a", u5_projects::unique_suffix()));
            let status = Command::new("/usr/bin/say").args(["-v", &voice, "--file-format=m4af", "--data-format=aac", "-o"]).arg(&part)
                .arg("--").arg(words).stdin(Stdio::null()).stderr(Stdio::null()).status();
            match status {
                Ok(status) if status.success() => {
                    if let Err(error) = std::fs::rename(&part, &file) {
                        let _ = std::fs::remove_file(&part);
                        return Err(error.into());
                    }
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(&part);
                    anyhow::bail!("Your Mac could not play this voice.");
                }
                Err(error) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(error.into());
                }
            }
        }
        Ok(file)
    }).await;
    match made {
        Ok(Ok(file)) => files::send(&file, "audio/mp4", &headers).await,
        Ok(Err(error)) => http_err(StatusCode::NOT_FOUND, format!("{error:#}")),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, "Your Mac could not play this voice."),
    }
}

fn parse_flicks(value: &Value, fallback: Time) -> Time {
    value.as_i64().map(|f| Time(f.max(0))).unwrap_or(fallback)
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "media.list" => (|| media_list(remote, control::text(params, "project")?, params))(),
        "media.capabilities" => Ok(capabilities()),
        "media.catalog" => catalog(params),
        "media.details" => (|| media_details(remote, control::text(params, "project")?, control::text(params, "media")?))(),
        "media.voices" => list_voices(params),
        "media.missing" => (|| missing(remote, control::text(params, "project")?))(),
        "media.find_missing" => mac_files::find_missing(remote, params),
        "media.mac_files" => mac_files::list(remote, params),
        "media.import_from_mac" => mac_files::import(remote, params),
        "media.delete_check" => (|| {
            let session = remote.session(control::text(params, "project")?)?;
            // The window refuses before it asks. So does the phone.
            Ok(json!({"refusal": delete_media(&session.project().0, &media_ids(params)?).err().map(|error| format!("{error:#}"))}))
        })(),
        "media.cuts" => (|| cuts(remote, control::text(params, "project")?))(),
        "media.split_scenes" => split_scenes(remote, params),
        "media.capture_page" => capture_page(remote, params),
        "media.stock_search" => run_stock_search(params),
        "media.insights_get" => insights::get(remote, params),
        "media.insights_search" => insights::search(remote, params),
        "media.insights_analyze" => insights::analyze(remote, params),
        "media.reference_inspect" => (|| {
            let url = control::text(params, "url")?.trim();
            let _ = resolve_public_url(url)?;
            if !w2_reference_link::supported_reference(url) {
                let (host, _, path) = parse_https_url(url)?;
                let leaf = path.split(['?', '#']).next().unwrap_or("").rsplit('/').next().filter(|leaf| !leaf.is_empty());
                return Ok(json!({ "url": url, "title": leaf.unwrap_or(&host), "duration": Value::Null, "platform": false }));
            }
            // It can take most of a minute. As a job it can be cancelled, and it holds up no other question.
            let url = url.to_owned();
            jobs::start(remote, "link", "Looking at the link", None, move |handle| {
                let (title, duration, thumbnail) = w2_reference_link::describe(&url, &handle.cancel)?;
                Ok(json!({ "url": url, "title": title, "duration": duration, "thumbnail": thumbnail, "platform": true }))
            })
        })(),
        "media.reference_import" => (|| {
            let project_id = control::text(params, "project")?;
            let url = control::text(params, "url")?.trim().to_owned();
            let _ = resolve_public_url(&url)?;
            let wanted_name = params["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
            let at = (params["place"] == true).then(|| params["at"].as_i64().filter(|&t| t >= 0).map(Time));
            let audio_only = params["audio_only"] == true;
            let max_height = params["max_height"].as_u64();
            anyhow::ensure!(max_height.is_none_or(|height| DOWNLOAD_HEIGHTS.contains(&height)), "Choose a listed picture height.");
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            let title = wanted_name.as_ref().map_or("Downloading link".to_owned(), |name| format!("Downloading {}", short(name)));
            let edited = session.clone();
            jobs::start(remote, "media", &title, Some(&session), move |handle| {
                handle.progress(Some(0.1), "Checking link…");
                let _ = resolve_public_url(&url)?;
                let temp_dir = dir.join("media").join(format!(".dl-{}", u5_projects::unique_suffix()));
                std::fs::create_dir_all(&temp_dir)?;
                let _staged = Staged(temp_dir.clone());
                let is_platform = w2_reference_link::supported_reference(&url);
                let downloaded = if is_platform {
                    handle.progress(Some(0.3), "Downloading video…");
                    let mut args: Vec<OsString> = vec!["download".into(), "--out".into(), temp_dir.as_os_str().into()];
                    if audio_only { args.push("--audio-only".into()); }
                    if let Some(height) = max_height { args.extend(["--max-height".into(), height.to_string().into()]); }
                    args.extend(["--".into(), url.clone().into()]);
                    let res = handle.plastic(&args)?;
                    let file_str = res["files"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str())
                        .context("Download did not return a file.")?;
                    PathBuf::from(file_str).canonicalize()?
                } else {
                    handle.progress(Some(0.3), "Downloading file…");
                    let raw_leaf = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("download");
                    let clean = upload::clean_filename(raw_leaf);
                    let dest = temp_dir.join(&clean);
                    let _ = download_direct_safe(&url, &dest, MAX_DOWNLOAD_BYTES, &handle.cancel)?;
                    dest.canonicalize()?
                };
                anyhow::ensure!(downloaded.starts_with(temp_dir.canonicalize()?), "Download did not return a file.");
                let info = probe::probe_untrusted(&downloaded).context("The link is not a video, sound or image file")?;
                // Many links end without a file type, and the file's own content knows better anyway.
                let (ext, _) = upload::extension_for_probe(&info, downloaded.file_name().and_then(|name| name.to_str()).unwrap_or_default())?;
                let named = downloaded.with_extension(ext);
                std::fs::rename(&downloaded, &named).context("Name the downloaded file")?;
                let mut kept = upload::Unsaved(upload::take_into_project(&dir, &named, &handle.cancel,
                    || handle.progress(Some(0.7), "Converting media…"))?);
                let final_path = kept.0.canonicalize()?;
                let kind = upload::media_kind(&probe::probe_untrusted(&final_path)?)?;
                let name = wanted_name.unwrap_or_else(|| final_path.file_name().map_or("Download".into(), |n| n.to_string_lossy().into_owned()));
                let media = Media { name, path: upload::stored_path(&dir, &final_path)?, kind };
                let added = Mutex::new(String::new());
                let mut answer = handle.edit(&edited, "Download media (iPhone)", |current| {
                    let mut next = current.clone();
                    let (id, item) = upload::add_media(&mut next, media.clone(), at.map(|at| at.unwrap_or_else(|| current.duration())))?;
                    *lock(&added) = id;
                    Ok((next, item))
                })?;
                kept.0 = PathBuf::new();
                answer["media_id"] = json!(*lock(&added));
                Ok(answer)
            })
        })(),
        "media.generate_image" => (|| {
            let project_id = control::text(params, "project")?;
            let prompt = control::text(params, "prompt")?.trim().to_owned();
            anyhow::ensure!(!prompt.is_empty(), "Describe the image first.");
            anyhow::ensure!(prompt.len() <= 32 * 1024, "Shorten the prompt to 32 KB.");
            let start = params["start"].as_f64().unwrap_or(0.0);
            anyhow::ensure!(start.is_finite() && start >= 0.0, "Choose a valid timeline time.");
            let duration = params["duration"].as_f64().unwrap_or(5.0);
            anyhow::ensure!(duration.is_finite() && (1.0..=60.0).contains(&duration), "Choose a duration between 1 and 60 seconds.");
            let aspect = params["aspect"].as_str().filter(|a| !a.is_empty() && *a != "Project").map(str::to_owned);
            if let Some(ref a) = aspect {
                anyhow::ensure!(u4_generation::ASPECTS.contains(&a.as_str()), "Choose a supported frame shape.");
            }
            let session = remote.session(project_id)?;
            let ref_media = params["reference_media"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            if let Some(ref mid) = ref_media {
                anyhow::ensure!(!mid.starts_with('-'), "Invalid reference media ID.");
                let (project, _) = session.project();
                anyhow::ensure!(project.media.contains_key(mid), "The reference image is no longer in this project.");
            }
            let dir = session.dir.clone();
            let busy = image_turn(project_id, &dir)?;
            jobs::start(remote, "media", &format!("Image: {}", short(&prompt)), Some(&session), move |handle| {
                let _busy = busy;
                let mut args: Vec<OsString> = vec![
                    "generate".into(), "image".into(), dir.as_os_str().into(),
                    "--start".into(), start.to_string().into(),
                    "--duration".into(), duration.to_string().into(),
                ];
                if let Some(a) = aspect { args.push("--aspect".into()); args.push(a.into()); }
                if let Some(mid) = ref_media { args.push("--image".into()); args.push(mid.into()); }
                args.push("--".into());
                args.push(prompt.into());
                handle.plastic(&args)
            })
        })(),
        "media.generate_voice" => (|| {
            let project_id = control::text(params, "project")?;
            let text = control::text(params, "text")?.trim().to_owned();
            anyhow::ensure!(!text.is_empty(), "Enter the narration script.");
            anyhow::ensure!(text.len() <= 10 * 1024, "Shorten the script to 10 KB.");
            let at = params["at"].as_f64().unwrap_or(0.0);
            anyhow::ensure!(at.is_finite() && at >= 0.0, "Choose a valid timeline time.");
            let engine = params["engine"].as_str().unwrap_or("say").to_owned();
            anyhow::ensure!(matches!(engine.as_str(), "say" | "elevenlabs"), "Choose say or elevenlabs.");
            if engine == "elevenlabs" {
                anyhow::ensure!(env_nonempty("ELEVENLABS_API_KEY") || keychain_has("elevenlabs-api-key"),
                    "No ElevenLabs key is set up on your Mac.");
            }
            let voice = params["voice"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
            if let Some(ref v) = voice {
                anyhow::ensure!(v.len() <= 120 && !v.starts_with('-'), "Invalid voice selection.");
            }
            let captions = params["captions"].as_bool().unwrap_or(false);
            let speed = params["speed"].as_f64();
            let stability = params["stability"].as_f64();
            let style = params["style"].as_f64();
            if let Some(s) = speed { anyhow::ensure!((0.7..=1.2).contains(&s), "Speed must be between 0.7 and 1.2."); }
            if let Some(s) = stability { anyhow::ensure!((0.0..=1.0).contains(&s), "Stability must be between 0 and 1."); }
            if let Some(s) = style { anyhow::ensure!((0.0..=1.0).contains(&s), "Style must be between 0 and 1."); }
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            jobs::start(remote, "media", "Generating voice", Some(&session), move |handle| {
                let mut args: Vec<OsString> = vec![
                    "voice".into(), dir.as_os_str().into(),
                    "--at".into(), at.to_string().into(),
                    "--engine".into(), engine.clone().into(),
                ];
                if let Some(v) = voice { args.push("--voice".into()); args.push(v.into()); }
                if captions { args.push("--captions".into()); }
                if engine == "elevenlabs" {
                    if let Some(s) = speed { args.push("--speed".into()); args.push(s.to_string().into()); }
                    if let Some(s) = stability { args.push("--stability".into()); args.push(s.to_string().into()); }
                    if let Some(s) = style { args.push("--style".into()); args.push(s.to_string().into()); }
                }
                args.push("--".into());
                args.push(text.into());
                handle.plastic(&args)
            })
        })(),
        "media.generate_sfx" => (|| {
            let project_id = control::text(params, "project")?;
            let kind = control::text(params, "kind")?.to_owned();
            anyhow::ensure!(SFX_KINDS.contains(&kind.as_str()), "Choose whoosh, riser, hit, click, pop or ding.");
            let at = params["at"].as_f64().unwrap_or(0.0);
            anyhow::ensure!(at.is_finite() && at >= 0.0, "Choose a valid timeline time.");
            let duration = params["duration"].as_f64();
            if let Some(d) = duration { anyhow::ensure!(d.is_finite() && (0.05..=30.0).contains(&d), "Duration must be between 0.05 and 30 seconds."); }
            let volume = params["volume"].as_u64().unwrap_or(80).min(200);
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            jobs::start(remote, "media", &format!("Adding {kind}"), Some(&session), move |handle| {
                let mut args: Vec<OsString> = vec![
                    "sfx".into(), dir.as_os_str().into(), kind.into(),
                    "--at".into(), at.to_string().into(),
                    "--volume".into(), volume.to_string().into(),
                ];
                if let Some(d) = duration { args.push("--duration".into()); args.push(d.to_string().into()); }
                handle.plastic(&args)
            })
        })(),
        "media.generate_music" => (|| {
            let project_id = control::text(params, "project")?;
            let mood = control::text(params, "mood")?.to_owned();
            anyhow::ensure!(MUSIC_MOODS.contains(&mood.as_str()), "Choose calm, upbeat or tense.");
            let from = params["from"].as_f64().unwrap_or(0.0);
            anyhow::ensure!(from.is_finite() && from >= 0.0, "Choose a valid start time.");
            let to = params["to"].as_f64();
            if let Some(t) = to { anyhow::ensure!(t.is_finite() && t > from && t - from <= 3600.0, "End must be after start (max 1 hour)."); }
            let bpm = params["bpm"].as_f64();
            if let Some(b) = bpm { anyhow::ensure!(b.is_finite() && (40.0..=220.0).contains(&b), "Tempo must be between 40 and 220 BPM."); }
            let volume = params["volume"].as_u64().unwrap_or(25).min(200);
            let under_speech = params["under_speech"] == true;
            let replace = params["replace"] == true;
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            let edited = session.clone();
            jobs::start(remote, "media", &format!("Adding {mood} music"), Some(&session), move |handle| {
                let mut args: Vec<OsString> = vec![
                    "music".into(), dir.as_os_str().into(), mood.into(),
                    "--from".into(), from.to_string().into(),
                    "--volume".into(), volume.to_string().into(),
                ];
                if let Some(t) = to { args.push("--to".into()); args.push(t.to_string().into()); }
                if let Some(b) = bpm { args.push("--bpm".into()); args.push(b.to_string().into()); }
                let mut added = handle.plastic(&args)?;
                if replace {
                    // The new music is there, so the old one can go. If that fails both play, and the answer says so.
                    let cleared = handle.edit(&edited, "Replace the music", |current| {
                        let mut next = current.clone();
                        upload::clear_music(&mut next, Time::from_secs_ms(from), added["item"].as_str())?;
                        Ok((next, None))
                    });
                    added["replaced"] = json!(cleared.is_ok());
                }
                let track = added["track"].as_str().map(OsString::from);
                if let Some(track) = track.filter(|_| under_speech) {
                    handle.progress(None, "Making room for speech…");
                    // If that fails, the music itself is there, and that was the wish.
                    let quieter = handle.plastic(&["audio".into(), "duck".into(), dir.as_os_str().into(), "--music".into(), track]);
                    added["under_speech"] = json!(quieter.is_ok());
                }
                Ok(added)
            })
        })(),
        "media.download_clip" => (|| {
            let project_id = control::text(params, "project")?;
            let item_id = control::text(params, "item")?;
            let session = remote.session(project_id)?;
            let (project, _) = session.project();
            let (row, col) = ops::find(&project, item_id).context("That clip is no longer on the timeline.")?;
            let item = &project.tracks[row].items[col];
            let save = crate::w2_media_save::MediaSave::clip(&project, &session.dir, item)
                .context("This clip has no downloadable source file.")?;
            let filename = upload::clean_filename(&save.filename());
            let dir = remote.state.join("downloads");
            std::fs::create_dir_all(&dir)?;
            let needed = item.content.media()
                .and_then(|mid| project.media_path(&session.dir, mid))
                .and_then(|p| p.metadata().ok())
                .map_or(0, |m| m.len());
            upload::ensure_space(&dir, needed)?;
            let token = u5_projects::unique_suffix();
            let out_path = dir.join(format!("{token}-{filename}"));
            let pid = project_id.to_owned();
            jobs::start(remote, "media", &format!("Preparing {filename}"), Some(&session), move |handle| {
                handle.progress(Some(0.3), "Exporting clip range…");
                save.write(&out_path)?;
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
                register_download_token(token.clone(), pid.clone(), out_path, filename.clone(), now);
                Ok(json!({
                    "token": token,
                    "filename": filename,
                    "url": format!("/v1/projects/{pid}/downloads/{token}"),
                }))
            })
        })(),
        "media.replace_candidates" => (|| {
            let project_id = control::text(params, "project")?;
            let item_id = control::text(params, "item")?;
            let session = remote.session(project_id)?;
            let (project, _) = session.project();
            let (row, col) = ops::find(&project, item_id).context("That clip is no longer on the timeline.")?;
            let item = &project.tracks[row].items[col];
            if let Some(refusal) = w2_replace_clip::refusal(&project, item) { anyhow::bail!(refusal); }
            let candidates: Vec<_> = project.media.iter()
                .filter_map(|(id, media)| {
                    let (start, end) = crate::w2_replace_clip::range_for(item, &media.kind, Time::ZERO)?;
                    let exists = project.media_path(&session.dir, id).is_some_and(|p| p.is_file());
                    if !exists { return None; }
                    let duration = match media.kind {
                        MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => duration.0,
                        _ => 0,
                    };
                    Some(json!({ "id": id, "name": media.name, "kind": media_kind_str(&media.kind), "duration": duration, "needed": (end - start).0 }))
                }).collect();
            Ok(json!({ "candidates": candidates }))
        })(),
        "edit.media.insert" => (|| {
            let project_id = control::text(params, "project")?;
            let op_id = control::text(params, "op")?;
            let media_id = control::text(params, "media")?.to_owned();
            let session = remote.session(project_id)?;
            session.change_extra(remote, op_id, "Insert media (iPhone)", move |current| {
                let mut next = current.clone();
                let media = next.media.get(&media_id).cloned().context("That media item is no longer in the project.")?;
                let at = parse_flicks(&params["at"], next.duration());
                let fps = next.canvas.fps;
                let has_audio = matches!(media.kind, MediaKind::Video { has_audio: true, .. });
                let (selected, over) = magnet::place(&mut next, &media_id, media, at, fps)?;
                let note = if over {
                    Some(if has_audio { "Added over the video, without its sound." } else { "Added over the video." })
                } else {
                    None
                };
                Ok((next, selected, note.map_or_else(|| json!({}), |note| json!({"note": note}))))
            })
        })(),
        "edit.media.delete" => (|| {
            let ids = media_ids(params)?;
            let session = remote.session(control::text(params, "project")?)?;
            session.change(remote, control::text(params, "op")?, "Delete media (iPhone)", |current| Ok((delete_media(current, &ids)?, None)))
        })(),
        "edit.media.relink" => mac_files::relink(remote, params),
        "edit.media.replace" => (|| {
            let project_id = control::text(params, "project")?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let media_id = control::text(params, "media")?.to_owned();
            let start = Time(params["start"].as_i64().unwrap_or(0).max(0));
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            session.change(remote, op_id, "Replace clip (iPhone)", move |current| {
                let (row, col) = ops::find(current, &item_id).context("That clip is no longer on the timeline.")?;
                let original = current.tracks[row].items[col].clone();
                if let Some(refusal) = w2_replace_clip::refusal(current, &original) { anyhow::bail!(refusal); }
                let media = current.media.get(&media_id).context("Replacement media is no longer in the project.")?;
                anyhow::ensure!(current.media_path(&dir, &media_id).is_some_and(|p| p.is_file()), "Replacement media is missing.");
                let (s, e) = crate::w2_replace_clip::range_for(&original, &media.kind, start)
                    .context("Not enough source remains after this point.")?;
                let mut next = current.clone();
                anyhow::ensure!(
                    crate::w2_replace_clip::replacement_content(&mut next.tracks[row].items[col].content, media_id.clone(), s, e, &media.kind),
                    "This clip cannot be replaced because its audio is detached."
                );
                Ok((next, Some(item_id.clone())))
            })
        })(),
        "edit.media.remove_missing" => (|| {
            let project_id = control::text(params, "project")?;
            let op_id = control::text(params, "op")?;
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            session.change(remote, op_id, "Remove missing media (iPhone)", move |current| {
                let missing = w2_project_recovery::missing_media(current, &dir)?;
                anyhow::ensure!(!missing.is_empty(), "No missing media to remove.");
                let next = w2_project_recovery::without_missing(current, &missing)?;
                Ok((next, None))
            })
        })(),
        "edit.media.title_add" => apply_preset(remote, "title", "Add title (iPhone)", params),
        "edit.media.transition_apply" => apply_preset(remote, "transition", "Apply transition (iPhone)", params),
        "edit.media.grade_layer" => apply_preset(remote, "grade", "Add color grade (iPhone)", params),
        "edit.media.effect_apply" => apply_preset(remote, "effect", "Add effect (iPhone)", params),
        "edit.media.look_apply" => apply_preset(remote, "look", "Apply color look (iPhone)", params),
        "edit.media.layout_apply" => apply_preset(remote, "layout", "Apply layout (iPhone)", params),
        "edit.media.slot_fill" => (|| {
            let project_id = control::text(params, "project")?;
            let op_id = control::text(params, "op")?;
            let layout = control::text(params, "layout")?.to_owned();
            let slot = params["slot"].as_u64().context("slot is missing")? as usize;
            let media_id = control::text(params, "media")?.to_owned();
            let session = remote.session(project_id)?;
            let dir = session.dir.clone();
            session.change(remote, op_id, "Fill layout slot (iPhone)", move |current| {
                anyhow::ensure!(current.media_path(&dir, &media_id).is_some_and(|path| path.is_file()),
                    "This file is missing. Find it in Media first.");
                let target = crate::f4_layouts::SlotTarget { layout: layout.clone(), index: slot };
                let Some(op) = crate::f4_layouts::fill_slot(current, &target, &media_id)? else {
                    return Ok((current.clone(), Some(layout.clone())));
                };
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, state.selected))
            })
        })(),
        _ => return None,
    })
}

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/projects/{id}/poster", get(get_project_poster))
        .route("/v1/projects/{id}/media/{media}/poster", get(get_media_poster))
        .route("/v1/projects/{id}/media/{media}/strip", get(get_media_strip))
        .route("/v1/projects/{id}/media/{media}/wave", get(get_media_wave))
        .route("/v1/projects/{id}/media/{media}/file", get(get_media_file))
        .route("/v1/projects/{id}/downloads/{token}", get(get_clip_download))
        .route("/v1/projects/{id}/preset", get(get_preset_preview))
        .route("/v1/voices/{voice}/sample", get(get_voice_sample))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_blocks_loopback_private_and_mapped_addresses() {
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(172, 16, 1, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0))));
        assert!(!is_public_ip(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)));
        assert!(!is_public_ip(IpAddr::V6(std::net::Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V6(std::net::Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1))));
        for hidden in ["2002:c0a8:0101::1", "64:ff9b::10.0.0.1", "2001:0:4136:e378:8000:63bf:3fff:fdd2"] {
            assert!(!is_public_ip(hidden.parse().unwrap()), "{hidden}");
        }
        let mapped_loopback = IpAddr::V6(Ipv4Addr::new(127, 0, 0, 1).to_ipv6_mapped());
        assert!(!is_public_ip(mapped_loopback));
        assert!(is_public_ip(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))));
    }

    #[test]
    fn parse_and_resolve_rejects_file_http_and_local_urls() {
        assert!(parse_https_url("file:///etc/passwd").is_err());
        assert!(parse_https_url("http://example.com/a.mp4").is_err());
        assert!(parse_https_url("https://user:pass@example.com/a.mp4").is_err());
        assert!(resolve_public_url("https://127.0.0.1/a.mp4").is_err());
        assert!(resolve_public_url("https://localhost/a.mp4").is_err());
        assert!(resolve_public_url("https://my-mac.local/a.mp4").is_err());
        assert!(resolve_public_url("https://192.168.1.1/a.mp4").is_err());
        assert!(resolve_public_url("https://[::1]/a.mp4").is_err());
    }

    #[test]
    fn redirect_resolution_blocks_downgrade_and_preserves_origin() {
        assert_eq!(resolve_redirect("https://example.com/a/b.mp4", "/c.mp4").unwrap(), "https://example.com/c.mp4");
        assert_eq!(resolve_redirect("https://example.com/a/b.mp4", "c.mp4").unwrap(), "https://example.com/a/c.mp4");
        assert!(resolve_redirect("https://example.com/a", "http://example.com/b").is_err());
        assert!(resolve_redirect("https://example.com/a", "file:///etc/passwd").is_err());
    }

    fn clip(id: &str, from: i64, to: i64) -> Value {
        json!({"id": id, "name": id, "start": Time::from_millis(from).0, "end": Time::from_millis(to).0, "type": "video", "media": "film",
            "src_in": 0, "look": plastic_core::model::Look::default(), "speed": {"rate": 1.0}, "audio": null})
    }

    /// A title track on top, then two clips that meet at 2 s and two that meet at 6 s.
    fn film() -> Project {
        let mut project = crate::tests::project();
        let mut titles = project.tracks[0].clone();
        titles.id = "titles".into();
        titles.items.clear();
        let film = &mut project.tracks[0].items;
        *film = [clip("a", 0, 2000), clip("b", 2000, 6000), clip("c", 6000, 9000)].map(|item| serde_json::from_value(item).unwrap()).into();
        project.tracks.insert(0, titles);
        project.media.insert("film".into(), Media { name: "Film.mov".into(), path: "film.mov".into(), kind: MediaKind::Video {
            duration: Time::from_millis(20_000), width: 1920, height: 1080, has_audio: false } });
        project
    }

    fn touched(op: &Op) -> Vec<String> {
        let Op::Batch { ops } = op else { panic!("a batch") };
        ops.iter().filter_map(|op| match op { Op::Patch { item, .. } => Some(item.clone()), _ => None }).collect()
    }

    #[test]
    fn a_transition_finds_the_cut_under_a_title_track() {
        let project = film();
        let ask = |params: Value| preset(&project, "transition", &params);
        let near = ask(json!({"preset": "dissolve", "at": Time::from_millis(2100).0})).unwrap();
        assert_eq!(touched(&near.op), ["a", "b"]);
        let chosen = ask(json!({"preset": "dissolve", "at": 0, "cut": "c"})).unwrap();
        assert_eq!(touched(&chosen.op), ["b", "c"], "a chosen cut wins over the playhead");
        assert!(ask(json!({"preset": "dissolve", "at": Time::from_millis(4000).0})).is_err(), "too far from both cuts");
        assert!(ask(json!({"preset": "no-such", "at": 0})).is_err());
        assert_eq!(visible_cuts(&project).map(|(row, _)| row).collect::<Vec<_>>(), [1, 1]);
    }

    #[test]
    fn shots_become_frames_inside_the_clip() {
        let mut item: plastic_core::model::Item = serde_json::from_value(clip("a", 1000, 5000)).unwrap();
        let seconds = |item: &_, scenes: &[f64]| shot_times(item, scenes, 60).into_iter().map(Time::secs).collect::<Vec<_>>();
        assert_eq!(seconds(&item, &[0., 1., 1., 3.5, 4., 9.]), [2., 4.5]);
        let plastic_core::model::Content::Video { speed, .. } = &mut item.content else { unreachable!() };
        speed.rate = 2.;
        assert_eq!(seconds(&item, &[4.]), [3.], "twice as fast");
        let plastic_core::model::Content::Video { speed, .. } = &mut item.content else { unreachable!() };
        speed.reverse = true;
        assert_eq!(seconds(&item, &[2.]), [4.], "backwards, from 8 s down to 0 s");
    }

    #[test]
    fn a_used_file_is_not_deleted_and_the_reason_names_a_clip() {
        let mut project = film();
        let error = delete_media(&project, &["film".into()]).unwrap_err().to_string();
        assert_eq!(error, "3 clips use \"Film.mov\", such as \"a\". Delete those clips first.");
        project.tracks[1].items.clear();
        assert!(delete_media(&project, &["film".into()]).unwrap().media.is_empty());
    }

    #[test]
    fn work_that_runs_once_can_start_again_when_it_ends() {
        let first = Busy::take("test".into(), "busy").unwrap();
        assert!(Busy::take("test".into(), "busy").is_err());
        drop(first);
        assert!(Busy::take("test".into(), "busy").is_ok());
    }

    #[test]
    fn the_catalogue_knows_the_words_of_the_window() {
        for (kind, word) in [("effects", "shader"), ("effects", "effect"), ("layouts", "camera"), ("layouts", "screen")] {
            let found = catalog(&json!({"kind": kind, "search": word})).unwrap();
            let list = if kind == "effects" { &found["effects"]["shaders"] } else { &found["layouts"] };
            assert!(!list.as_array().unwrap().is_empty(), "{word}");
        }
        assert_eq!(catalog(&json!({"kind": "layouts", "search": "motion"})).unwrap()["dynamic_zoom"], true);
        assert_eq!(catalog(&json!({"kind": "effects", "search": "wheels"})).unwrap()["grade_layer"], true);
    }

    #[test]
    fn url_with_redirect_to_loopback_is_rejected_before_fetch() {
        let target = resolve_redirect("https://example.com/start", "https://127.0.0.1:8080/secret").unwrap();
        assert!(resolve_public_url(&target).is_err());
    }

    #[test]
    fn download_tokens_are_capped_and_evict_oldest_files() {
        let dir = crate::PreviewCache::new(true).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let first_path = dir.path.join("oldest.mp4");
        std::fs::write(&first_path, b"old").unwrap();
        register_download_token("tok-oldest".into(), "p".into(), first_path.clone(), "oldest.mp4".into(), now - 100);
        for i in 0..MAX_DOWNLOAD_TOKENS {
            let p = dir.path.join(format!("f-{i}.mp4"));
            std::fs::write(&p, b"x").unwrap();
            register_download_token(format!("tok-{i}"), "p".into(), p, format!("f-{i}.mp4"), now);
        }
        assert!(lock(download_tokens()).len() <= MAX_DOWNLOAD_TOKENS);
        assert!(!first_path.exists());
    }

    #[test]
    fn apply_preset_retry_preserves_note_and_dash_reference_media_is_rejected() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("demo.plastic");
        let mut project = film();
        project.media.insert("-evil".into(), Media {
            name: "Evil".into(), path: "evil.png".into(), kind: MediaKind::Image { width: 100, height: 100 },
        });
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(session::Session::open("p", &dir).unwrap());
        lock(&remote.sessions).insert("p".into(), session);

        let params = json!({"project": "p", "op": "op-look-retry-1", "preset": "warm", "items": ["a"], "at": 0});
        let first = apply_preset(&remote, "look", "Apply look", &params).unwrap();
        let second = apply_preset(&remote, "look", "Apply look", &params).unwrap();
        assert_eq!(first["note"], second["note"]);
        assert!(second["note"].as_str().is_some_and(|n| !n.is_empty()));

        let err = call(&remote, "media.generate_image", &json!({
            "project": "p", "prompt": "a cat", "reference_media": "-evil",
        })).unwrap().unwrap_err();
        assert!(err.to_string().contains("Invalid reference media"));
    }

    #[test]
    fn insert_over_video_mentions_muted_sound_only_for_audible_video() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("insert-note.plastic");
        let mut project = film();
        project.media.insert("still".into(), Media {
            name: "Photo.png".into(), path: "photo.png".into(), kind: MediaKind::Image { width: 100, height: 100 },
        });
        project.media.insert("talk".into(), Media {
            name: "Talk.mov".into(), path: "talk.mov".into(), kind: MediaKind::Video {
                duration: Time::from_millis(2000), width: 1920, height: 1080, has_audio: true,
            },
        });
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(session::Session::open("p", &dir).unwrap());
        lock(&remote.sessions).insert("p".into(), session);

        let still_res = call(&remote, "edit.media.insert", &json!({
            "project": "p", "op": "op-insert-still-1", "media": "still", "at": 0,
        })).unwrap().unwrap();
        assert_eq!(still_res["note"], json!("Added over the video."));

        let talk_res = call(&remote, "edit.media.insert", &json!({
            "project": "p", "op": "op-insert-talk-1", "media": "talk", "at": 0,
        })).unwrap().unwrap();
        assert_eq!(talk_res["note"], json!("Added over the video, without its sound."));
    }
}
