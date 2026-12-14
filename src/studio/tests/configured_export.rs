use super::*;
use crate::render::timeline::{
    EncodingBackend, ExportContainer, ExportOptions, ExportPreset, ExportQuality, ExportSettings,
    VideoCodec,
};

fn queued() -> (Studio, Receiver<Job>) {
    let mut studio = Studio::new(
        Some(Toolchain {
            ffmpeg: "must-not-run-ffmpeg".into(),
            ffprobe: "must-not-run-ffprobe".into(),
        }),
        ".".into(),
    );
    let (sender, receiver) = mpsc::sync_channel(IO_CAPACITY);
    studio.sender = Some(sender);
    (studio, receiver)
}

fn hardware_settings() -> ExportSettings {
    ExportSettings {
        container: ExportContainer::Mp4,
        video_codec: VideoCodec::Hevc,
        backend: EncodingBackend::Nvenc,
        quality: ExportQuality::Quantizer(17),
        audio_bitrate_kbps: 320,
    }
}

#[test]
fn configured_export_snapshots_typed_settings_and_document_without_mutating_legacy_options() {
    let (mut studio, receiver) = queued();
    studio.project.notes = "captured document".into();
    let legacy = studio.export_options.clone();
    let mut draft = hardware_settings();
    let expected = draft.clone();
    studio.export_with_settings("exact-name.webm".into(), draft.clone());
    draft.backend = EncodingBackend::Cpu;
    draft.quality = ExportQuality::Quantizer(42);
    studio.export_options.crf = 41;
    studio.project.notes = "subsequent draft".into();
    let job = receiver.try_recv().unwrap();
    assert_eq!(job.generation, studio.generation.load(Ordering::Acquire));
    assert_eq!(job.revision, studio.revision);
    let Work::Export {
        path,
        project,
        base,
        tools,
        settings,
        cancel,
    } = job.work
    else {
        panic!("expected configured export");
    };
    assert_eq!(path, PathBuf::from("exact-name.webm"));
    assert_eq!(base, PathBuf::from("."));
    assert_eq!(tools.ffmpeg, PathBuf::from("must-not-run-ffmpeg"));
    assert_eq!(project.notes, "captured document");
    assert_eq!(settings, expected);
    assert_ne!(settings, draft);
    assert!(!cancel.is_cancelled());
    assert_eq!(legacy.preset, studio.export_options.preset);
    assert_eq!(studio.export_options.crf, 41);
    assert_eq!(studio.jobs[0].state, JobState::Preparing);
    assert!(studio.jobs[0].message.contains("Preparing"));
    assert!(studio.jobs[0].message.contains("hevc_nvenc"));
    assert!(studio.jobs[0].message.contains("17"));
}

#[test]
fn legacy_export_options_remain_exact_cpu_adapter() {
    for (preset, container, codec) in [
        (
            ExportPreset::H264Mp4,
            ExportContainer::Mp4,
            VideoCodec::H264,
        ),
        (
            ExportPreset::HevcMp4,
            ExportContainer::Mp4,
            VideoCodec::Hevc,
        ),
        (
            ExportPreset::Vp9Webm,
            ExportContainer::WebM,
            VideoCodec::Vp9,
        ),
    ] {
        let (mut studio, receiver) = queued();
        let options = ExportOptions {
            preset,
            crf: 31,
            audio_bitrate_kbps: 256,
        };
        studio.export_options = options.clone();
        studio.export("unchanged.destination".into());
        let Work::Export { settings, path, .. } = receiver.try_recv().unwrap().work else {
            panic!("expected legacy export adapter");
        };
        assert_eq!(settings.container, container);
        assert_eq!(settings.video_codec, codec);
        assert_eq!(settings.backend, EncodingBackend::Cpu);
        assert_eq!(settings.quality, ExportQuality::Quantizer(31));
        assert_eq!(settings.audio_bitrate_kbps, 256);
        assert_eq!(studio.export_options, options);
        assert_eq!(path, PathBuf::from("unchanged.destination"));
    }
}

#[test]
fn invalid_settings_do_not_enqueue_or_write_and_do_not_bypass_busy_guards() {
    let (mut studio, receiver) = queued();
    let mut invalid = hardware_settings();
    invalid.container = ExportContainer::WebM;
    let destination =
        PathBuf::from(".agentteam/editor-upgrade/invalid-settings-must-not-exist.mp4");
    assert!(!destination.exists());
    studio.export_with_settings(destination.clone(), invalid.clone());
    assert!(!studio.exporting);
    assert!(studio.jobs.is_empty());
    assert!(receiver.try_recv().is_err());
    assert!(studio.status.starts_with("Error:"));
    assert!(!destination.exists());

    studio.export_with_settings("active.mp4".into(), hardware_settings());
    let _active = receiver.try_recv().unwrap();
    studio.export_with_settings(destination.clone(), invalid);
    assert!(studio.status.contains("already running"));
    assert_eq!(studio.jobs.len(), 1);
    assert!(receiver.try_recv().is_err());
    assert!(!destination.exists());
}

