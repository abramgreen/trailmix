//! `media://` protocol: serves thumbnails, videos and photos to the window
//! with proper HTTP range support so <video> can stream and seek.
//! Only files inside the allowed folders (cache, library) are served.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use tauri::http::{header, Request, Response, StatusCode};

/// Largest slice returned for an open-ended range request.
const CHUNK: u64 = 4 << 20;

pub struct Roots(Vec<PathBuf>);

impl Roots {
    pub fn new(dirs: &[&Path]) -> Self {
        Self(
            dirs.iter()
                .map(|d| {
                    let _ = std::fs::create_dir_all(d);
                    std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf())
                })
                .collect(),
        )
    }

    fn allows(&self, path: &Path) -> bool {
        self.0.iter().any(|root| path.starts_with(root))
    }
}

pub fn handle(roots: &Roots, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match serve(roots, req) {
        Ok(r) => r,
        Err(status) => {
            log::warn!("media request {} -> {status}", req.uri().path());
            Response::builder().status(status).body(vec![]).unwrap()
        }
    }
}

fn serve(roots: &Roots, req: &Request<Vec<u8>>) -> Result<Response<Vec<u8>>, StatusCode> {
    let raw = req.uri().path().trim_start_matches('/');
    let decoded = percent_decode_str(raw).decode_utf8().map_err(|_| StatusCode::BAD_REQUEST)?;
    let path = std::fs::canonicalize(decoded.as_ref()).map_err(|_| StatusCode::NOT_FOUND)?;
    if !roots.allows(&path) {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut file = File::open(&path).map_err(|_| StatusCode::NOT_FOUND)?;
    let len = file.metadata().map_err(|_| StatusCode::NOT_FOUND)?.len();
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    };
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-cache");

    let range = req
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_range(v, len));
    match range {
        None if req.headers().contains_key(header::RANGE) => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(vec![])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR),
        None => {
            let mut body = Vec::with_capacity(len as usize);
            file.read_to_end(&mut body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            builder
                .header(header::CONTENT_LENGTH, len)
                .body(body)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
        Some((start, end)) => {
            let mut body = vec![0; (end - start + 1) as usize];
            file.seek(SeekFrom::Start(start)).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            file.read_exact(&mut body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            builder
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
                .header(header::CONTENT_LENGTH, body.len())
                .body(body)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Parses a single `bytes=a-b`, `bytes=a-` or `bytes=-n` range.
fn parse_range(value: &str, len: u64) -> Option<(u64, u64)> {
    let spec = value.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    if len == 0 {
        return None;
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (len.saturating_sub(n), len - 1)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() {
            start.saturating_add(CHUNK - 1)
        } else {
            b.parse().ok()?
        };
        (start, end.min(len - 1))
    };
    (start <= end && start < len).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=0-", 10 << 20), Some((0, CHUNK - 1)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=90-200", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("items=0-1", 100), None);
    }
}
