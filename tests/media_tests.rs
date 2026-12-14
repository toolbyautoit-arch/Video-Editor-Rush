pub use shotcut::{domain, timeline};
#[path = "../src/media/mod.rs"]
pub mod media;

use media::{
    CancelToken, JobSpec, MediaError, ProcessOutput, ProcessRunner, STDERR_LIMIT, Toolchain,
    parse_probe_json, probe_job, probe_with_runner, run,
};
use shotcut::domain::{Frame, Rate};
use std::{ffi::OsString, path::PathBuf, sync::Mutex};

const JSON: &str = r#"{"streams":[{"index":2,"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"60000/2002","time_base":"1/30000","start_pts":-1001,"duration_ts":300300},{"index":3,"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":-1602}],"format":{"duration":"10.01"}}"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "media-{}-{}",
                std::process::id(),
                ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, []).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn parses_rational_metadata_source_timestamps_and_duration_ticks() {
    let info = parse_probe_json(JSON.as_bytes()).unwrap();
    assert_eq!(info.duration, Frame(300));
    assert_eq!(info.video.frame_rate, Rate::new(30000, 1001).unwrap());
    assert_eq!(info.video.time_base, Rate::new(1, 30000).unwrap());
    assert_eq!(
        (
            info.video.stream_index,
            info.video.width,
            info.video.height,
            info.video.start_pts
        ),
        (2, 1920, 1080, -1001)
    );
    let a = info.audio.unwrap();
    assert_eq!(
        (
            a.stream_index,
            a.codec.as_str(),
            a.sample_rate,
            a.channels,
            a.start_pts
        ),
        (3, "aac", 48000, 2, -1602)
    );
    assert_eq!(a.time_base, Rate::new(1, 48000).unwrap());
}

