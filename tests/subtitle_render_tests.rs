use shotcut::{
    media::{CancelToken, Toolchain},
    render::timeline,
    timeline::{Frame, Project},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "caption Việt ' [x],; {}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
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
fn project(text: &str) -> Project {
    let mut p = Project::default();
    p.profile.width = 320;
    p.profile.height = 180;
    let mut json = serde_json::to_value(p).unwrap();
    json["subtitle_tracks"] = serde_json::json!([{"id":"captions","name":"captions","hidden":false,"locked":false,"cues":[{"id":"cue","start":3,"end":6,"text":text,"style":{"font":serde_json::to_value(shotcut::timeline::TextFont::Sans).unwrap(),"font_size":24,"color":[255,255,255,255],"outline_color":[0,0,0,255],"outline_width":0,"anchor":serde_json::to_value(shotcut::timeline::TextAnchor::Center).unwrap(),"margin":10}}]}]);
    serde_json::from_value(json).unwrap()
}
fn tools() -> Toolchain {
    Toolchain::discover().unwrap()
}
#[test]
fn caption_pixels_half_open_seek_raw_parity_and_clone_lifetime() {
    let f = Fixture::new();
    let p = project("Việt: '%{n}' [x]; \\ hello\nsecond line");
    let plan = timeline::compile(&p, &f.0).unwrap();
    let job = plan.video_job(&tools(), Frame(0)).unwrap();
    let clone = plan.clone();
    drop(plan);
    let raw = shotcut::media::run(&job, &CancelToken::default())
        .unwrap()
        .stdout;
    let size = 320 * 180 * 4;
    assert_eq!(raw.len(), 6 * size);
    for k in [2, 3, 5] {
        let frame = timeline::preview(&clone, &tools(), Frame(k), &CancelToken::default()).unwrap();
        assert_eq!(frame.rgba, &raw[k as usize * size..(k as usize + 1) * size]);
        let white = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 100)
            .count();
        if k == 2 {
            assert_eq!(white, 0);
        } else {
            assert!(white > 100, "no glyphs at {k}");
        }
    }
    assert!(
        raw[3 * size..4 * size]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(i, p)| (i / 320 > 30 && i / 320 < 150) || p[0] == 0)
    );
    let audio = shotcut::media::run(
        &clone.audio_job(&tools(), Frame(4)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(audio.stdout.len(), 2 * 1600 * 2 * 4);
    assert!(audio.stdout.iter().all(|&b| b == 0));
    let resources = f.0.join(".shotcut-rust-render");
    assert!(std::fs::read_dir(&resources).unwrap().next().is_some());
    drop(clone);
    assert!(std::fs::read_dir(&resources).unwrap().next().is_none());
}
#[test]
fn caption_text_is_frozen_and_literal_not_frame_expansion() {
    let f = Fixture::new();
    let p = project("%{n} : ; , [ ] ' \\ %{eif:1+1:d}");
    let plan = timeline::compile(&p, &f.0).unwrap();
    let a = timeline::preview(&plan, &tools(), Frame(3), &CancelToken::default()).unwrap();
    let b = timeline::preview(&plan, &tools(), Frame(5), &CancelToken::default()).unwrap();
    assert_eq!(a.rgba, b.rgba);
    assert!(a.rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 200));
}

