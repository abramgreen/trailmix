//! ffprobe / ffmpeg wrappers: probing, choosing a recipe, thumbnails, and
//! getting a playable MP4 into the cache (copy or remux for H.264 sources).

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::watch,
};

use crate::proc;

pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// Bundled copy first, then the dev checkout's copy, then PATH.
    pub fn locate(resource_dir: Option<PathBuf>) -> Self {
        let mut dirs = vec![];
        if let Some(dir) = resource_dir {
            dirs.push(dir.join("ffmpeg"));
        }
        if cfg!(debug_assertions) {
            dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/ffmpeg/bin"));
        }
        for dir in dirs {
            if dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file() {
                return Self { ffmpeg: dir.join("ffmpeg.exe"), ffprobe: dir.join("ffprobe.exe") };
            }
        }
        log::warn!("bundled ffmpeg not found; falling back to PATH");
        Self { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into() }
    }
}

#[derive(Debug)]
pub enum RunError {
    Cancelled,
    Failed(String),
}

impl From<std::io::Error> for RunError {
    fn from(e: std::io::Error) -> Self {
        RunError::Failed(e.to_string())
    }
}

/// Resolves when the session is cancelled (or dropped).
pub async fn cancelled(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}

// ---------------------------------------------------------------- probe

#[derive(Debug, Clone)]
pub struct Probe {
    pub format: String,
    pub duration: Option<f64>,
    pub video: Option<VideoStream>,
    pub audio_codec: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VideoStream {
    pub codec: String,
    pub pix_fmt: String,
    pub profile: String,
}

pub async fn probe(tools: &Tools, input: &Path) -> Result<Probe, String> {
    let mut cmd = proc::command(&tools.ffprobe);
    cmd.args(["-v", "error", "-of", "json", "-show_streams", "-show_format"])
        .arg(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("could not start ffprobe: {e}"))?;
    proc::adopt(&child);
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| "ffprobe timed out".to_string())?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    Ok(parse_probe(&json))
}

fn parse_probe(json: &Value) -> Probe {
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let streams = json.get("streams").and_then(Value::as_array).cloned().unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| {
            str_of(s, "codec_type") == "video"
                && s.pointer("/disposition/attached_pic").and_then(Value::as_i64) != Some(1)
        })
        .map(|s| VideoStream {
            codec: str_of(s, "codec_name"),
            pix_fmt: str_of(s, "pix_fmt"),
            profile: str_of(s, "profile"),
        });
    let audio_codec = streams
        .iter()
        .find(|s| str_of(s, "codec_type") == "audio")
        .map(|s| str_of(s, "codec_name"));
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let duration = format
        .get("duration")
        .and_then(Value::as_str)
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    Probe { format: str_of(&format, "format_name"), duration, video, audio_codec }
}

// ---------------------------------------------------------------- recipe

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipe {
    /// Already a plain H.264 MP4: copy the bytes.
    Copy,
    /// H.264 in another container or with other audio: rewrap into MP4.
    Remux { copy_audio: bool },
    /// Needs a full re-encode (MJPEG, HEVC, ...). Not wired up yet.
    Encode,
}

pub fn recipe(p: &Probe, ext: &str) -> Option<Recipe> {
    let v = p.video.as_ref()?;
    let profile = v.profile.to_ascii_lowercase();
    let plain_h264 = v.codec == "h264"
        && matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p")
        && !profile.contains("10")
        && !profile.contains("4:2:2")
        && !profile.contains("4:4:4");
    if !plain_h264 {
        return Some(Recipe::Encode);
    }
    let aac_or_silent = matches!(p.audio_codec.as_deref(), None | Some("aac"));
    let mp4 = p.format.split(',').any(|f| f == "mp4") && matches!(ext, "mp4" | "m4v");
    Some(if mp4 && aac_or_silent {
        Recipe::Copy
    } else {
        Recipe::Remux { copy_audio: p.audio_codec.as_deref() == Some("aac") }
    })
}

// ---------------------------------------------------------------- jobs

pub async fn thumbnail(
    tools: &Tools,
    input: &Path,
    out: &Path,
    duration: Option<f64>,
) -> Result<(), String> {
    let mut cmd = proc::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-v", "error"]);
    if duration.is_some_and(|d| d > 1.0) {
        cmd.args(["-ss", "0.5"]);
    }
    cmd.arg("-i")
        .arg(input)
        .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4", "-update", "1"])
        .arg(out)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("could not start ffmpeg: {e}"))?;
    proc::adopt(&child);
    let res = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| "thumbnail timed out".to_string())?
        .map_err(|e| e.to_string())?;
    if res.status.success() && out.is_file() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&res.stderr).trim().to_string())
    }
}