#[test]
fn configured_cancelled_preparation_late_handle_cannot_revive_or_replace_new_export() {
    for invalidate in 0..3 {
        let (mut studio, receiver) = queued();
        studio.export_with_settings("old.mp4".into(), hardware_settings());
        let old = receiver.try_recv().unwrap();
        let Work::Export { cancel, .. } = &old.work else {
            panic!()
        };
        let old_cancel = cancel.clone();
        match invalidate {
            0 => studio.cancel_export(),
            1 => studio.edit(Edit::SetNotes {
                notes: "new revision".into(),
            }),
            _ => studio.new_project(),
        }
        assert!(old_cancel.is_cancelled());
        assert_eq!(studio.jobs[0].state, JobState::Cancelled);
        studio.export_with_settings("new.mp4".into(), hardware_settings());
        let new = receiver.try_recv().unwrap();
        let late_handle_cancel = CancelToken::default();
        let (_events, receiver) = mpsc::channel();
        studio.accept_reply(Reply {
            generation: old.generation,
            revision: old.revision,
            ticket: old.ticket,
            done: Done::Export {
                cancel: old_cancel,
                result: Ok(ExportHandle {
                    cancel: late_handle_cancel.clone(),
                    events: receiver,
                }),
            },
        });
        assert!(late_handle_cancel.is_cancelled());
        assert!(studio.export_handle.is_none());
        assert!(studio.exporting);
        assert_eq!(studio.active_export, Some(new.ticket));
        assert_eq!(studio.jobs[0].state, JobState::Cancelled);
        assert_eq!(studio.jobs[1].state, JobState::Preparing);
    }
}

#[test]
fn configured_export_keeps_relink_tools_and_queue_guards() {
    let (mut studio, receiver) = queued();
    let mut invalid = hardware_settings();
    invalid.audio_bitrate_kbps = 0;
    studio.tools = None;
    studio.export_with_settings("missing-tools.mp4".into(), invalid.clone());
    assert!(studio.status.contains("tools unavailable"));
    assert!(studio.jobs.is_empty());
    assert!(receiver.try_recv().is_err());

    studio.pending_search = Some(PendingSearch {
        generation: 0,
        revision: 0,
        ticket: 0,
        project: studio.project.clone(),
        base: studio.base_dir.clone(),
        cancel: CancelToken::default(),
    });
    studio.export_with_settings("pending-relink.mp4".into(), invalid);
    assert!(studio.status.contains("reconnect is pending"));
    assert!(studio.jobs.is_empty());
    assert!(receiver.try_recv().is_err());
    studio.pending_search = None;
    studio.tools = Some(Toolchain {
        ffmpeg: "must-not-run".into(),
        ffprobe: "must-not-run".into(),
    });
    studio.sender = None;
    studio.export_with_settings("queue-unavailable.mp4".into(), hardware_settings());
    assert!(!studio.exporting);
    assert!(studio.active_export.is_none());
    assert!(studio.export_cancel.is_none());
    assert_eq!(studio.jobs[0].state, JobState::Failed);
    assert!(studio.jobs[0].message.contains("queue"));
    assert!(studio.jobs[0].message.contains("hevc_nvenc"));
}

#[test]
fn configured_jobs_are_bounded_and_keep_encoder_quality_through_terminal_state() {
    let (mut studio, receiver) = queued();
    for n in 0..HISTORY_LIMIT + 3 {
        studio.export_with_settings(format!("{n}.mp4").into(), hardware_settings());
        let _ = receiver.try_recv().unwrap();
        studio.cancel_export();
    }
    assert_eq!(studio.jobs.len(), HISTORY_LIMIT);
    assert!(studio.jobs.iter().all(|job| {
        job.state == JobState::Cancelled
            && job.message.contains("hevc_nvenc")
            && job.message.contains("17")
    }));
}
#[test]
fn active_preparation_with_terminal_shared_cancel_must_not_be_abandoned() {
    for buffered_handle in [false, true] {
        let (mut studio, requests) = queued();
        studio.export("existing.mp4".into());
        let request = requests.try_recv().unwrap();
        let Work::Export { cancel, .. } = &request.work else {
            panic!()
        };
        // The resource relay drops its inner handle after a fast terminal failure,
        // setting the shared token before Studio has accepted the startup reply.
        cancel.cancel();
        let result = if buffered_handle {
            let (sender, events) = mpsc::channel();
            sender
                .send(ExportEvent::Failed("destination already exists".into()))
                .unwrap();
            Ok(ExportHandle {
                cancel: cancel.clone(),
                events,
            })
        } else {
            Err("export cancelled or obsolete".into())
        };
        studio.accept_reply(Reply {
            generation: request.generation,
            revision: request.revision,
            ticket: request.ticket,
            done: Done::Export {
                cancel: cancel.clone(),
                result,
            },
        });
        studio.poll();
        assert!(
            !studio.exporting,
            "current terminal preparation was abandoned"
        );
        assert_eq!(studio.jobs.last().unwrap().state, JobState::Failed);
    }
}
