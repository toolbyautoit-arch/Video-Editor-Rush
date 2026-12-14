//! Probing for the canonical timeline, including genuine audio-only and image assets.
use super::{CancelToken, MediaError, Toolchain, parse_probe_json, probe_job, run};
use crate::{
    domain::{AudioInfo, Frame, MediaAsset, Rate, VideoInfo},
    timeline::Asset,
};
use serde_json::Value;
use std::path::Path;

fn invalid(message: impl Into<String>) -> MediaError {
    MediaError::InvalidMetadata(message.into())
}
fn integer(raw: &Value, key: &str) -> Result<i64, MediaError> {
    raw.get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
        .ok_or_else(|| invalid(format!("missing or invalid {key}")))
}
fn positive(raw: &Value, key: &str) -> Result<u32, MediaError> {
    u32::try_from(integer(raw, key)?)
        .ok()
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid(format!("invalid {key}")))
}
fn rate(raw: &Value, key: &str) -> Result<Rate, MediaError> {
    let (n, d) = raw
        .get(key)
        .and_then(Value::as_str)
        .and_then(|s| s.split_once('/'))
        .ok_or_else(|| invalid(format!("invalid {key}")))?;
    Rate::new(
        n.parse().map_err(|_| invalid(format!("invalid {key}")))?,
        d.parse().map_err(|_| invalid(format!("invalid {key}")))?,
    )
    .map_err(|_| invalid(format!("invalid {key}")))
}
fn start(raw: &Value) -> Result<i64, MediaError> {
    match available(raw, "start_pts") {
        None => Ok(0),
        Some(_) => integer(raw, "start_pts"),
    }
}
fn available<'a>(raw: &'a Value, key: &str) -> Option<&'a Value> {
    raw.get(key)
        .filter(|v| !v.is_null() && v.as_str() != Some("N/A"))
}
fn audio_info(raw: &Value) -> Result<AudioInfo, MediaError> {
    let codec = raw
        .get("codec_name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| invalid("missing audio codec"))?;
    Ok(AudioInfo {
        stream_index: usize::try_from(integer(raw, "index")?)
            .map_err(|_| invalid("invalid audio stream index"))?,
        codec: codec.into(),
        sample_rate: positive(raw, "sample_rate")?,
        channels: positive(raw, "channels")?,
        time_base: rate(raw, "time_base")?,
        start_pts: start(raw)?,
    })
}
// Decimal text is a checked rational, never an f64 or a rounded millisecond count.
fn decimal(value: &Value) -> Result<(i128, i128), MediaError> {
    let s = value
        .as_str()
        .ok_or_else(|| invalid("duration must be decimal text"))?;
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid("invalid duration"));
    }
    let den = 10_i128
        .checked_pow(u32::try_from(fraction.len()).map_err(|_| invalid("duration overflow"))?)
        .ok_or_else(|| invalid("duration overflow"))?;
    let whole: i128 = whole.parse().map_err(|_| invalid("duration overflow"))?;
    let fraction: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| invalid("duration overflow"))?
    };
    let num = whole
        .checked_mul(den)
        .and_then(|n| n.checked_add(fraction))
        .ok_or_else(|| invalid("duration overflow"))?;
    Ok((num, den))
}
fn sample_duration(raw: &Value, format: &Value, audio: &AudioInfo) -> Result<Frame, MediaError> {
    let (num, den) = if available(raw, "duration_ts").is_some() {
        let ticks = integer(raw, "duration_ts")?;
        if ticks <= 0 {
            return Err(invalid("invalid duration_ts"));
        }
        (
            i128::from(ticks)
                .checked_mul(i128::from(audio.time_base.num))
                .ok_or_else(|| invalid("duration overflow"))?,
            i128::from(audio.time_base.den),
        )
    } else {
        decimal(
            available(raw, "duration")
                .or_else(|| available(format, "duration"))
                .ok_or_else(|| invalid("missing duration"))?,
        )?
    };
    if num <= 0 {
        return Err(invalid("invalid duration"));
    }
    let numerator = num
        .checked_mul(i128::from(audio.sample_rate))
        .ok_or_else(|| invalid("duration overflow"))?;
    let samples = (numerator / den)
        .checked_add(i128::from(numerator % den != 0))
        .ok_or_else(|| invalid("duration overflow"))?;
    Ok(Frame(
        i64::try_from(samples).map_err(|_| invalid("duration overflow"))?,
    ))
}
fn is_image(path: &Path, format: &Value) -> bool {
    const EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "jpe", "bmp", "tif", "tiff", "webp", "gif", "ico", "pbm", "pgm",
        "ppm", "pnm",
    ];
    const FORMATS: &[&str] = &[
        "png_pipe",
        "jpeg_pipe",
        "bmp_pipe",
        "tiff_pipe",
        "webp_pipe",
        "gif",
        "ico",
        "pbm_pipe",
        "pgm_pipe",
        "ppm_pipe",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
        || format
            .get("format_name")
            .and_then(Value::as_str)
            .is_some_and(|s| s.split(',').any(|f| FORMATS.contains(&f)))
}
/// Parse ffprobe JSON without filesystem access. The supplied path is preserved.
/// Ordinary video delegates all duration decisions to the legacy precision policy.
pub fn parse_asset_json(bytes: &[u8], path: &Path) -> Result<Asset, MediaError> {
    let mut root: Value = serde_json::from_slice(bytes)?;
    // Attached pictures are metadata artwork, not timed video. Remove them
    // before both classification and legacy delegation so its first-video
    // selection cannot accidentally choose an earlier album-art stream.
    let mut removed_artwork = false;
    if let Some(streams) = root.get_mut("streams").and_then(Value::as_array_mut) {
        let original_len = streams.len();
        streams.retain(|s| {
            s["codec_type"] != "video"
                || (s["disposition"]["attached_pic"] != 1
                    && s["disposition"]["attached_pic"] != "1")
        });
        removed_artwork = streams.len() != original_len;
    }
    let streams = root
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("missing streams"))?;
    if let Some(raw) = streams.iter().find(|s| s["codec_type"] == "video") {
        if !is_image(path, &root["format"]) {
            let filtered;
            let video_bytes = if removed_artwork {
                filtered = serde_json::to_vec(&root)?;
                filtered.as_slice()
            } else {
                bytes
            };
            return Ok(Asset::from_legacy(&MediaAsset {
                path: path.into(),
                info: parse_probe_json(video_bytes)?,
            }));
        }
        // Images commonly report 0/0 fps and no duration; those fields are not
        // needed for the explicit five-second presentation, but stream identity,
        // coded dimensions and timestamp clock must still be genuine and valid.
        let presentation = Rate::new(30, 1).map_err(|e| invalid(e.to_string()))?;
        let video = VideoInfo {
            stream_index: usize::try_from(integer(raw, "index")?)
                .map_err(|_| invalid("invalid video stream index"))?,
            width: positive(raw, "width")?,
            height: positive(raw, "height")?,
            frame_rate: rate(raw, "avg_frame_rate").unwrap_or(presentation),
            time_base: rate(raw, "time_base")?,
            start_pts: start(raw)?,
        };
        let audio = streams
            .iter()
            .find(|s| s["codec_type"] == "audio")
            .map(audio_info)
            .transpose()?;
        return Ok(Asset {
            path: path.into(),
            duration: Frame(150),
            duration_rate: presentation,
            video: Some(video),
            audio,
            still_image: true,
        });
    }
    let raw = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or_else(|| invalid("no video or audio stream"))?;
    let audio = audio_info(raw)?;
    let duration = sample_duration(raw, &root["format"], &audio)?;
    let duration_rate = Rate::new(audio.sample_rate, 1).map_err(|e| invalid(e.to_string()))?;
    Ok(Asset {
        path: path.into(),
        duration,
        duration_rate,
        video: None,
        audio: Some(audio),
        still_image: false,
    })
}
/// Probe a local regular file through the existing direct-executable runner.
/// Relative input paths are made absolute before entering ffprobe or the asset.
pub fn probe_asset(
    path: &Path,
    tools: &Toolchain,
    cancel: &CancelToken,
) -> Result<Asset, MediaError> {
    if cancel.is_cancelled() {
        return Err(MediaError::Cancelled);
    }
    // Reject URLs, pseudo-protocols and Windows alternate data streams. A single
    // drive prefix is allowed; filesystem validation still happens in probe_job.
    let spelling = path.to_string_lossy();
    let local = if spelling.as_bytes().get(1) == Some(&b':')
        && spelling.as_bytes()[0].is_ascii_alphabetic()
    {
        &spelling[2..]
    } else {
        &spelling
    };
    if local.contains(':') || local.starts_with("//") || local.starts_with("\\\\") {
        return Err(MediaError::InvalidInput {
            path: path.into(),
            reason: "only local filesystem paths are supported".into(),
        });
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let output = run(&probe_job(&absolute, tools)?, cancel)?;
    if cancel.is_cancelled() {
        return Err(MediaError::Cancelled);
    }
    parse_asset_json(&output.stdout, &absolute)
}