#[test]
fn missing_audio_is_explicit_and_decimal_duration_is_exact() {
    let mut value: serde_json::Value = serde_json::from_str(JSON).unwrap();
    value["streams"].as_array_mut().unwrap().pop();
    value["streams"][0]
        .as_object_mut()
        .unwrap()
        .remove("duration_ts");
    let info = parse_probe_json(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(info.audio.is_none());
    assert_eq!(info.duration, Frame(300));
}

#[test]
fn rejects_malformed_or_invalid_metadata() {
    assert!(matches!(
        parse_probe_json(b"{bad"),
        Err(MediaError::InvalidJson(_))
    ));
    for (field, value) in [
        ("avg_frame_rate", serde_json::json!("0/0")),
        ("width", serde_json::json!(0)),
        ("time_base", serde_json::json!("1/0")),
        ("duration_ts", serde_json::json!(-1)),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(JSON).unwrap();
        v["streams"][0][field] = value;
        assert!(
            parse_probe_json(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{field}"
        );
    }
    assert!(parse_probe_json(br#"{"streams":[]}"#).is_err());
}

struct FakeRunner(Mutex<Vec<JobSpec>>);
impl ProcessRunner for FakeRunner {
    fn run(&self, job: &JobSpec, _: &CancelToken) -> Result<ProcessOutput, MediaError> {
        self.0.lock().unwrap().push(job.clone());
        Ok(ProcessOutput {
            stdout: JSON.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }
}

#[test]
fn unicode_input_is_one_os_argument_and_probe_accepts_injected_runner() {
    let fixture = Fixture::new();
    let path = fixture.file("đoạn phim 中文 & spaces.mp4");
    let tools = Toolchain {
        ffmpeg: "ffmpeg.exe".into(),
        ffprobe: "ffprobe.exe".into(),
    };
    let job = probe_job(&path, &tools).unwrap();
    assert_eq!(job.executable, tools.ffprobe);
    assert_eq!(job.args.last(), Some(&path.clone().into_os_string()));
    assert_eq!(
        job.args
            .iter()
            .filter(|arg| *arg == path.as_os_str())
            .count(),
        1
    );
    let fake = FakeRunner(Mutex::new(Vec::new()));
    let info = probe_with_runner(&path, &tools, &fake, &CancelToken::default()).unwrap();
    assert_eq!(info.duration, Frame(300));
    assert_eq!(fake.0.lock().unwrap()[0].args, job.args);
}

#[test]
fn rejects_missing_file_before_running() {
    let fixture = Fixture::new();
    let tools = Toolchain {
        ffmpeg: "missing".into(),
        ffprobe: "missing".into(),
    };
    let fake = FakeRunner(Mutex::new(Vec::new()));
    assert!(matches!(
        probe_with_runner(
            &fixture.0.join("missing.mp4"),
            &tools,
            &fake,
            &CancelToken::default()
        ),
        Err(MediaError::InvalidInput { .. })
    ));
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn missing_executable_is_structured() {
    let fixture = Fixture::new();
    let job = JobSpec {
        executable: fixture.0.join("absent.exe"),
        args: vec![],
    };
    assert!(matches!(
        run(&job, &CancelToken::default()),
        Err(MediaError::Spawn { .. })
    ));
}

#[test]
fn discovers_explicit_tools_and_path_tools_without_losing_unicode() {
    let fixture = Fixture::new();
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let ffmpeg = fixture.file(&format!("ffmpeg{suffix}"));
    let ffprobe = fixture.file(&format!("ffprobe{suffix}"));
    let search = std::env::join_paths([&fixture.0]).unwrap();
    let tools = Toolchain::discover_with(None, None, Some(search.as_os_str())).unwrap();
    assert_eq!(tools.ffmpeg, ffmpeg);
    assert_eq!(tools.ffprobe, ffprobe);
    let explicit = fixture.file(&format!("工具 probe{suffix}"));
    let tools =
        Toolchain::discover_with(Some(ffmpeg.as_os_str()), Some(explicit.as_os_str()), None)
            .unwrap();
    assert_eq!(tools.ffprobe, explicit);
    assert!(matches!(
        Toolchain::discover_with(None, None, None),
        Err(MediaError::ToolUnavailable { .. })
    ));
}

#[test]
fn stream_decimal_duration_precedes_format_duration_on_source_frame_grid() {
    let mut v: serde_json::Value = serde_json::from_str(JSON).unwrap();
    let video = v["streams"][0].as_object_mut().unwrap();
    video.remove("duration_ts");
    video.insert("duration".into(), serde_json::json!("1.001"));
    assert_eq!(
        parse_probe_json(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .duration,
        Frame(30)
    );
}

#[test]
fn discovered_ffprobe_smoke_or_explicit_tool_unavailable_diagnostic() {
    let tools = match Toolchain::discover() {
        Ok(tools) => tools,
        Err(error @ MediaError::ToolUnavailable { .. }) => {
            eprintln!("real ffprobe smoke skipped: {error}");
            return;
        }
        Err(error) => panic!("unexpected discovery failure: {error}"),
    };
    let fixture = Fixture::new();
    let path = fixture.0.join("real clip 中文.mp4");
    let job = JobSpec {
        executable: tools.ffmpeg.clone(),
        args: [
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x48:r=30",
            "-t",
            "0.2",
            "-an",
            "-c:v",
            "mpeg4",
        ]
        .into_iter()
        .map(OsString::from)
        .chain([path.clone().into_os_string()])
        .collect(),
    };
    run(&job, &CancelToken::default()).unwrap();
    let info = media::probe(&path, &tools).unwrap();
    assert_eq!(info.duration, Frame(6));
    assert_eq!((info.video.width, info.video.height), (64, 48));
    assert!(info.audio.is_none());
}

#[test]
fn pre_cancelled_job_never_spawns() {
    let token = CancelToken::default();
    token.cancel();
    assert!(token.is_cancelled());
    let job = JobSpec {
        executable: "absent.exe".into(),
        args: vec![],
    };
    assert!(matches!(run(&job, &token), Err(MediaError::Cancelled)));
}

// Spawn the test executable itself: no shell or platform-specific test scripting.
fn child_job(mode: &str) -> JobSpec {
    JobSpec {
        executable: std::env::current_exe().unwrap(),
        args: vec![
            OsString::from("--ignored"),
            OsString::from("--exact"),
            OsString::from(format!("process_child_{mode}")),
            OsString::from("--nocapture"),
        ],
    }
}

#[test]
fn reports_exit_status_and_bounds_stderr_while_draining_both_pipes() {
    let err = run(&child_job("failure"), &CancelToken::default()).unwrap_err();
    match err {
        MediaError::ProcessFailed { status, stderr, .. } => {
            assert_eq!(status.code(), Some(7));
            assert!(stderr.starts_with("diagnostic:"));
            assert!(stderr.len() <= STDERR_LIMIT);
        }
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn cancellation_kills_and_reaps_running_child() {
    let token = CancelToken::default();
    let copy = token.clone();
    let cancel = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        copy.cancel();
    });
    let start = std::time::Instant::now();
    let result = run(&child_job("sleep"), &token);
    cancel.join().unwrap();
    assert!(matches!(result, Err(MediaError::Cancelled)));
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
#[ignore]
fn process_child_failure() {
    use std::io::Write;
    let mut err = std::io::stderr().lock();
    err.write_all(b"diagnostic:").unwrap();
    err.write_all(&vec![b'x'; 200_000]).unwrap();
    drop(err);
    std::io::stdout().write_all(&vec![b'y'; 200_000]).unwrap();
    std::process::exit(7);
}

#[test]
#[ignore]
fn process_child_sleep() {
    std::thread::sleep(std::time::Duration::from_secs(30));
}
fn decimal_fixture(duration: &str) -> serde_json::Value {
    serde_json::json!({"streams":[{"index":0,"codec_type":"video","width":64,"height":48,"avg_frame_rate":"30/1","time_base":"1/90000","duration":duration}]})
}
#[test]
fn decimal_fallback_preserves_one_and_three_rounded_down_source_frames() {
    for (duration, frames) in [
        ("0.033333", 1),
        ("0.099999", 3),
        ("0.100001", 3),
        ("0.100000", 3),
        ("1.000000", 30),
    ] {
        let v = decimal_fixture(duration);
        let info = parse_probe_json(&serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(info.duration, Frame(frames), "{duration}");
        assert_eq!(info.video.frame_rate, Rate::new(30, 1).unwrap());
    }
    let mut v = decimal_fixture("0.033333");
    v["streams"][0].as_object_mut().unwrap().remove("duration");
    v["format"] = serde_json::json!({"duration":"0.099999"});
    assert_eq!(
        parse_probe_json(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .duration,
        Frame(3)
    );
}
#[test]
fn authoritative_nb_frames_precedes_tick_and_decimal_duration() {
    for count in [serde_json::json!(3), serde_json::json!("3")] {
        let mut v = decimal_fixture("0.033333");
        v["streams"][0]["duration_ts"] = serde_json::json!(3000);
        v["streams"][0]["nb_frames"] = count;
        assert_eq!(
            parse_probe_json(&serde_json::to_vec(&v).unwrap())
                .unwrap()
                .duration,
            Frame(3)
        );
    }
}
#[test]
fn absent_frame_count_falls_back_but_malformed_frame_count_is_invalid() {
    for count in [serde_json::Value::Null, serde_json::json!("N/A")] {
        let mut v = decimal_fixture("0.099999");
        v["streams"][0]["nb_frames"] = count;
        assert_eq!(
            parse_probe_json(&serde_json::to_vec(&v).unwrap())
                .unwrap()
                .duration,
            Frame(3)
        );
    }
    for count in [
        serde_json::json!("garbage"),
        serde_json::json!("1.5"),
        serde_json::json!(-1),
        serde_json::json!(0),
        serde_json::json!("9223372036854775808"),
        serde_json::json!(true),
    ] {
        let mut v = decimal_fixture("1.000000");
        v["streams"][0]["nb_frames"] = count.clone();
        assert!(
            matches!(
                parse_probe_json(&serde_json::to_vec(&v).unwrap()),
                Err(MediaError::InvalidMetadata(_))
            ),
            "accepted nb_frames={count}"
        );
    }
}
#[test]
fn tick_duration_snaps_within_precision_and_decimal_errors_remain_invalid() {
    let mut v = decimal_fixture("0.099999");
    v["streams"][0]["duration_ts"] = serde_json::json!(8999);
    assert_eq!(
        parse_probe_json(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .duration,
        Frame(3)
    );
    for duration in [
        "-0.033333",
        "0.000000",
        "NaN",
        "99999999999999999999999999999999999999999999",
        "9223372036854775807",
    ] {
        let v = decimal_fixture(duration);
        assert!(
            matches!(
                parse_probe_json(&serde_json::to_vec(&v).unwrap()),
                Err(MediaError::InvalidMetadata(_))
            ),
            "accepted {duration}"
        );
    }
}

#[test]
fn rounded_up_decimal_one_frame_stays_one_source_and_two_project_frames() {
    let mut v = decimal_fixture("0.041667");
    v["streams"][0]["avg_frame_rate"] = serde_json::json!("24/1");
    let info = parse_probe_json(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(info.duration, Frame(1));
    assert_eq!(
        info.duration_at(Rate::new(30, 1).unwrap()).unwrap(),
        Frame(2)
    );
    v["streams"][0].as_object_mut().unwrap().remove("duration");
    v["format"] = serde_json::json!({"duration":"0.041667"});
    assert_eq!(
        parse_probe_json(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .duration,
        Frame(1)
    );
}
#[test]
fn coarse_duration_ticks_preserve_one_and_three_source_frames() {
    for (ticks, frames) in [(33, 1), (99, 3), (101, 3), (102, 4)] {
        let mut v = decimal_fixture("9.000000");
        v["streams"][0]["time_base"] = serde_json::json!("1/1000");
        v["streams"][0]["duration_ts"] = serde_json::json!(ticks);
        assert_eq!(
            parse_probe_json(&serde_json::to_vec(&v).unwrap())
                .unwrap()
                .duration,
            Frame(frames),
            "ticks={ticks}"
        );
    }
}
#[test]
fn uncertain_or_off_boundary_duration_uses_ceil_coverage() {
    for (duration, frames) in [("0.100002", 4), ("0.1", 3), ("0.01", 1), ("0.000001", 1)] {
        let v = decimal_fixture(duration);
        assert_eq!(
            parse_probe_json(&serde_json::to_vec(&v).unwrap())
                .unwrap()
                .duration,
            Frame(frames),
            "{duration}"
        );
    }
    let mut v = decimal_fixture("1");
    v["streams"][0]["time_base"] = serde_json::json!("1/20");
    v["streams"][0]["duration_ts"] = serde_json::json!(3);
    assert_eq!(
        parse_probe_json(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .duration,
        Frame(5)
    );
    for ticks in [0, -1] {
        v["streams"][0]["duration_ts"] = serde_json::json!(ticks);
        assert!(parse_probe_json(&serde_json::to_vec(&v).unwrap()).is_err());
    }
    for duration in ["0", "0.000", "170141183460469231731687303715884105727"] {
        assert!(
            parse_probe_json(&serde_json::to_vec(&decimal_fixture(duration)).unwrap()).is_err(),
            "{duration}"
        );
    }
}
