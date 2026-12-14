use shotcut::{
    domain::{AssetId, Frame, Rate, VideoInfo},
    media::{CancelToken, Toolchain},
    render::{
        ExportEvent, ExportHandle,
        timeline::{self, ExportOptions, ExportPreset},
    },
    timeline::{Asset, Clip, Effects, Project, SourceFrame},
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "timeline-export-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn clean(&self) {
        assert!(!fs::read_dir(&self.0).unwrap().any(|p| {
            p.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shotcut-export-")
        }));
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn plan(f: &Fixture, tools: &Toolchain, frames: i64) -> timeline::TimelineRenderPlan {
    let source = f.0.join("source.mkv");
    let o = Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=64x48:r=25:d=1",
            "-c:v",
            "ffv1",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    p.profile.frame_rate = Rate::new(25, 1).unwrap();
    let id = AssetId::new("source").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "source.mkv".into(),
            duration: Frame(frames.max(25)),
            duration_rate: Rate::new(25, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 64,
                height: 48,
                frame_rate: Rate::new(25, 1).unwrap(),
                time_base: Rate::new(1, 1000).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(frames),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(frames)),
    });
    timeline::compile(&p, &f.0).unwrap()
}
fn terminal(h: &ExportHandle) -> ExportEvent {
    loop {
        match h
            .events
            .recv_timeout(Duration::from_secs(30))
            .expect("export terminates")
        {
            ExportEvent::Progress(p) => assert!((0.0..=1.0).contains(&p)),
            e => return e,
        }
    }
}
#[test]
fn real_software_presets_use_dynamic_profile_and_protect_source() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let plan = plan(&f, &tools, 7);
    let before = fs::read(&plan.inputs()[0]).unwrap();
    for (preset, codec, audio) in [
        (ExportPreset::H264Mp4, "h264", "aac"),
        (ExportPreset::HevcMp4, "hevc", "aac"),
        (ExportPreset::Vp9Webm, "vp9", "opus"),
    ] {
        let destination = f.0.join(format!("{preset:?}.output"));
        let h = timeline::start_export(
            plan.clone(),
            tools.clone(),
            destination.clone(),
            ExportOptions {
                preset,
                ..Default::default()
            },
        )
        .unwrap();
        let result = terminal(&h);
        assert!(matches!(result, ExportEvent::Completed(_)), "{result:?}");
        let out = Command::new(&tools.ffprobe)
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&destination)
            .output()
            .unwrap();
        assert!(out.status.success());
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let streams = j["streams"].as_array().unwrap();
        let v = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
        assert_eq!(v["codec_name"], codec);
        assert_eq!(v["width"], 64);
        assert_eq!(v["height"], 48);
        assert_eq!(v["r_frame_rate"], "25/1");
        let a = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
        assert_eq!(a["codec_name"], audio);
        assert_eq!(a["sample_rate"], "48000");
        assert_eq!(fs::read(&plan.inputs()[0]).unwrap(), before);
        f.clean();
    }
}
#[test]
fn live_progress_cancellation_drop_and_publication_races_preserve_files() {
    use std::time::Instant;
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let small = plan(&f, &tools, 900);
    let mut p = small.project().clone();
    p.profile.width = 1280;
    p.profile.height = 720;
    let big = timeline::compile(&p, &f.0).unwrap();
    let destination = f.0.join("live-cancel.mp4");
    let start = Instant::now();
    let h = timeline::start_export(
        big.clone(),
        tools.clone(),
        destination.clone(),
        Default::default(),
    )
    .unwrap();
    assert!(start.elapsed() < Duration::from_millis(500));
    loop {
        match h.events.recv_timeout(Duration::from_secs(20)).unwrap() {
            ExportEvent::Progress(x) if x > 0.0 && x < 1.0 => break,
            ExportEvent::Progress(_) => {}
            other => panic!("expected live progress, got {other:?}"),
        }
    }
    h.cancel.cancel();
    assert_eq!(terminal(&h), ExportEvent::Cancelled);
    assert!(!destination.exists());
    f.clean();
    let destination = f.0.join("race.mp4");
    let h = timeline::start_export(
        big.clone(),
        tools.clone(),
        destination.clone(),
        Default::default(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !fs::read_dir(&f.0).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".shotcut-export-")
    }) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    fs::write(&destination, b"race winner").unwrap();
    assert!(
        matches!(terminal(&h),ExportEvent::Failed(m)if m.contains("hard-link publication failed"))
    );
    assert_eq!(fs::read(destination).unwrap(), b"race winner");
    f.clean();
    let destination = f.0.join("drop.mp4");
    let h = timeline::start_export(big, tools, destination.clone(), Default::default()).unwrap();
    let cancel = h.cancel.clone();
    let now = Instant::now();
    drop(h);
    assert!(now.elapsed() < Duration::from_millis(500));
    assert!(cancel.is_cancelled());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if !fs::read_dir(&f.0).unwrap().any(|p| {
            p.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shotcut-export-")
        }) {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!destination.exists());
}

