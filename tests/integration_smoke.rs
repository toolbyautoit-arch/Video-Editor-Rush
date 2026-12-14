use shotcut::{
    domain::{AssetId, Edit, Frame, MediaAsset, Project},
    media::{self, CancelToken, JobSpec, Toolchain, run},
    project_io::{load, save_new},
    render::{self, ExportEvent},
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "integration-smoke-{}-{}",
                std::process::id(),
                NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).expect("create integration fixture directory");
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tools_or_skip() -> Option<Toolchain> {
    match Toolchain::discover() {
        Ok(tools) => Some(tools),
        Err(error) => {
            eprintln!("integration smoke skipped: FFmpeg/ffprobe unavailable: {error}");
            None
        }
    }
}

fn generate_fixture(path: &Path, tools: &Toolchain) {
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=160x90:r=30:d=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=3",
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c:v",
        "mpeg4",
        "-q:v",
        "8",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-shortest",
    ]
    .into_iter()
    .map(OsString::from)
    .chain([path.as_os_str().to_owned()])
    .collect();
    run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .expect("generate tiny audiovisual fixture with FFmpeg");
}

fn directory_entries(path: &Path) -> BTreeSet<OsString> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}

fn assert_export_rejected(plan: &render::RenderPlan, tools: &Toolchain, destination: PathBuf) {
    let handle = match render::start_export(plan.clone(), tools.clone(), destination) {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("export correctly refused before worker start: {error}");
            return;
        }
    };
    loop {
        match handle
            .events
            .recv_timeout(Duration::from_secs(30))
            .expect("protected export should terminate")
        {
            ExportEvent::Failed(error) => {
                assert!(!error.is_empty(), "refusal must provide a diagnostic");
                break;
            }
            ExportEvent::Progress(_) => {}
            other => panic!("protected export was not refused: {other:?}"),
        }
    }
}