#[test]
fn export_owns_resources_until_child_completion_and_cancellation() {
    use shotcut::render::{ExportEvent, timeline::ExportOptions};
    let f = Fixture::new();
    let p = project("retained export %{n}");
    let plan = timeline::compile(&p, &f.0).unwrap();
    let reference = timeline::preview(&plan, &tools(), Frame(3), &CancelToken::default()).unwrap();
    let destination = f.0.join("captions.mp4");
    let handle = timeline::start_export(
        plan,
        tools(),
        destination.clone(),
        ExportOptions {
            crf: 0,
            ..ExportOptions::default()
        },
    )
    .unwrap();
    loop {
        match handle
            .events
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            ExportEvent::Completed(_) => break,
            ExportEvent::Failed(e) => panic!("{e}"),
            ExportEvent::Cancelled => panic!("unexpected cancel"),
            _ => {}
        }
    }
    let out = std::process::Command::new(tools().ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(&destination)
        .args([
            "-vf",
            "select=eq(n\\,3)",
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
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.len(), reference.rgba.len());
    let mae = out
        .stdout
        .iter()
        .zip(&reference.rgba)
        .map(|(a, b)| f64::from((i16::from(*a) - i16::from(*b)).abs()))
        .sum::<f64>()
        / out.stdout.len() as f64;
    assert!(mae < 4.0, "MAE {mae}");
    let resources = f.0.join(".shotcut-rust-render");
    let wait_clean = || {
        for _ in 0..100 {
            if std::fs::read_dir(&resources).unwrap().next().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("resources leaked");
    };
    wait_clean();
    let plan = timeline::compile(&p, &f.0).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    let handle = timeline::start_export_with_cancel(
        plan,
        tools(),
        f.0.join("cancelled.mp4"),
        ExportOptions::default(),
        cancel,
    )
    .unwrap();
    assert_eq!(
        handle
            .events
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        ExportEvent::Cancelled
    );
    wait_clean();
    assert!(!f.0.join("cancelled.mp4").exists());
}
#[test]
fn caption_end_hidden_and_concurrent_plan_resources() {
    let f = Fixture::new();
    let mut p = project("visible");
    let mut hidden = p.subtitle_tracks[0].clone();
    hidden.id = "hidden".into();
    hidden.hidden = true;
    hidden.cues[0].id = "long".into();
    hidden.cues[0].end = Frame(8);
    p.subtitle_tracks.push(hidden);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let other = timeline::compile(&p, &f.0).unwrap();
    drop(plan);
    let end = timeline::preview(&other, &tools(), Frame(6), &CancelToken::default()).unwrap();
    assert!(end.rgba.as_chunks::<4>().0.iter().all(|p| p[0] == 0));
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(timeline::preview(&other, &tools(), Frame(4), &cancel).is_err());
    assert!(
        timeline::preview(&other, &tools(), Frame(4), &CancelToken::default())
            .unwrap()
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 200)
    );
    drop(other);
    assert!(
        std::fs::read_dir(f.0.join(".shotcut-rust-render"))
            .unwrap()
            .next()
            .is_none()
    );
}
#[test]
fn caption_playback_drop_reaps_before_resource_cleanup() {
    use shotcut::playback::{self, PlaybackStatus};
    let f = Fixture::new();
    let mut p = project("playback resource guard");
    p.subtitle_tracks[0].cues[0].end = Frame(90);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let mut playback = playback::start(plan, tools(), Frame(4)).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut seen = false;
    while std::time::Instant::now() < deadline {
        let snapshot = playback.poll();
        if let PlaybackStatus::Failed(e) = snapshot.status {
            panic!("{e}");
        }
        if let Some(frame) = snapshot.frame {
            assert!(
                frame
                    .image
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 100)
            );
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(seen);
    assert!(
        std::fs::read_dir(f.0.join(".shotcut-rust-render"))
            .unwrap()
            .next()
            .is_some()
    );
    drop(playback);
    for _ in 0..200 {
        if std::fs::read_dir(f.0.join(".shotcut-rust-render"))
            .unwrap()
            .next()
            .is_none()
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("playback resource leak after cancellation");
}
#[test]
fn long_caption_graph_uses_files_and_renders() {
    let f = Fixture::new();
    let mut p = project("%{n} literal");
    let original = p.subtitle_tracks[0].cues[0].clone();
    for i in 1..160 {
        let mut cue = original.clone();
        cue.id = format!("cue-{i:03}");
        p.subtitle_tracks[0].cues.push(cue);
    }
    let plan = timeline::compile(&p, &f.0).unwrap();
    assert!(plan.filtergraph().len() > 32768);
    let job = plan.video_job(&tools(), Frame(3)).unwrap();
    assert!(job.args.iter().map(|a| a.len()).sum::<usize>() < 4000);
    let frame = timeline::preview(&plan, &tools(), Frame(3), &CancelToken::default()).unwrap();
    assert!(frame.rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 200));
}
#[test]
fn cleanup_removes_only_owned_files() {
    let f = Fixture::new();
    let plan = timeline::compile(&project("owned cleanup"), &f.0).unwrap();
    let directory = std::fs::read_dir(f.0.join(".shotcut-rust-render"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let sentinel = directory.join("foreign-sentinel");
    std::fs::write(&sentinel, b"not renderer owned").unwrap();
    drop(plan);
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"not renderer owned");
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    std::fs::remove_file(sentinel).unwrap();
    std::fs::remove_dir(directory).unwrap();
}
#[test]
fn repeated_and_concurrent_equal_jobs_reuse_immutable_graphs() {
    let f = Fixture::new();
    let plan = timeline::compile(&project("cached literal"), &f.0).unwrap();
    let tools = tools();
    let first = plan.video_job(&tools, Frame(3)).unwrap();
    let directory = std::fs::read_dir(f.0.join(".shotcut-rust-render"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let count = std::fs::read_dir(&directory).unwrap().count();
    for _ in 0..128 {
        assert_eq!(plan.video_job(&tools, Frame(3)).unwrap().args, first.args);
    }
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), count);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(12));
    let jobs = std::thread::scope(|scope| {
        let threads = (0..12)
            .map(|_| {
                let barrier = barrier.clone();
                let plan = &plan;
                let tools = &tools;
                scope.spawn(move || {
                    barrier.wait();
                    plan.audio_job(tools, Frame(3)).unwrap()
                })
            })
            .collect::<Vec<_>>();
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), count + 1);
    for job in &jobs {
        assert_eq!(job.args, jobs[0].args);
        assert_eq!(
            shotcut::media::run(job, &CancelToken::default())
                .unwrap()
                .stdout
                .len(),
            3 * 1600 * 8
        );
    }
}
#[test]
fn distinct_stream_variants_are_bounded_without_evicting_raw_jobs() {
    let f = Fixture::new();
    let mut p = project("bounded graphs");
    p.subtitle_tracks[0].cues[0].end = Frame(70);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let tools = tools();
    let jobs = (0..64)
        .map(|k| plan.audio_job(&tools, Frame(k)).unwrap())
        .collect::<Vec<_>>();
    let directory = std::fs::read_dir(f.0.join(".shotcut-rust-render"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let count = std::fs::read_dir(&directory).unwrap().count();
    let error = plan.audio_job(&tools, Frame(64)).unwrap_err().to_string();
    assert!(error.contains("fresh plan"), "{error}");
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), count);
    for (k, job) in jobs.iter().enumerate() {
        assert_eq!(
            plan.audio_job(&tools, Frame(k as i64)).unwrap().args,
            job.args
        );
        assert_eq!(
            shotcut::media::run(job, &CancelToken::default())
                .unwrap()
                .stdout
                .len(),
            (70 - k) * 1600 * 8
        );
    }
}
#[test]
fn aggregate_stream_graph_bytes_fail_before_writing_over_limit() {
    let f = Fixture::new();
    let mut p = project("byte budget");
    p.subtitle_tracks[0].cues[0].end = Frame(100);
    let cue = p.subtitle_tracks[0].cues[0].clone();
    for k in 1..1500 {
        let mut next = cue.clone();
        next.id = format!("budget-{k}");
        p.subtitle_tracks[0].cues.push(next);
    }
    let plan = timeline::compile(&p, &f.0).unwrap();
    let directory = std::fs::read_dir(f.0.join(".shotcut-rust-render"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let tools = tools();
    let mut used = 0;
    let mut hit = false;
    for k in 0..64 {
        let before = std::fs::read_dir(&directory).unwrap().count();
        // Only video graphs include the 1,500 subtitle filters that drive the byte budget.
        match plan.video_job(&tools, Frame(k)) {
            Ok(job) => {
                let index = job
                    .args
                    .iter()
                    .position(|a| a == "-/filter_complex")
                    .unwrap();
                used += std::fs::metadata(&job.args[index + 1]).unwrap().len();
                assert!(used <= 16 * 1024 * 1024, "aggregate graph bytes {used}");
            }
            Err(error) => {
                assert!(error.to_string().contains("fresh plan"));
                assert_eq!(before, std::fs::read_dir(&directory).unwrap().count());
                hit = true;
                break;
            }
        }
    }
    assert!(hit, "byte cap was not reached before distinct-count cap");
}
