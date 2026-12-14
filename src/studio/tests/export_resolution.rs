use super::*;
use crate::render::timeline::{EncodingBackend, ExportResolution, ExportSettings};

fn fixture() -> (Studio, Receiver<Job>, AssetId) {
    let (mut studio, receiver) = queued();
    let id = AssetId::new("native-source").unwrap();
    let mut source = asset();
    source.duration = Frame(240);
    source.duration_rate = Rate::new(240, 1).unwrap();
    let video = source.video.as_mut().unwrap();
    video.width = 2048;
    video.height = 1080;
    video.frame_rate = Rate::new(240, 1).unwrap();
    studio.project.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    studio.project.assets.insert(id.clone(), source);
    studio.append(id.clone());
    studio.edit(Edit::SetNotes {
        notes: "retained edit".into(),
    });
    studio.edit(Edit::SetNotes {
        notes: "redo edit".into(),
    });
    studio.undo();
    studio.playhead = 7;
    studio.preview = Some(PreviewFrame {
        width: 2,
        height: 2,
        rgba: vec![17; 16],
    });
    studio.preview_revision = 91;
    studio.tools = Some(Toolchain {
        ffmpeg: "must-not-run".into(),
        ffprobe: "must-not-run".into(),
    });
    (studio, receiver, id)
}

#[test]
fn source_export_queues_prepared_geometry_without_document_edit() {
    let (mut studio, receiver, id) = fixture();
    let before = studio.project.clone();
    let selected = studio.selected.clone();
    let selected_track = studio.selected_track.clone();
    let stamp = studio.gesture_stamp();
    let histories = (studio.undo.len(), studio.redo.len());
    let dirty = studio.dirty;
    let saved = studio.saved_project.clone();
    let settings = ExportSettings {
        backend: EncodingBackend::Nvenc,
        ..ExportSettings::default()
    };
    studio.export_with_resolution(
        "source.mp4".into(),
        settings.clone(),
        ExportResolution::Source(id),
    );
    let job = receiver.try_recv().unwrap();
    let Work::Export {
        project,
        settings: captured,
        cancel,
        ..
    } = job.work
    else {
        panic!("expected prepared export")
    };
    let mut expected = before.clone();
    expected.profile.width = 2048;
    expected.profile.height = 1080;
    assert_eq!(project, expected);
    assert_eq!(project.profile.frame_rate, Rate::new(30000, 1001).unwrap());
    assert_eq!(captured, settings);
    assert!(!cancel.is_cancelled());
    assert_eq!(studio.project, before);
    assert_eq!(studio.saved_project, saved);
    assert_eq!(studio.selected, selected);
    assert_eq!(studio.selected_track, selected_track);
    assert_eq!(studio.gesture_stamp(), stamp);
    assert_eq!((studio.undo.len(), studio.redo.len()), histories);
    assert_eq!(studio.dirty, dirty);
    assert_eq!(studio.playhead, 7);
    assert_eq!(studio.preview_revision, 91);
    assert_eq!(studio.preview.as_ref().unwrap().rgba, vec![17; 16]);
    studio.cancel_export();
    assert!(cancel.is_cancelled());
    studio.redo();
    assert_eq!(studio.project.notes, "redo edit");
    studio.undo();
    assert_eq!(studio.project, before);
}

#[test]
fn legacy_settings_export_keeps_project_geometry() {
    let (mut studio, receiver, _) = fixture();
    let before = studio.project.clone();
    studio.export_with_settings("legacy.mp4".into(), ExportSettings::default());
    let Work::Export { project, .. } = receiver.try_recv().unwrap().work else {
        panic!()
    };
    assert_eq!(project, before);
    assert_eq!(studio.project, before);
}

#[test]
fn stale_and_invalid_source_rejected_before_job_admission() {
    for invalid in 0..4 {
        let (mut studio, receiver, id) = fixture();
        let reference = match invalid {
            0 => AssetId::new("unknown-source").unwrap(),
            1 => {
                studio.project.tracks[0].clips.clear();
                id
            }
            2 => {
                studio
                    .project
                    .assets
                    .get_mut(&id)
                    .unwrap()
                    .video
                    .as_mut()
                    .unwrap()
                    .width = 2049;
                id
            }
            _ => {
                studio
                    .project
                    .assets
                    .get_mut(&id)
                    .unwrap()
                    .video
                    .as_mut()
                    .unwrap()
                    .width = 4098;
                id
            }
        };
        let before = studio.project.clone();
        let stamp = studio.gesture_stamp();
        let ticket = studio.next_ticket;
        studio.export_with_resolution(
            "invalid.mp4".into(),
            ExportSettings::default(),
            ExportResolution::Source(reference),
        );
        assert!(
            !studio.exporting,
            "invalid reference admitted a job: {invalid}"
        );
        assert!(studio.jobs.is_empty());
        assert!(receiver.try_recv().is_err());
        assert!(studio.active_export.is_none());
        assert!(studio.export_cancel.is_none());
        assert_eq!(studio.next_ticket, ticket);
        assert!(studio.status.starts_with("Error:"), "{}", studio.status);
        assert_eq!(studio.project, before);
        assert_eq!(studio.gesture_stamp(), stamp);
        assert_eq!(studio.preview_revision, 91);
    }
}

#[test]
fn resolution_export_retains_busy_tools_settings_and_queue_guards() {
    let (mut studio, receiver, id) = fixture();
    studio.tools = None;
    studio.export_with_resolution(
        "no-tools.mp4".into(),
        ExportSettings::default(),
        ExportResolution::Source(id.clone()),
    );
    assert!(studio.status.contains("tools unavailable"));
    assert!(studio.jobs.is_empty());
    studio.tools = Some(Toolchain {
        ffmpeg: "must-not-run".into(),
        ffprobe: "must-not-run".into(),
    });
    let invalid = ExportSettings {
        audio_bitrate_kbps: 0,
        ..ExportSettings::default()
    };
    studio.export_with_resolution(
        "bad-settings.mp4".into(),
        invalid,
        ExportResolution::Source(id.clone()),
    );
    assert!(studio.status.contains("invalid export settings"));
    assert!(studio.jobs.is_empty());
    studio.export_with_resolution(
        "first.mp4".into(),
        ExportSettings::default(),
        ExportResolution::Source(id.clone()),
    );
    let _job = receiver.try_recv().unwrap();
    studio.export_with_resolution(
        "second.mp4".into(),
        ExportSettings::default(),
        ExportResolution::Source(AssetId::new("stale").unwrap()),
    );
    assert!(studio.status.contains("already running"));
    assert_eq!(studio.jobs.len(), 1);
    assert!(receiver.try_recv().is_err());
    studio.cancel_export();
    studio.sender = None;
    studio.export_with_resolution(
        "no-queue.mp4".into(),
        ExportSettings::default(),
        ExportResolution::Source(id),
    );
    assert!(!studio.exporting);
    assert!(studio.active_export.is_none());
    assert!(studio.export_cancel.is_none());
    assert_eq!(studio.jobs.last().unwrap().state, JobState::Failed);
}
