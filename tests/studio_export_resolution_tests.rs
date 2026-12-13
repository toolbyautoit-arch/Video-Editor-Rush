use shotcut::{
    media::Toolchain,
    render::timeline::{ExportResolution, ExportSettings},
    studio::{JobState, Studio},
    timeline::{Asset, AssetId, Clip, Effects, Frame, Rate, SourceFrame, VideoInfo},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn fixture() -> (Studio, AssetId) {
    let mut studio = Studio::new(
        Some(Toolchain {
            ffmpeg: "must-not-run".into(),
            ffprobe: "must-not-run".into(),
        }),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    );
    let id = AssetId::new("missing-source").unwrap();
    studio.project.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    studio.project.assets.insert(
        id.clone(),
        Asset {
            path: ".agentteam/track-native-resolution/intentionally-absent-source.mkv".into(),
            duration: Frame(240),
            duration_rate: Rate::new(240, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 2048,
                height: 1080,
                frame_rate: Rate::new(240, 1).unwrap(),
                time_base: Rate::new(1, 240).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    studio.project.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id.clone(),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(7),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(1)),
    });
    (studio, id)
}

#[test]
fn stale_source_is_rejected_without_bogus_running_job() {
    let (mut studio, _) = fixture();
    let before = studio.project.clone();
    studio.export_with_resolution(
        "unused.mp4".into(),
        ExportSettings::default(),
        ExportResolution::Source(AssetId::new("stale").unwrap()),
    );
    assert!(!studio.exporting);
    assert!(studio.jobs.is_empty());
    assert!(studio.status.contains("stale"), "{}", studio.status);
    assert_eq!(studio.project, before);
}

#[test]
fn missing_source_file_fails_without_fallback_or_document_mutation() {
    let (mut studio, id) = fixture();
    let destination = studio
        .base_dir
        .join(".agentteam/track-native-resolution/missing-source-no-output.mp4");
    assert!(!destination.exists());
    assert!(
        !studio
            .base_dir
            .join(&studio.project.assets[&id].path)
            .exists()
    );
    let before = studio.project.clone();
    let stamp = studio.gesture_stamp();
    let preview_revision = studio.preview_revision;
    studio.export_with_resolution(
        destination.clone(),
        ExportSettings::default(),
        ExportResolution::Source(id),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while studio.exporting && Instant::now() < deadline {
        studio.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !studio.exporting,
        "missing-source preparation did not terminate"
    );
    assert_eq!(studio.jobs.len(), 1);
    assert_eq!(studio.jobs[0].state, JobState::Failed);
    assert!(studio.status.contains("Error"), "{}", studio.status);
    assert!(!destination.exists());
    assert_eq!(studio.project, before);
    assert_eq!(studio.gesture_stamp(), stamp);
    assert_eq!(studio.preview_revision, preview_revision);
    assert!(!studio.dirty);
    assert!(!studio.can_undo());
    assert!(!studio.can_redo());
}
