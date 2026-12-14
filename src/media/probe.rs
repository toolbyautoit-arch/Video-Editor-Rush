use super::{CancelToken, JobSpec, MediaError, ProcessRunner, SystemRunner, Toolchain};
use crate::domain::{AudioInfo, Frame, MediaInfo, Rate, VideoInfo};
use serde_json::Value;
use std::path::Path;

fn invalid(message: impl Into<String>) -> MediaError {
    MediaError::InvalidMetadata(message.into())
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, MediaError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("missing or invalid {key}")))
}
fn integer(value: &Value, key: &str) -> Result<i64, MediaError> {
    let v = value
        .get(key)
        .ok_or_else(|| invalid(format!("missing {key}")))?;
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .ok_or_else(|| invalid(format!("invalid {key}")))
}
fn positive(value: &Value, key: &str) -> Result<u32, MediaError> {
    u32::try_from(integer(value, key)?)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid(format!("invalid {key}")))
}
fn rate(value: &Value, key: &str) -> Result<Rate, MediaError> {
    let (n, d) = text(value, key)?
        .split_once('/')
        .ok_or_else(|| invalid(format!("invalid {key}")))?;
    let num = n.parse().map_err(|_| invalid(format!("invalid {key}")))?;
    let den = d.parse().map_err(|_| invalid(format!("invalid {key}")))?;
    Rate::new(num, den).map_err(|_| invalid(format!("invalid {key}")))
}
fn start_pts(value: &Value) -> Result<i64, MediaError> {
    match value.get("start_pts") {
        None | Some(Value::Null) => Ok(0),
        Some(Value::String(s)) if s == "N/A" => Ok(0),
        _ => integer(value, "start_pts"),
    }
}
fn available<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value
        .get(key)
        .filter(|v| !v.is_null() && v.as_str() != Some("N/A"))
}

// Parse decimal seconds as integers; floating-point never defines frame boundaries.
fn decimal(value: &Value) -> Result<(i128, i128), MediaError> {
    let s = value
        .as_str()
        .ok_or_else(|| invalid("duration must be decimal text"))?;
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return Err(invalid("invalid duration"));
    }
    let scale = 10_i128
        .checked_pow(u32::try_from(fraction.len()).map_err(|_| invalid("duration overflow"))?)
        .ok_or_else(|| invalid("duration overflow"))?;
    let whole: i128 = whole.parse().map_err(|_| invalid("duration overflow"))?;
    let fraction: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| invalid("duration overflow"))?
    };
    let numerator = whole
        .checked_mul(scale)
        .and_then(|n| n.checked_add(fraction))
        .ok_or_else(|| invalid("duration overflow"))?;
    Ok((numerator, scale))
}

