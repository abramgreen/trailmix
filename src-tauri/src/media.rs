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

#[derive(Clone)]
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
    pub audio: Option<AudioStream>,
}

#[derive(Debug, Clone, Default)]
pub struct VideoStream {
    pub codec: String,
    pub pix_fmt: String,
    pub profile: String,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub color_space: String,
    pub interlaced: bool,
}

#[derive(Debug, Clone)]
pub struct AudioStream {
    pub codec: String,
    pub channels: u32,
}

async fn run_cancellable_output(
    mut cmd: Command,
    timeout: Duration,
    cancel: Option<&mut watch::Receiver<bool>>,
    capture_stdout: bool,
) -> Result<std::process::Output, RunError> {
    if capture_stdout {
        cmd.stdout(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null());
    }
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| RunError::Failed(e.to_string()))?;
    proc::adopt(&child);

    let stdout_task = child.stdout.take().map(|mut s| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf).await;
            buf
        })
    });
    let stderr_task = child.stderr.take().map(|mut s| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf).await;
            buf
        })
    });

    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let status = match cancel {
        Some(rx) => tokio::select! {
            s = child.wait() => s.map_err(|e| RunError::Failed(e.to_string()))?,
            _ = cancelled(rx) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(RunError::Cancelled);
            }
            _ = &mut deadline => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(RunError::Failed("timed out".into()));
            }
        },
        None => tokio::select! {
            s = child.wait() => s.map_err(|e| RunError::Failed(e.to_string()))?,
            _ = &mut deadline => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(RunError::Failed("timed out".into()));
            }
        },
    };

    let stdout = match stdout_task {
        Some(t) => t.await.unwrap_or_default(),
        None => Vec::new(),
    };
    let stderr = match stderr_task {
        Some(t) => t.await.unwrap_or_default(),
        None => Vec::new(),
    };
    Ok(std::process::Output { status, stdout, stderr })
}

pub async fn probe(tools: &Tools, input: &Path) -> Result<Probe, String> {
    match probe_cancellable(tools, input, None).await {
        Ok(p) => Ok(p),
        Err(RunError::Cancelled) => Err("cancelled".into()),
        Err(RunError::Failed(e)) => Err(e),
    }
}

pub async fn probe_cancellable(
    tools: &Tools,
    input: &Path,
    cancel: Option<&mut watch::Receiver<bool>>,
) -> Result<Probe, RunError> {
    let mut cmd = proc::command(&tools.ffprobe);
    cmd.args(["-v", "error", "-of", "json", "-show_streams", "-show_format"]).arg(input);
    let out = run_cancellable_output(cmd, Duration::from_secs(30), cancel, true)
        .await
        .map_err(|e| match e {
            RunError::Cancelled => RunError::Cancelled,
            RunError::Failed(m) => RunError::Failed(format!("ffprobe: {m}")),
        })?;
    if !out.status.success() {
        return Err(RunError::Failed(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| RunError::Failed(e.to_string()))?;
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
            width: s.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
            height: s.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
            fps: parse_rate(&str_of(s, "avg_frame_rate")).or_else(|| parse_rate(&str_of(s, "r_frame_rate"))),
            color_space: str_of(s, "color_space"),
            interlaced: matches!(str_of(s, "field_order").as_str(), "tt" | "bb" | "tb" | "bt"),
        });
    let audio = streams.iter().find(|s| str_of(s, "codec_type") == "audio").map(|s| AudioStream {
        codec: str_of(s, "codec_name"),
        channels: s.get("channels").and_then(Value::as_u64).unwrap_or(0) as u32,
    });
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let duration = format
        .get("duration")
        .and_then(Value::as_str)
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    Probe { format: str_of(&format, "format_name"), duration, video, audio }
}

/// "30000/1001" -> 29.97. "0/0" and nonsense -> None.
fn parse_rate(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let r = n.trim().parse::<f64>().ok()? / d.trim().parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0 && r < 1000.0).then_some(r)
}

