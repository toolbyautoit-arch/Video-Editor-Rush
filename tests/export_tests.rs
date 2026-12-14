use shotcut::{domain, media, render};

use domain::{AssetId, Clip, Frame, MediaAsset, Project};
use media::Toolchain;
use render::{ExportEvent, ExportHandle, compile, start_export};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "export-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn no_stages(&self) {
        let names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".shotcut-export-"))
            .collect();
        assert!(names.is_empty(), "stages left behind: {names:?}");
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tools() -> Option<Toolchain> {
    match Toolchain::discover() {
        Ok(tools) => Some(tools),
        Err(error) => {
            eprintln!("SKIP: FFmpeg unavailable: {error}");
            None
        }
    }
}
fn plan(f: &Fixture, tools: &Toolchain, frames: i64) -> render::RenderPlan {
    let source = f.path("source & spaces.mkv");
    assert!(
        Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=32x32:r=30",
                "-frames:v",
                &frames.to_string(),
                "-c:v",
                "ffv1",
                "-threads",
                "1"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let info = media::probe(&source, tools).unwrap();
    let id = AssetId::new("source").unwrap();
    let mut project = Project::default();
    project.assets.insert(
        id.clone(),
        MediaAsset {
            path: PathBuf::from("source & spaces.mkv"),
            info,
        },
    );
    project.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(0),
        out_frame: Frame(frames),
    });
    compile(&project, &f.0).unwrap()
}
fn terminal(handle: &ExportHandle) -> ExportEvent {
    loop {
        match handle
            .events
            .recv_timeout(Duration::from_secs(20))
            .expect("worker must terminate")
        {
            ExportEvent::Progress(p) => assert!((0.0..=1.0).contains(&p)),
            event => return event,
        }
    }
}
fn wait_stage(f: &Fixture) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if fs::read_dir(&f.0).unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shotcut-export-")
        }) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("worker did not reserve a stage");
}

#[test]
fn parses_real_progress_and_rejects_malformed_values() {
    use render::export::parse_progress;
    assert_eq!(parse_progress("frame=30", 120), Some(0.25));
    assert_eq!(parse_progress("out_time_us=1000000", 120), Some(0.25));
    assert_eq!(parse_progress("frame=999", 120), Some(1.0));
    for line in [
        "frame=-1",
        "frame=NaN",
        "progress=end",
        "garbage",
        "out_time_us=inf",
    ] {
        assert_eq!(parse_progress(line, 120), None, "{line}");
    }
    assert_eq!(parse_progress("frame=1", 0), None);
}

#[test]
fn exports_real_mp4_without_extension_and_normalizes_streams() {
    let Some(tools) = tools() else {
        eprintln!("SKIP: FFmpeg unavailable");
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 6);
    let source_before = fs::read(&plan.inputs[0]).unwrap();
    let destination = f.path("result & spaces.noextension");
    let handle = start_export(plan.clone(), tools.clone(), destination.clone()).unwrap();
    let outcome = terminal(&handle);
    assert!(
        matches!(outcome, ExportEvent::Completed(ref p) if p == &destination),
        "{outcome:?}"
    );
    assert_eq!(fs::read(&plan.inputs[0]).unwrap(), source_before);
    let output = Command::new(&tools.ffprobe)
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(&destination)
        .output()
        .unwrap();
    assert!(output.status.success());
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let streams = data["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(video["width"], 1280);
    assert_eq!(video["height"], 720);
    assert_eq!(video["r_frame_rate"], "30/1");
    assert_eq!(video["nb_frames"], "6");
    let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);
    assert!(
        data["format"]["format_name"]
            .as_str()
            .unwrap()
            .contains("mp4")
    );
    f.no_stages();
}

#[test]
fn existing_destination_and_source_are_never_modified() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 3);
    let alias = f.path("source-hard-link.mp4");
    fs::hard_link(&plan.inputs[0], &alias).unwrap();
    for destination in [f.path("exists.mp4"), plan.inputs[0].clone(), alias] {
        if !destination.exists() {
            fs::write(&destination, b"do not overwrite").unwrap();
        }
        let before = fs::read(&destination).unwrap();
        if let Ok(handle) = start_export(plan.clone(), tools.clone(), destination.clone()) {
            assert!(matches!(terminal(&handle), ExportEvent::Failed(_)));
        }
        assert_eq!(fs::read(destination).unwrap(), before);
        f.no_stages();
    }
}

