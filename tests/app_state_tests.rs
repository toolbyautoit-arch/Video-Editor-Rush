use shotcut::{
    app::{self, EditorApp},
    domain::{AssetId, Clip, Edit, Frame, MediaAsset, MediaInfo, Project, Rate, VideoInfo},
    media::Toolchain,
    project_io,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam/app-state-tests");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn media(id: &str, path: &str, duration: i64) -> (AssetId, MediaAsset) {
    let id = AssetId::new(id).unwrap();
    let asset = MediaAsset {
        path: path.into(),
        info: MediaInfo {
            duration: Frame(duration),
            video: VideoInfo {
                stream_index: 0,
                width: 1920,
                height: 1080,
                frame_rate: Rate::new(30, 1).unwrap(),
                time_base: Rate::new(1, 90_000).unwrap(),
                start_pts: 0,
            },
            audio: None,
        },
    };
    (id, asset)
}
fn project() -> Project {
    let mut p = Project::default();
    let (id, asset) = media("clip", "clip.mp4", 37);
    p.assets.insert(id.clone(), asset);
    p.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(0),
        out_frame: Frame(37),
    });
    p
}
fn settle(app: &mut EditorApp, predicate: impl Fn(&EditorApp) -> bool) {
    for _ in 0..500 {
        app.poll();
        if predicate(app) {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn new_app_has_empty_selection_and_playhead() {
    let app = EditorApp::new(None, PathBuf::from("."));
    assert!(app.project.track.clips.is_empty());
    assert_eq!(app.selected, None);
    assert_eq!(app.playhead, 0);
    assert!(app.preview.is_none());
}
#[test]
fn append_uses_project_rate_and_seek_clamps_to_valid_preview_range() {
    let mut app = EditorApp::new(None, PathBuf::from("."));
    let (id, asset) = media("clip", "clip.mp4", 37);
    app.project.assets.insert(id.clone(), asset);
    app.append(id);
    assert_eq!(app.project.track.clips[0].out_frame, Frame(37));
    assert_eq!(app.selected, Some(0));
    app.seek(-10);
    assert_eq!(app.playhead, 0);
    app.seek(1000);
    assert_eq!(app.playhead, 36);
}
#[test]
fn failed_edit_keeps_project_and_surfaces_error() {
    let mut app = EditorApp::new(None, PathBuf::from("."));
    let before = app.project.clone();
    app.edit(Edit::RippleDelete { clip: 0 });
    assert_eq!(app.project, before);
    assert!(app.status.to_lowercase().contains("error"));
}
#[test]
fn stale_open_result_cannot_replace_project_after_edit() {
    let scratch = Scratch::new();
    fs::write(scratch.path("clip.mp4"), b"media").unwrap();
    let original = project();
    project_io::save_new(&scratch.path("project.json"), &original).unwrap();
    let mut app = EditorApp::new(None, scratch.0.clone());
    app.open(scratch.path("project.json"));
    app.project = original.clone();
    app.selected = Some(0);
    app.edit(Edit::Trim {
        clip: 0,
        in_frame: Frame(1),
        out_frame: Frame(37),
    });
    let edited = app.project.clone();
    settle(&mut app, |a| a.status == "Edited");
    thread::sleep(Duration::from_millis(20));
    app.poll();
    assert_eq!(app.project, edited);
    assert_eq!(app.status, "Edited");
}
#[test]
fn stale_save_completion_does_not_replace_current_project_state() {
    let scratch = Scratch::new();
    fs::write(scratch.path("clip.mp4"), b"media").unwrap();
    let mut app = EditorApp::new(None, scratch.0.clone());
    app.project = project();
    app.save(scratch.path("saved.json"));
    assert!(app.saving);
    app.edit(Edit::Trim {
        clip: 0,
        in_frame: Frame(2),
        out_frame: Frame(37),
    });
    assert!(!app.saving);
    let expected = app.project.clone();
    thread::sleep(Duration::from_millis(30));
    app.poll();
    assert_eq!(app.project, expected);
    assert_eq!(app.base_dir, scratch.0);
}
#[test]
fn save_rebase_refuses_media_outside_destination_base() {
    let scratch = Scratch::new();
    let source = scratch.path("source");
    let dest = scratch.path("destination");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&dest).unwrap();
    fs::write(source.join("clip.mp4"), b"media").unwrap();
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "clip.mp4".into();
    let error = app::rebase_project_for_save(&p, &source, &dest).unwrap_err();
    assert!(error.to_lowercase().contains("outside"));
    assert!(!error.contains(".."));
}
#[test]
fn import_outside_base_reports_error_and_does_not_copy_media() {
    let scratch = Scratch::new();
    fs::write(scratch.path("outside.mp4"), b"media").unwrap();
    let base = scratch.path("base");
    fs::create_dir(&base).unwrap();
    let mut app = EditorApp::new(None, base.clone());
    app.import(scratch.path("outside.mp4"));
    settle(&mut app, |a| a.status.starts_with("Error importing:"));
    assert!(app.status.to_lowercase().contains("outside"));
    assert!(app.project.assets.is_empty());
    assert_eq!(fs::read(scratch.path("outside.mp4")).unwrap(), b"media");
}
#[test]
fn preview_failure_is_visible_and_stale_requests_do_not_publish_frames() {
    let scratch = Scratch::new();
    let tools = Toolchain {
        ffmpeg: "missing-ffmpeg".into(),
        ffprobe: "missing-ffprobe".into(),
    };
    let mut app = EditorApp::new(Some(tools), scratch.0.clone());
    app.project = project();
    app.seek(0);
    app.seek(1);
    settle(&mut app, |a| a.status.starts_with("Error previewing:"));
    assert!(app.preview.is_none());
    assert!(app.preview_revision > 0);
}

#[test]
fn editing_clears_preparing_export_before_stale_worker_reply() {
    let tools = Toolchain {
        ffmpeg: "missing-ffmpeg".into(),
        ffprobe: "missing-ffprobe".into(),
    };
    let mut app = EditorApp::new(Some(tools), PathBuf::from("."));
    app.project = project();
    app.export("unused.mp4".into());
    assert!(app.exporting);
    app.edit(Edit::Trim {
        clip: 0,
        in_frame: Frame(1),
        out_frame: Frame(37),
    });
    assert!(!app.exporting);
    app.poll();
    assert!(!app.exporting);
}
#[test]
fn save_then_import_is_explicitly_rejected_before_poll() {
    let scratch = Scratch::new();
    let mut app = EditorApp::new(None, scratch.0.clone());
    app.save(scratch.path("saved.json"));
    app.import(scratch.path("clip.mp4"));
    assert_eq!(
        app.status,
        "Error: cannot import while a project save is pending"
    );
    assert!(app.project.assets.is_empty());
}