fn ffprobe_export(path: &Path, tools: &Toolchain) -> serde_json::Value {
    let args = [
        "-v",
        "error",
        "-count_frames",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,sample_rate,channels,nb_read_frames",
        "-of",
        "json",
    ]
    .into_iter()
    .map(OsString::from)
    .chain([path.as_os_str().to_owned()])
    .collect();
    let output = run(
        &JobSpec {
            executable: tools.ffprobe.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .expect("ffprobe exported MP4");
    serde_json::from_slice(&output.stdout).expect("parse exported stream metadata")
}

#[test]
fn ffmpeg_project_preview_export_round_trip_and_protection_smoke() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let fixture = Fixture::new();
    let media_dir = fixture.path("media");
    fs::create_dir_all(&media_dir).unwrap();
    let source = media_dir.join("generated 東京.mp4");
    generate_fixture(&source, &tools);
    let source_bytes_before = fs::read(&source).unwrap();

    let probed = media::probe(&source, &tools).expect("probe generated source media");
    assert_eq!((probed.video.width, probed.video.height), (160, 90));
    assert!(probed.audio.is_some(), "fixture must contain audio");
    assert!(
        probed
            .duration_at(Project::default().profile.frame_rate)
            .unwrap()
            .0
            >= 90
    );

    let asset_id = AssetId::new("generated-audiovisual").unwrap();
    let mut project = Project::default();
    project.assets.insert(
        asset_id.clone(),
        MediaAsset {
            path: PathBuf::from("media/generated 東京.mp4"),
            info: probed.clone(),
        },
    );
    let duration = probed.duration_at(project.profile.frame_rate).unwrap();
    project = media_edit(
        project,
        Edit::Append {
            asset_id,
            in_frame: Frame(0),
            out_frame: duration,
        },
    );
    let split_at = Frame(duration.0 / 2);
    project = media_edit(project, Edit::Split { at: split_at });
    project = media_edit(
        project,
        Edit::Trim {
            clip: 0,
            in_frame: Frame(3),
            out_frame: Frame(split_at.0 - 3),
        },
    );
    project = media_edit(project, Edit::Reorder { from: 0, to: 1 });
    assert_eq!(project.track.clips.len(), 2);
    assert_eq!(project.track.clips[0].in_frame, split_at);
    assert_eq!(project.track.clips[1].in_frame, Frame(3));

    let project_path = fixture.path("edited-project.json");
    save_new(&project_path, &project).expect("save a new project file");
    let (loaded, diagnostics) = load(&project_path).expect("load saved project");
    assert_eq!(
        loaded, project,
        "round trip preserves edits and relative media path"
    );
    assert!(diagnostics.missing.is_empty());

    let plan = render::compile(&loaded, &fixture.0).expect("compile shared render plan");
    let canonical_source = source.canonicalize().unwrap();
    assert_eq!(
        plan.inputs,
        vec![canonical_source.clone(), canonical_source]
    );
    assert_eq!(plan.total_frames, loaded.duration().unwrap().0);
    let preview = render::preview(&plan, &tools, Frame(0), &CancelToken::default())
        .expect("decode a real preview frame");
    assert_eq!((preview.width, preview.height), (1280, 720));
    assert_eq!(
        preview.rgba.len(),
        preview.width as usize * preview.height as usize * 4
    );
    assert!(preview.rgba.iter().any(|channel| *channel != 0));

    assert_export_rejected(&plan, &tools, source.clone());
    assert_eq!(fs::read(&source).unwrap(), source_bytes_before);
    let protected_destination = fixture.path("already-exists.mp4");
    fs::write(&protected_destination, b"keep existing bytes").unwrap();
    assert_export_rejected(&plan, &tools, protected_destination.clone());
    assert_eq!(
        fs::read(&protected_destination).unwrap(),
        b"keep existing bytes"
    );
    let saved_project_bytes = fs::read(&project_path).unwrap();
    assert!(save_new(&project_path, &loaded).is_err());
    assert_eq!(fs::read(&project_path).unwrap(), saved_project_bytes);

    let destination = fixture.path("rendered.mp4");
    let handle = render::start_export(plan.clone(), tools.clone(), destination.clone())
        .expect("start export to a new path");
    let mut saw_progress = false;
    let completed = loop {
        match handle
            .events
            .recv_timeout(Duration::from_secs(90))
            .expect("export should produce a terminal event")
        {
            ExportEvent::Progress(value) => {
                assert!((0.0..=1.0).contains(&value));
                saw_progress = true;
            }
            ExportEvent::Completed(path) => break path,
            ExportEvent::Cancelled => panic!("unexpected export cancellation"),
            ExportEvent::Failed(error) => panic!("export failed: {error}"),
        }
    };
    assert!(saw_progress, "FFmpeg export should report real progress");
    assert_eq!(completed, destination);
    assert!(destination.is_file());

    let metadata = ffprobe_export(&destination, &tools);
    let streams = metadata["streams"].as_array().expect("ffprobe streams");
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"] == "video")
        .expect("exported video stream");
    assert_eq!(video["width"].as_u64(), Some(1280));
    assert_eq!(video["height"].as_u64(), Some(720));
    assert_eq!(video["pix_fmt"].as_str(), Some("yuv420p"));
    assert_eq!(video["avg_frame_rate"].as_str(), Some("30/1"));
    assert_eq!(
        video["nb_read_frames"].as_str(),
        Some(plan.total_frames.to_string().as_str())
    );
    let audio = streams
        .iter()
        .find(|stream| stream["codec_type"] == "audio")
        .expect("export preserves audio");
    assert_eq!(audio["codec_name"].as_str(), Some("aac"));
    assert_eq!(audio["sample_rate"].as_str(), Some("48000"));
    assert_eq!(audio["channels"].as_u64(), Some(2));
    assert_eq!(fs::read(&source).unwrap(), source_bytes_before);

    // Exercise cancellation against a separate fresh export. A tiny clip may finish before
    // the cancellation request reaches the worker; either terminal outcome must be clean.
    let entries_before_cancel = directory_entries(&fixture.0);
    let cancelled_destination = fixture.path("cancelled.mp4");
    let cancel_handle = render::start_export(plan, tools, cancelled_destination.clone())
        .expect("start second export for cancellation smoke");
    cancel_handle.cancel.cancel();
    let terminal = loop {
        match cancel_handle
            .events
            .recv_timeout(Duration::from_secs(90))
            .expect("cancelled export should terminate")
        {
            ExportEvent::Progress(_) => {}
            terminal @ (ExportEvent::Completed(_) | ExportEvent::Cancelled) => break terminal,
            ExportEvent::Failed(error) => panic!("cancellation smoke export failed: {error}"),
        }
    };
    match terminal {
        ExportEvent::Cancelled => {
            assert!(!cancelled_destination.exists());
            assert_eq!(
                directory_entries(&fixture.0),
                entries_before_cancel,
                "cancel removes private staging files"
            );
        }
        ExportEvent::Completed(path) => {
            assert!(path.is_file());
            let mut expected_entries = entries_before_cancel;
            expected_entries.insert(path.file_name().unwrap().to_owned());
            assert_eq!(
                directory_entries(&fixture.0),
                expected_entries,
                "completed export leaves no private stage"
            );
            eprintln!("cancellation raced with an already completed tiny export");
        }
        _ => unreachable!(),
    }
    assert_eq!(fs::read(&source).unwrap(), source_bytes_before);

    // Restore-on-exit is unnecessary inside this disposable fixture, but missing
    // media must remain explicit rather than silently changing the saved timeline.
    fs::remove_file(&source).unwrap();
    let (missing_project, diagnostics) = load(&project_path).unwrap();
    assert_eq!(missing_project, loaded);
    assert_eq!(diagnostics.missing.len(), 1);
    assert!(render::compile(&missing_project, &fixture.0).is_err());
}

fn media_edit(project: Project, edit: Edit) -> Project {
    shotcut::domain::apply(&project, edit).expect("apply timeline edit")
}