// ---------------------------------------------------------------- recipe

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipe {
    /// Already a plain H.264 MP4: copy the bytes.
    Copy,
    /// H.264 in another container or with other audio: rewrap into MP4.
    Remux { copy_audio: bool },
    /// Anything else ffmpeg can decode (MJPEG, HEVC, 10-bit, ...): re-encode.
    Encode(EncodeSpec),
}

/// Everything about the source an encode needs, worked out from ffprobe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeSpec {
    /// Target for the hardware encoder, bits per second.
    pub bitrate: u32,
    /// The source's YUV matrix, as swscale names it.
    pub matrix: &'static str,
    pub deinterlace: bool,
}

/// Hardware encoders need roughly this many bits per pixel per frame to
/// keep busy trail-cam scenes (leaves, grass, night noise) sharp. Measured
/// on MJPEG footage: 0.15 visibly smeared the trees, 0.3 got close to x264.
const BITS_PER_PIXEL: f64 = 0.25;

pub fn recipe(p: &Probe, ext: &str) -> Option<Recipe> {
    let v = p.video.as_ref()?;
    let profile = v.profile.to_ascii_lowercase();
    let plain_h264 = v.codec == "h264"
        && matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p")
        && !profile.contains("10")
        && !profile.contains("4:2:2")
        && !profile.contains("4:4:4")
        && !v.interlaced;
    if !plain_h264 {
        return Some(Recipe::Encode(encode_spec(v)));
    }
    let audio = p.audio.as_ref().map(|a| a.codec.as_str());
    let aac_or_silent = matches!(audio, None | Some("aac"));
    let mp4 = p.format.split(',').any(|f| f == "mp4") && matches!(ext, "mp4" | "m4v");
    Some(if mp4 && aac_or_silent {
        Recipe::Copy
    } else {
        Recipe::Remux { copy_audio: audio == Some("aac") }
    })
}

fn encode_spec(v: &VideoStream) -> EncodeSpec {
    // Low frame rates (night mode) get the same per-second budget as 24 fps:
    // each frame carries more change, and noise is what eats bits.
    let fps = v.fps.unwrap_or(30.0).clamp(24.0, 60.0);
    let (w, h) = if v.width > 0 && v.height > 0 { (v.width, v.height) } else { (1280, 720) };
    let bitrate = (w as f64 * h as f64 * fps * BITS_PER_PIXEL).clamp(2e6, 24e6) as u32;
    let matrix = match v.color_space.as_str() {
        "bt709" => "bt709",
        "bt470bg" | "smpte170m" | "bt601" | "fcc" => "bt601",
        "smpte240m" => "smpte240m",
        "bt2020nc" | "bt2020c" => "bt2020",
        // Untagged: JPEG-based video is always BT.601; otherwise go by size,
        // the same guess every player makes.
        _ if v.codec == "mjpeg" || h < 720 => "bt601",
        _ => "bt709",
    };
    EncodeSpec { bitrate, matrix, deinterlace: v.interlaced }
}

// ---------------------------------------------------------------- jobs

pub async fn thumbnail(
    tools: &Tools,
    input: &Path,
    out: &Path,
    duration: Option<f64>,
) -> Result<(), String> {
    match thumbnail_cancellable(tools, input, out, duration, None).await {
        Ok(()) => Ok(()),
        Err(RunError::Cancelled) => Err("cancelled".into()),
        Err(RunError::Failed(e)) => Err(e),
    }
}

pub async fn thumbnail_cancellable(
    tools: &Tools,
    input: &Path,
    out: &Path,
    duration: Option<f64>,
    cancel: Option<&mut watch::Receiver<bool>>,
) -> Result<(), RunError> {
    let mut cmd = proc::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-v", "error"]);
    if duration.is_some_and(|d| d > 1.0) {
        cmd.args(["-ss", "0.5"]);
    }
    cmd.arg("-i")
        .arg(input)
        .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4", "-update", "1"])
        .arg(out);
    let res = run_cancellable_output(cmd, Duration::from_secs(30), cancel, false).await?;
    if res.status.success() && out.is_file() {
        Ok(())
    } else {
        Err(RunError::Failed(String::from_utf8_lossy(&res.stderr).trim().to_string()))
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
        aac_args(&mut cmd);
    }
    cmd.args(["-movflags", "+faststart", "-f", "mp4", "-progress", "pipe:1", "-nostats"])
        .arg(&tmp);
    finish(run_with_progress(cmd, duration, cancel, on_progress).await, &tmp, out).await
}