/// Parse duration on the source video's frame-rate grid, never the project grid.
/// A positive nb_frames is authoritative. Tick and decimal durations snap to
/// the nearest positive frame boundary within one duration quantum, provided
/// that uncertainty is less than half a frame; otherwise use ceiling coverage.
pub fn parse_probe_json(bytes: &[u8]) -> Result<MediaInfo, MediaError> {
    let root: Value = serde_json::from_slice(bytes)?;
    let streams = root
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("missing streams"))?;
    let raw = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or_else(|| invalid("no video stream"))?;
    let frame_rate = rate(raw, "avg_frame_rate")?;
    let time_base = rate(raw, "time_base")?;
    let video = VideoInfo {
        stream_index: usize::try_from(integer(raw, "index")?)
            .map_err(|_| invalid("invalid video stream index"))?,
        width: positive(raw, "width")?,
        height: positive(raw, "height")?,
        frame_rate,
        time_base,
        start_pts: start_pts(raw)?,
    };
    // duration_ts is a duration, not an absolute end timestamp; do not subtract start_pts.
    let frames = if available(raw, "nb_frames").is_some() {
        let frames = integer(raw, "nb_frames")?;
        if frames <= 0 {
            return Err(invalid("invalid nb_frames"));
        }
        frames
    } else {
        let (num, den, quantum_num) = if available(raw, "duration_ts").is_some() {
            let ticks = integer(raw, "duration_ts")?;
            if ticks <= 0 {
                return Err(invalid("invalid duration_ts"));
            }
            (
                i128::from(ticks)
                    .checked_mul(i128::from(time_base.num))
                    .ok_or_else(|| invalid("duration overflow"))?,
                i128::from(time_base.den),
                i128::from(time_base.num),
            )
        } else {
            let seconds = available(raw, "duration")
                .or_else(|| available(&root["format"], "duration"))
                .ok_or_else(|| invalid("missing duration"))?;
            let (num, den) = decimal(seconds)?;
            (num, den, 1)
        };
        if num <= 0 {
            return Err(invalid("invalid duration"));
        }
        let numerator = num
            .checked_mul(i128::from(frame_rate.num))
            .ok_or_else(|| invalid("duration overflow"))?;
        let denominator = den
            .checked_mul(i128::from(frame_rate.den))
            .ok_or_else(|| invalid("duration overflow"))?;
        // One quantum in the same units as numerator: fps.num for decimal
        // seconds, or time_base.num * fps.num for duration ticks.
        let tolerance = quantum_num
            .checked_mul(i128::from(frame_rate.num))
            .ok_or_else(|| invalid("duration overflow"))?;
        let twice_tolerance = tolerance
            .checked_mul(2)
            .ok_or_else(|| invalid("duration overflow"))?;
        let quotient = numerator / denominator;
        let remainder = numerator % denominator;
        let (nearest, distance) = if remainder <= denominator - remainder {
            (quotient, remainder)
        } else {
            (
                quotient
                    .checked_add(1)
                    .ok_or_else(|| invalid("duration overflow"))?,
                denominator - remainder,
            )
        };
        let frames = if nearest > 0 && distance <= tolerance && twice_tolerance < denominator {
            nearest
        } else if remainder != 0 {
            quotient
                .checked_add(1)
                .ok_or_else(|| invalid("duration overflow"))?
        } else {
            quotient
        };
        i64::try_from(frames).map_err(|_| invalid("duration overflow"))?
    };
    if frames <= 0 {
        return Err(invalid("duration contains no complete frames"));
    }
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .map(|raw| {
            let codec = text(raw, "codec_name")?;
            if codec.is_empty() {
                return Err(invalid("empty audio codec"));
            }
            Ok(AudioInfo {
                stream_index: usize::try_from(integer(raw, "index")?)
                    .map_err(|_| invalid("invalid audio stream index"))?,
                codec: codec.into(),
                sample_rate: positive(raw, "sample_rate")?,
                channels: positive(raw, "channels")?,
                time_base: rate(raw, "time_base")?,
                start_pts: start_pts(raw)?,
            })
        })
        .transpose()?;
    Ok(MediaInfo {
        duration: Frame(frames),
        video,
        audio,
    })
}

pub fn probe_job(path: &Path, tools: &Toolchain) -> Result<JobSpec, MediaError> {
    let metadata = std::fs::metadata(path).map_err(|error| MediaError::InvalidInput {
        path: path.into(),
        reason: error.to_string(),
    })?;
    if !metadata.is_file() {
        return Err(MediaError::InvalidInput {
            path: path.into(),
            reason: "not a regular file".into(),
        });
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut args = [
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_streams",
        "-show_format",
        "-i",
    ]
    .map(Into::into)
    .to_vec();
    args.push(absolute.into_os_string());
    Ok(JobSpec {
        executable: tools.ffprobe.clone(),
        args,
    })
}

pub fn probe_with_runner(
    path: &Path,
    tools: &Toolchain,
    runner: &dyn ProcessRunner,
    cancel: &CancelToken,
) -> Result<MediaInfo, MediaError> {
    let job = probe_job(path, tools)?;
    let output = runner.run(&job, cancel)?;
    parse_probe_json(&output.stdout)
}

pub fn probe(path: &Path, tools: &Toolchain) -> Result<MediaInfo, MediaError> {
    probe_with_runner(path, tools, &SystemRunner, &CancelToken::default())
}