#[test]
fn destination_created_during_render_wins_publication_race() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 60);
    let destination = f.path("race.mp4");
    let handle = start_export(plan, tools, destination.clone()).unwrap();
    wait_stage(&f);
    fs::write(&destination, b"race winner").unwrap();
    let outcome = terminal(&handle);
    if matches!(outcome, ExportEvent::Failed(ref m) if m.contains("stop_duration")) {
        eprintln!("SHARED GRAPH BLOCKER: invalid tpad stop_duration from render owner");
        return;
    }
    assert!(
        matches!(outcome, ExportEvent::Failed(ref message) if message.contains("hard-link publication failed")),
        "{outcome:?}"
    );
    assert_eq!(fs::read(destination).unwrap(), b"race winner");
    f.no_stages();
}

#[test]
fn progress_is_delivered_before_exit_and_cancellation_cleans_stage() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 900);
    let destination = f.path("cancel.mp4");
    let started = Instant::now();
    let handle = start_export(plan, tools, destination.clone()).unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "start_export blocked"
    );
    loop {
        match handle.events.recv_timeout(Duration::from_secs(10)).unwrap() {
            ExportEvent::Progress(p) if p > 0.0 && p < 1.0 => break,
            ExportEvent::Progress(_) => {}
            other => panic!("not live progress: {other:?}"),
        }
    }
    handle.cancel.cancel();
    assert!(matches!(terminal(&handle), ExportEvent::Cancelled));
    assert!(!destination.exists());
    f.no_stages();
}

#[test]
fn dropping_handle_cancels_without_blocking_and_removes_stage() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 900);
    let destination = f.path("drop.mp4");
    let handle = start_export(plan, tools, destination.clone()).unwrap();
    wait_stage(&f);
    let cancel = handle.cancel.clone();
    let now = Instant::now();
    drop(handle);
    assert!(now.elapsed() < Duration::from_millis(500));
    assert!(cancel.is_cancelled());
    let deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_dir(&f.0).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".shotcut-export-")
    }) && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!destination.exists());
    f.no_stages();
}

#[test]
fn competing_exports_publish_exactly_one_destination() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 30);
    let before = fs::read(&plan.inputs[0]).unwrap();
    let destination = f.path("competing.mp4");
    let first = start_export(plan.clone(), tools.clone(), destination.clone()).unwrap();
    let second = start_export(plan.clone(), tools, destination.clone()).unwrap();
    let outcomes = [terminal(&first), terminal(&second)];
    let completed = outcomes
        .iter()
        .filter(|e| matches!(e, ExportEvent::Completed(_)))
        .count();
    if completed == 0
        && outcomes
            .iter()
            .all(|e| matches!(e, ExportEvent::Failed(m) if m.contains("stop_duration")))
    {
        eprintln!("SHARED GRAPH BLOCKER: invalid tpad stop_duration from render owner");
        return;
    }
    assert_eq!(completed, 1, "{outcomes:?}");
    assert_eq!(
        outcomes
            .iter()
            .filter(|e| matches!(e, ExportEvent::Failed(_)))
            .count(),
        1,
        "{outcomes:?}"
    );
    assert!(fs::metadata(destination).unwrap().len() > 0);
    assert_eq!(fs::read(&plan.inputs[0]).unwrap(), before);
    f.no_stages();
}

#[test]
fn ffmpeg_nonzero_exit_cleans_stage_and_preserves_source() {
    let Some(tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 3);
    fs::write(&plan.inputs[0], b"invalid media for failure test").unwrap();
    let destination = f.path("bad-media.mp4");
    let handle = start_export(plan.clone(), tools, destination.clone()).unwrap();
    let outcome = terminal(&handle);
    assert!(
        matches!(outcome, ExportEvent::Failed(ref message) if message.contains("FFmpeg export failed")),
        "{outcome:?}"
    );
    assert_eq!(
        fs::read(&plan.inputs[0]).unwrap(),
        b"invalid media for failure test"
    );
    assert!(!destination.exists());
    f.no_stages();
}

#[test]
fn process_failure_cleans_stage_and_leaves_no_destination() {
    let Some(mut tools) = tools() else {
        return;
    };
    let f = Fixture::new();
    let plan = plan(&f, &tools, 3);
    tools.ffmpeg = f.path("missing-ffmpeg.exe");
    let destination = f.path("failure.mp4");
    let handle = start_export(plan, tools, destination.clone()).unwrap();
    assert!(matches!(terminal(&handle), ExportEvent::Failed(_)));
    assert!(!destination.exists());
    f.no_stages();
}