/// AAC at 48 kHz plays everywhere, including Facebook and YouTube uploads.
/// More than two channels are folded down to stereo.
fn aac_args(cmd: &mut Command) {
    cmd.args(["-c:a", "aac", "-b:a", "160k", "-ar", "48000", "-af", "aformat=channel_layouts=mono|stereo"]);
}

async fn finish(res: Result<(), RunError>, tmp: &Path, out: &Path) -> Result<(), RunError> {
    match res {
        Ok(()) => {
            tokio::fs::rename(tmp, out).await?;
            Ok(())
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(tmp).await;
            Err(e)
        }
    }
}

// ---------------------------------------------------------------- encode

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    /// The GPU's H.264 encoder through Media Foundation (Qualcomm, Intel,
    /// AMD, NVIDIA all expose one).
    Hardware,
    /// libx264 on the CPU.
    Software,
}

/// Encodes a second of test pattern with the hardware encoder and checks
/// the result decodes. Run once per launch.
pub async fn pick_encoder(tools: &Tools, scratch: &Path) -> Encoder {
    let out = scratch.join("encoder-check.mp4");
    let mut cmd = proc::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-v", "info"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=1"])
        .args(["-vf", "format=nv12", "-c:v", "h264_mf", "-hw_encoding", "1", "-b:v", "4M"])
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let result = async {
        let child = cmd.spawn().map_err(|e| e.to_string())?;
        proc::adopt(&child);
        let res = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .map_err(|_| "timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let stderr = String::from_utf8_lossy(&res.stderr).into_owned();
        if !res.status.success() {
            return Err(stderr.lines().rev().take(8).collect::<Vec<_>>().join(" | "));
        }
        let decoded = probe(tools, &out).await?;
        if decoded.video.is_none_or(|v| v.codec != "h264") {
            return Err("test output has no H.264 video".into());
        }
        let name = stderr
            .lines()
            .find_map(|l| l.split_once("MFT name: '").map(|(_, n)| n.trim_end_matches('\'').to_string()))
            .unwrap_or_else(|| "unknown".into());
        Ok(name)
    }
    .await;
    let _ = tokio::fs::remove_file(&out).await;
    match result {
        Ok(name) => {
            log::info!("encoder: hardware ({name})");
            Encoder::Hardware
        }
        Err(e) => {
            log::warn!("encoder: hardware unavailable, using libx264: {e}");
            Encoder::Software
        }
    }
}

