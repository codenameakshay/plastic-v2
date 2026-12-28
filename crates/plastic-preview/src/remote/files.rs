//! Sends a file the Mac chose, in pieces, so a phone can resume and a large file never fills memory.
use axum::{body::Body, http::{HeaderMap, StatusCode, header}, response::{IntoResponse, Response}};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// Reads one `bytes=` range. `None` means the whole file.
fn range(headers: &HeaderMap, total: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = headers.get(header::RANGE).and_then(|value| value.to_str().ok()).and_then(|value| value.trim().strip_prefix("bytes=")) else {
        return Ok(None);
    };
    let (start, end) = spec.split_once('-').filter(|_| !spec.contains(',')).ok_or(())?;
    let (start, end) = if start.is_empty() {
        (total.saturating_sub(end.parse::<u64>().map_err(|_| ())?), total.checked_sub(1).ok_or(())?)
    } else {
        let last = total.checked_sub(1).ok_or(())?;
        (start.parse().map_err(|_| ())?, if end.is_empty() { last } else { end.parse::<u64>().map_err(|_| ())?.min(last) })
    };
    if start > end || start >= total { return Err(()); }
    Ok(Some((start, end)))
}

pub(super) async fn send(path: &Path, content_type: &str, headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else { return StatusCode::NOT_FOUND.into_response() };
    let Ok(meta) = file.metadata().await else { return StatusCode::NOT_FOUND.into_response() };
    if !meta.is_file() { return StatusCode::NOT_FOUND.into_response(); }
    let total = meta.len();
    // iOS resumes a download only when it can tell that the file is still the same one.
    let changed = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_nanos());
    let tag = format!("\"{changed:x}-{total:x}\"");
    let common = [(header::CONTENT_TYPE, content_type.to_owned()), (header::ACCEPT_RANGES, "bytes".into()), (header::ETAG, tag.clone())];
    let same = headers.get(header::IF_RANGE).is_none_or(|wanted| wanted.as_bytes() == tag.as_bytes());
    match if same { range(headers, total) } else { Ok(None) } {
        Ok(None) => (common, [(header::CONTENT_LENGTH, total.to_string())], Body::from_stream(ReaderStream::new(file))).into_response(),
        Ok(Some((start, end))) => {
            if file.seek(std::io::SeekFrom::Start(start)).await.is_err() { return StatusCode::INTERNAL_SERVER_ERROR.into_response(); }
            let length = end - start + 1;
            (StatusCode::PARTIAL_CONTENT, common,
                [(header::CONTENT_LENGTH, length.to_string()), (header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}"))],
                Body::from_stream(ReaderStream::new(file.take(length)))).into_response()
        }
        Err(()) => (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{total}"))]).into_response(),
    }
}

#[cfg(test)]
#[test]
fn ranges_are_clamped_and_bad_ones_refused() {
    let ask = |text: &str, total| {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, text.parse().unwrap());
        range(&headers, total)
    };
    assert_eq!(range(&HeaderMap::new(), 100), Ok(None));
    assert_eq!(ask("bytes=0-9", 100), Ok(Some((0, 9))));
    assert_eq!(ask("bytes=50-", 100), Ok(Some((50, 99))));
    assert_eq!(ask("bytes=-10", 100), Ok(Some((90, 99))));
    assert_eq!(ask("bytes=0-500", 100), Ok(Some((0, 99))));
    for bad in ["bytes=100-120", "bytes=9-3", "bytes=0-1,5-6", "bytes=x-"] { assert_eq!(ask(bad, 100), Err(()), "{bad}"); }
    assert_eq!(ask("bytes=0-", 0), Err(()));
}

#[cfg(test)]
#[tokio::test]
async fn a_download_resumes_only_while_the_file_is_the_same() {
    let path = std::env::temp_dir().join(format!("plastic-send-{}", std::process::id()));
    std::fs::write(&path, b"0123456789").unwrap();
    let first = send(&path, "text/plain", &HeaderMap::new()).await;
    let tag = first.headers()[header::ETAG].clone();
    let ask = |tag: axum::http::HeaderValue| {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, "bytes=4-".parse().unwrap());
        headers.insert(header::IF_RANGE, tag);
        headers
    };
    let rest = send(&path, "text/plain", &ask(tag.clone())).await;
    assert_eq!(rest.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(&axum::body::to_bytes(rest.into_body(), 100).await.unwrap()[..], b"456789");
    std::fs::write(&path, b"another file").unwrap();
    assert_eq!(send(&path, "text/plain", &ask(tag)).await.status(), StatusCode::OK, "a changed file starts over");
    std::fs::remove_file(path).unwrap();
}
