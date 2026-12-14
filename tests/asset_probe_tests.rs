use shotcut::domain::{Frame, Rate};
use shotcut::media::{
    CancelToken, JobSpec, MediaError, Toolchain, parse_asset_json, parse_probe_json, probe_asset,
    run,
};
use std::path::{Path, PathBuf};

fn audio() -> serde_json::Value {
    serde_json::json!({"streams":[{"index":3,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":-17,"duration_ts":6001}]})
}
fn parse(value: &serde_json::Value, path: &str) -> Result<shotcut::timeline::Asset, MediaError> {
    parse_asset_json(&serde_json::to_vec(value).unwrap(), Path::new(path))
}
#[test]
fn audio_only_keeps_real_stream_and_exact_sample_clock() {
    let asset = parse(&audio(), "音声.wav").unwrap();
    assert!(asset.video.is_none());
    assert!(!asset.still_image);
    assert_eq!(asset.path, Path::new("音声.wav"));
    assert_eq!(asset.duration, Frame(6001));
    assert_eq!(asset.duration_rate, Rate::new(48000, 1).unwrap());
    let a = asset.audio.unwrap();
    assert_eq!(
        (a.stream_index, a.sample_rate, a.channels, a.start_pts),
        (3, 48000, 2, -17)
    );
    assert_eq!(a.codec, "pcm_s16le");
}
#[test]
fn audio_ticks_and_decimal_durations_cover_fractional_samples_without_float() {
    let mut v = audio();
    v["streams"][0]["time_base"] = "1/1000".into();
    v["streams"][0]["duration_ts"] = 1.into();
    assert_eq!(parse(&v, "a.wav").unwrap().duration, Frame(48));
    v["streams"][0]
        .as_object_mut()
        .unwrap()
        .remove("duration_ts");
    v["streams"][0]["duration"] = "0.000020833333333333333333333333333333".into();
    assert_eq!(parse(&v, "a.wav").unwrap().duration, Frame(1));
    v["streams"][0]["duration"] = "0.000020833333333333333333333333333334".into();
    assert_eq!(parse(&v, "a.wav").unwrap().duration, Frame(2));
    v["streams"][0].as_object_mut().unwrap().remove("duration");
    v["format"] = serde_json::json!({"duration":"0.125001"});
    assert_eq!(parse(&v, "a.wav").unwrap().duration, Frame(6001));
}
fn attached_art() -> serde_json::Value {
    serde_json::json!({"index":1,"codec_type":"video","codec_name":"mjpeg","width":600,"height":600,"avg_frame_rate":"0/0","time_base":"1/90000","disposition":{"attached_pic":1}})
}
#[test]
fn attached_artwork_keeps_audio_only_metadata_and_sample_clock() {
    for first in [false, true] {
        let mut v = audio();
        let streams = v["streams"].as_array_mut().unwrap();
        if first {
            streams.insert(0, attached_art());
        } else {
            streams.push(attached_art());
        }
        let asset = parse(&v, "album.mp3").unwrap();
        assert!(asset.video.is_none());
        assert!(!asset.still_image);
        assert_eq!(asset.duration, Frame(6001));
        assert_eq!(asset.duration_rate, Rate::new(48000, 1).unwrap());
        assert_eq!(asset.audio.unwrap().stream_index, 3);
    }
    let art_only = serde_json::json!({"streams":[attached_art()]});
    assert!(parse(&art_only, "cover.png").is_err());
}
#[test]
fn attached_artwork_before_real_video_preserves_legacy_duration() {
    let mut v = serde_json::json!({"streams":[{"index":2,"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001","time_base":"1/30000","duration_ts":300300,"start_pts":-1001}]});
    let expected = parse_probe_json(&serde_json::to_vec(&v).unwrap()).unwrap();
    v["streams"]
        .as_array_mut()
        .unwrap()
        .insert(0, attached_art());
    let asset = parse(&v, "video-with-cover.mp4").unwrap();
    assert_eq!(asset.duration, expected.duration);
    assert_eq!(asset.video, Some(expected.video));
}
#[test]
fn real_mp3_with_attached_artwork_imports_as_audio() {
    let tools = Toolchain::discover().expect("configured FFmpeg toolchain");
    let encoders = run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args: vec!["-hide_banner".into(), "-encoders".into()],
        },
        &CancelToken::default(),
    )
    .unwrap();
    if !String::from_utf8_lossy(&encoders.stdout).contains("libmp3lame") {
        eprintln!("MP3 cover fixture skipped: libmp3lame encoder unavailable");
        return;
    }
    let fixture = Fixture::new();
    let path = fixture.0.join("album 音声 & cover.mp3");
    generate(
        &tools,
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=0.125",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=64x48",
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-frames:v",
            "1",
            "-c:a",
            "libmp3lame",
            "-c:v",
            "mjpeg",
            "-disposition:v",
            "attached_pic",
            "-metadata:s:v",
            "title=Album cover",
            "-metadata:s:v",
            "comment=Cover (front)",
        ],
        &path,
    );
    let output = run(
        &shotcut::media::probe_job(&path, &tools).unwrap(),
        &CancelToken::default(),
    )
    .unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        metadata["streams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["disposition"]["attached_pic"] == 1)
    );
    let asset = probe_asset(&path, &tools, &CancelToken::default()).unwrap();
    assert!(asset.video.is_none());
    assert!(!asset.still_image);
    assert_eq!(asset.audio.as_ref().unwrap().codec, "mp3");
    assert_eq!(asset.duration_rate, Rate::new(48000, 1).unwrap());
    let stream = metadata["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .unwrap();
    let ticks = i128::from(stream["duration_ts"].as_i64().unwrap());
    let (num, den) = stream["time_base"]
        .as_str()
        .unwrap()
        .split_once('/')
        .unwrap();
    let samples = ticks * num.parse::<i128>().unwrap() * 48000;
    let denominator = den.parse::<i128>().unwrap();
    let expected = (samples / denominator) + i128::from(samples % denominator != 0);
    assert!(expected > 0);
    assert_eq!(i128::from(asset.duration.0), expected);
}
#[test]
fn normal_video_reuses_legacy_duration_policy() {
    let v = serde_json::json!({"streams":[{"index":2,"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001","time_base":"1/30000","duration_ts":300300,"start_pts":-1001}]});
    let bytes = serde_json::to_vec(&v).unwrap();
    let legacy = parse_probe_json(&bytes).unwrap();
    let asset = parse_asset_json(&bytes, Path::new("v.mp4")).unwrap();
    assert_eq!(asset.duration, legacy.duration);
    assert_eq!(asset.duration_rate, legacy.video.frame_rate);
    assert_eq!(asset.video.as_ref(), Some(&legacy.video));
    assert!(!asset.still_image);
}
#[test]
fn still_image_has_real_video_and_five_second_presentation() {
    let v = serde_json::json!({"streams":[{"index":4,"codec_type":"video","codec_name":"png","width":123,"height":77,"avg_frame_rate":"0/0","time_base":"1/25"}],"format":{"format_name":"png_pipe"}});
    let asset = parse(&v, "画像.PNG").unwrap();
    assert!(asset.still_image);
    assert_eq!(asset.duration, Frame(150));
    assert_eq!(asset.duration_rate, Rate::new(30, 1).unwrap());
    let video = asset.video.unwrap();
    assert_eq!(
        (video.width, video.height, video.stream_index),
        (123, 77, 4)
    );
    assert_eq!(video.time_base, Rate::new(1, 25).unwrap());
    assert_eq!(video.frame_rate, Rate::new(30, 1).unwrap());
}
#[test]
fn image_keeps_valid_source_frame_rate_separate_from_presentation_grid() {
    let v = serde_json::json!({"streams":[{"index":0,"codec_type":"video","width":64,"height":48,"avg_frame_rate":"25/1","time_base":"1/25"}],"format":{"format_name":"png_pipe"}});
    let asset = parse(&v, "image.bin").unwrap();
    assert!(asset.still_image);
    assert_eq!(asset.duration_rate, Rate::new(30, 1).unwrap());
    assert_eq!(asset.video.unwrap().frame_rate, Rate::new(25, 1).unwrap());
}
#[test]
fn image_whitelist_never_turns_audio_or_unknown_video_into_still_image() {
    assert!(!parse(&audio(), "pretend.png").unwrap().still_image);
    let v = serde_json::json!({"streams":[{"index":0,"codec_type":"video","width":12,"height":12,"avg_frame_rate":"25/1","time_base":"1/25"}]});
    assert!(parse(&v, "unknown.xyz").is_err());
    for (key, value) in [
        ("width", serde_json::json!(0)),
        ("index", serde_json::json!(-1)),
        ("time_base", serde_json::json!("0/0")),
    ] {
        let mut invalid = v.clone();
        invalid["streams"][0][key] = value;
        assert!(parse(&invalid, "image.png").is_err(), "{key}");
    }
}
#[test]
fn rejects_malformed_missing_streams_and_invalid_audio_metadata() {
    assert!(matches!(
        parse_asset_json(b"{bad", Path::new("a.wav")),
        Err(MediaError::InvalidJson(_))
    ));
    for value in [
        serde_json::json!({}),
        serde_json::json!({"streams":[]}),
        serde_json::json!({"streams":[{"codec_type":"subtitle"}]}),
    ] {
        assert!(parse(&value, "a.wav").is_err());
    }
    for (key, value) in [
        ("sample_rate", serde_json::json!(0)),
        ("channels", serde_json::json!(0)),
        ("codec_name", serde_json::json!("")),
        ("index", serde_json::json!(-1)),
        ("time_base", serde_json::json!("1/0")),
        ("duration_ts", serde_json::json!(-1)),
    ] {
        let mut v = audio();
        v["streams"][0][key] = value;
        assert!(parse(&v, "a.wav").is_err(), "{key}");
    }
}
#[test]
fn rejects_audio_decimal_overflow_and_non_decimal_values() {
    for duration in [
        "0",
        "-1",
        "NaN",
        "1e2",
        "99999999999999999999999999999999999999999999999999",
        "0.00000000000000000000000000000000000000000000001",
    ] {
        let mut v = audio();
        v["streams"][0]
            .as_object_mut()
            .unwrap()
            .remove("duration_ts");
        v["streams"][0]["duration"] = duration.into();
        assert!(parse(&v, "a.wav").is_err(), "{duration}");
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "asset-probe-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn generate(tools: &Toolchain, args: &[&str], path: &Path) {
    let mut args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
    args.push(path.as_os_str().to_owned());
    run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
}
#[test]
fn real_wav_png_and_mp4_unicode_paths() {
    let tools = Toolchain::discover().expect("configured FFmpeg toolchain");
    let fixture = Fixture::new();
    let wav = fixture.0.join("音声 & space.wav");
    generate(
        &tools,
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=0.125",
            "-c:a",
            "pcm_s16le",
        ],
        &wav,
    );
    let a = probe_asset(&wav, &tools, &CancelToken::default()).unwrap();
    assert!(a.video.is_none());
    assert!(a.audio.is_some());
    assert_eq!(a.duration, Frame(6000));
    assert_eq!(a.path, wav);
    let cwd = std::env::current_dir().unwrap();
    let relative = wav.strip_prefix(&cwd).unwrap();
    let relative_asset = probe_asset(relative, &tools, &CancelToken::default()).unwrap();
    assert_eq!(relative_asset.path, wav);
    assert!(relative_asset.path.is_absolute());
    let malformed = fixture.0.join("壊れた.png");
    std::fs::write(&malformed, b"not an image").unwrap();
    // Some ffprobe versions report a malformed image as a zero-sized stream
    // while exiting successfully; either process or metadata failure is valid.
    assert!(probe_asset(&malformed, &tools, &CancelToken::default()).is_err());
    let png = fixture.0.join("画像 & space.png");
    generate(
        &tools,
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=64x48",
            "-frames:v",
            "1",
        ],
        &png,
    );
    let a = probe_asset(&png, &tools, &CancelToken::default()).unwrap();
    assert!(a.still_image);
    assert_eq!(a.duration, Frame(150));
    assert_eq!(a.video.unwrap().width, 64);
    let mp4 = fixture.0.join("動画 & space.mp4");
    generate(
        &tools,
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x48:r=30000/1001",
            "-frames:v",
            "3",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ],
        &mp4,
    );
    let a = probe_asset(&mp4, &tools, &CancelToken::default()).unwrap();
    assert!(!a.still_image);
    assert_eq!(a.duration, Frame(3));
    assert_eq!(a.duration_rate, Rate::new(30000, 1001).unwrap());
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(matches!(
        probe_asset(&mp4, &tools, &cancel),
        Err(MediaError::Cancelled)
    ));
}
#[test]
fn protocol_and_missing_inputs_fail_without_spawn() {
    let tools = Toolchain {
        ffmpeg: "missing".into(),
        ffprobe: "missing".into(),
    };
    for p in [
        "https://example.test/a.wav",
        "concat:a.wav|b.wav",
        "does-not-exist.wav",
    ] {
        assert!(matches!(
            probe_asset(Path::new(p), &tools, &CancelToken::default()),
            Err(MediaError::InvalidInput { .. })
        ));
    }
}