/// Re-encodes any decodable video into H.264 + AAC MP4.
#[allow(clippy::too_many_arguments)]
pub async fn encode(
    tools: &Tools,
    input: &Path,
    out: &Path,
    spec: EncodeSpec,
    encoder: Encoder,
    duration: Option<f64>,
    cancel: &mut watch::Receiver<bool>,
    on_progress: impl FnMut(f32),
) -> Result<(), RunError> {
    let tmp = tmp_path(out);
    // Even dimensions, limited range, BT.709 (what players assume for HD),
    // 4:2:0. nv12 is required to reach the hardware encoder.
    let pix = match encoder {
        Encoder::Hardware => "nv12",
        Encoder::Software => "yuv420p",
    };
    let vf = format!(
        "{}scale=w=trunc(iw/2)*2:h=trunc(ih/2)*2:in_color_matrix={}:out_color_matrix=bt709:out_range=tv,format={pix}",
        if spec.deinterlace { "bwdif," } else { "" },
        spec.matrix,
    );
    let mut cmd = proc::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-i"])
        .arg(input)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &vf]);
    match encoder {
        Encoder::Hardware => {
            cmd.args(["-c:v", "h264_mf", "-hw_encoding", "1", "-b:v", &spec.bitrate.to_string()]);
        }
        Encoder::Software => {
            cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23"]);
        }
    }
    cmd.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
    aac_args(&mut cmd);
    cmd.args(["-movflags", "+faststart", "-f", "mp4", "-progress", "pipe:1", "-nostats"])
        .arg(&tmp);
    finish(run_with_progress(cmd, duration, cancel, on_progress).await, &tmp, out).await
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
            video: Some(VideoStream {
                codec: codec.into(),
                pix_fmt: pix.into(),
                profile: "High".into(),
                width: 1280,
                height: 720,
                fps: Some(30.0),
                ..Default::default()
            }),
            audio: audio.map(|c| AudioStream { codec: c.into(), channels: 1 }),
        }
    }

    fn spec_of(p: &Probe) -> EncodeSpec {
        match recipe(p, "avi") {
            Some(Recipe::Encode(s)) => s,
            other => panic!("expected Encode, got {other:?}"),
        }
    }

    #[test]
    fn parses_rates() {
        assert_eq!(parse_rate("30/1"), Some(30.0));
        assert!((parse_rate("30000/1001").unwrap() - 29.97).abs() < 0.01);
        assert!((parse_rate("297000/10031").unwrap() - 29.61).abs() < 0.01);
        assert_eq!(parse_rate("0/0"), None);
        assert_eq!(parse_rate(""), None);
        assert_eq!(parse_rate("25"), Some(25.0));
    }

    #[test]
    fn encode_settings_follow_the_source() {
        let mut p = probe_of("avi", "mjpeg", "yuvj422p", Some("pcm_s16le"));
        let day = spec_of(&p);
        assert_eq!(day.matrix, "bt601");
        assert!(!day.deinterlace);

        // Night mode at half the frame rate keeps the 24 fps budget.
        p.video.as_mut().unwrap().fps = Some(16.5);
        let night = spec_of(&p);
        assert!(night.bitrate < day.bitrate && night.bitrate >= 1280 * 720 * 24 / 4);

        // Bigger pictures get more bits, within limits.
        let v = p.video.as_mut().unwrap();
        (v.width, v.height, v.fps) = (1920, 1080, Some(30.0));
        assert!(spec_of(&p).bitrate > day.bitrate);
        let v = p.video.as_mut().unwrap();
        (v.width, v.height) = (3840, 2160);
        assert_eq!(spec_of(&p).bitrate, 24_000_000);
        let v = p.video.as_mut().unwrap();
        (v.width, v.height) = (320, 240);
        assert_eq!(spec_of(&p).bitrate, 2_000_000);

        // Untagged HD from a non-JPEG codec is assumed BT.709; tags win.
        let mut hevc = probe_of("mp4", "hevc", "yuv420p", None);
        hevc.video.as_mut().unwrap().height = 1080;
        assert_eq!(spec_of(&hevc).matrix, "bt709");
        hevc.video.as_mut().unwrap().color_space = "smpte170m".into();
        assert_eq!(spec_of(&hevc).matrix, "bt601");

        // Interlaced H.264 is re-encoded so it can be deinterlaced.
        let mut tv = probe_of("mpegts", "h264", "yuv420p", Some("ac3"));
        tv.video.as_mut().unwrap().interlaced = true;
        assert!(spec_of(&tv).deinterlace);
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
        let encodes = |p: Probe, ext| matches!(recipe(&p, ext), Some(Recipe::Encode(_)));
        assert!(encodes(probe_of("avi", "mjpeg", "yuvj422p", None), "avi"));
        assert!(encodes(probe_of(mp4, "h264", "yuv420p10le", None), "mp4"));
        assert!(encodes(probe_of(mp4, "hevc", "yuv420p", None), "mp4"));
        let mut no_video = probe_of("avi", "h264", "yuv420p", None);
        no_video.video = None;
        assert_eq!(recipe(&no_video, "avi"), None);
    }
}