/// Byte copy with progress, for files that need no changes.
pub async fn copy_file(
    input: &Path,
    out: &Path,
    cancel: &mut watch::Receiver<bool>,
    mut on_progress: impl FnMut(f32),
) -> Result<(), RunError> {
    let mut src = tokio::fs::File::open(input).await?;
    let total = src.metadata().await?.len().max(1) as f64;
    let tmp = tmp_path(out);
    let mut dst = tokio::fs::File::create(&tmp).await?;
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = tokio::select! {
            n = src.read(&mut buf) => n?,
            _ = cancelled(cancel) => {
                drop(dst);
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(RunError::Cancelled);
            }
        };
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await?;
        done += n as u64;
        on_progress((done as f64 / total) as f32);
    }
    dst.flush().await?;
    drop(dst);
    tokio::fs::rename(&tmp, out).await?;
    Ok(())
}

/// Rewrap H.264 video into MP4 without touching the picture.
pub async fn remux(
    tools: &Tools,
    input: &Path,
    out: &Path,
    copy_audio: bool,
    duration: Option<f64>,
    cancel: &mut watch::Receiver<bool>,
    on_progress: impl FnMut(f32),
) -> Result<(), RunError> {
    let tmp = tmp_path(out);
    let mut cmd = proc::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-fflags", "+genpts", "-i"])
        .arg(input)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "copy"]);
    if copy_audio {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(["-c:a", "aac", "-b:a", "128k", "-ar", "48000"]);
    }
    cmd.args(["-movflags", "+faststart", "-f", "mp4", "-progress", "pipe:1", "-nostats"])
        .arg(&tmp);
    let res = run_with_progress(cmd, duration, cancel, on_progress).await;
    match res {
        Ok(()) => {
            tokio::fs::rename(&tmp, out).await?;
            Ok(())
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            Err(e)
        }
    }
}

fn tmp_path(out: &Path) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    out.with_file_name(name)
}

async fn run_with_progress(
    mut cmd: Command,
    duration: Option<f64>,
    cancel: &mut watch::Receiver<bool>,
    mut on_progress: impl FnMut(f32),
) -> Result<(), RunError> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| RunError::Failed(format!("could not start ffmpeg: {e}")))?;
    proc::adopt(&child);
    let stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s).await;
        s
    });
    let mut lines = BufReader::new(stdout).lines();
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    if let (Some(us), Some(total)) = (line.strip_prefix("out_time_us="), duration) {
                        if let Ok(us) = us.trim().parse::<f64>() {
                            on_progress((us / 1e6 / total).clamp(0.0, 1.0) as f32);
                        }
                    }
                }
                _ => break,
            },
            _ = cancelled(cancel) => {
                let _ = child.kill().await;
                return Err(RunError::Cancelled);
            }
        }
    }
    let status = tokio::select! {
        s = child.wait() => s?,
        _ = cancelled(cancel) => {
            let _ = child.kill().await;
            return Err(RunError::Cancelled);
        }
    };
    let stderr = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        let tail: Vec<&str> = stderr.lines().rev().take(20).collect();
        Err(RunError::Failed(tail.into_iter().rev().collect::<Vec<_>>().join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe_of(format: &str, codec: &str, pix: &str, audio: Option<&str>) -> Probe {
        Probe {
            format: format.into(),
            duration: Some(10.0),
            video: Some(VideoStream { codec: codec.into(), pix_fmt: pix.into(), profile: "High".into() }),
            audio_codec: audio.map(Into::into),
        }
    }

    #[test]
    fn picks_recipes() {
        let mp4 = "mov,mp4,m4a,3gp,3g2,mj2";
        assert_eq!(recipe(&probe_of(mp4, "h264", "yuv420p", Some("aac")), "mp4"), Some(Recipe::Copy));
        assert_eq!(recipe(&probe_of(mp4, "h264", "yuv420p", None), "mp4"), Some(Recipe::Copy));
        assert_eq!(
            recipe(&probe_of(mp4, "h264", "yuv420p", Some("aac")), "mov"),
            Some(Recipe::Remux { copy_audio: true })
        );
        assert_eq!(
            recipe(&probe_of("avi", "h264", "yuvj420p", Some("pcm_mulaw")), "avi"),
            Some(Recipe::Remux { copy_audio: false })
        );
        assert_eq!(recipe(&probe_of("avi", "mjpeg", "yuvj422p", None), "avi"), Some(Recipe::Encode));
        assert_eq!(recipe(&probe_of(mp4, "h264", "yuv420p10le", None), "mp4"), Some(Recipe::Encode));
        assert_eq!(recipe(&probe_of(mp4, "hevc", "yuv420p", None), "mp4"), Some(Recipe::Encode));
        let mut no_video = probe_of("avi", "h264", "yuv420p", None);
        no_video.video = None;
        assert_eq!(recipe(&no_video, "avi"), None);
    }
}