#[test]
fn decoded_export_matches_the_shared_compositor_and_failure_cleans_stage() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let original = plan(&f, &tools, 7);
    let mut p = original.project().clone();
    p.tracks[0].clips[0].start = Frame(3);
    p.tracks[0].clips[0].effects.opacity.value = 500_000;
    let plan = timeline::compile(&p, &f.0).unwrap();
    let destination = f.0.join("compositor.mp4");
    let h = timeline::start_export(
        plan.clone(),
        tools.clone(),
        destination.clone(),
        ExportOptions {
            crf: 0,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(matches!(terminal(&h), ExportEvent::Completed(_)));
    let out = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(&destination)
        .args([
            "-vf",
            "select=eq(n\\,5)",
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let preview = timeline::preview(&plan, &tools, Frame(5), &CancelToken::default()).unwrap();
    assert_eq!(out.stdout.len(), preview.rgba.len());
    let error = out
        .stdout
        .iter()
        .zip(&preview.rgba)
        .map(|(a, b)| (i16::from(*a) - i16::from(*b)).unsigned_abs() as u64)
        .sum::<u64>() as f64
        / out.stdout.len() as f64;
    assert!(error < 4.0, "shared preview/export differ by {error}");
    fs::write(&plan.inputs()[0], b"invalid media").unwrap();
    let bad = f.0.join("bad.mp4");
    let h = timeline::start_export(plan, tools, bad.clone(), Default::default()).unwrap();
    assert!(matches!(terminal(&h),ExportEvent::Failed(m)if m.contains("FFmpeg export failed")));
    assert!(!bad.exists());
    f.clean();
}

#[test]
fn no_overwrite_cancel_and_invalid_options() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let plan = plan(&f, &tools, 5);
    for destination in [f.0.join("existing.mp4"), plan.inputs()[0].clone()] {
        if !destination.exists() {
            fs::write(&destination, b"protected").unwrap();
        }
        let before = fs::read(&destination).unwrap();
        let h = timeline::start_export(
            plan.clone(),
            tools.clone(),
            destination.clone(),
            Default::default(),
        )
        .unwrap();
        assert!(matches!(terminal(&h), ExportEvent::Failed(_)));
        assert_eq!(fs::read(destination).unwrap(), before);
        f.clean();
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    let destination = f.0.join("cancel.mp4");
    let h = timeline::start_export_with_cancel(
        plan.clone(),
        tools.clone(),
        destination.clone(),
        Default::default(),
        cancel,
    )
    .unwrap();
    assert_eq!(terminal(&h), ExportEvent::Cancelled);
    assert!(!destination.exists());
    f.clean();
    assert!(
        timeline::start_export(
            plan,
            tools,
            f.0.join("invalid.mp4"),
            ExportOptions {
                crf: 255,
                ..Default::default()
            }
        )
        .is_err()
    );
}
