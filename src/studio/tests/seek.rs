//! Deterministic scheduler tests: replace the scrub mailbox with an unserviced
//! slot, then perform the same dequeue/publication transitions as its worker.
//! No decoder, timing assumption, or production-only test hook is needed.
use super::*;

fn ready() -> (Studio, Receiver<Job>) {
    let (mut s, rx) = queued();
    {
        let mut slot = s.preview_slot.0.lock().unwrap();
        slot.stop = true;
    }
    s.preview_slot.1.notify_one();
    s.preview_slot = Arc::new((Mutex::new(PreviewSlot::default()), Condvar::new()));
    s.tools = Some(Toolchain {
        ffmpeg: "unused".into(),
        ffprobe: "unused".into(),
    });
    let id = AssetId::new("seek-fixture").unwrap();
    s.project.assets.insert(id.clone(), asset());
    s.append(id);
    s.invalidate_preview(false);
    (s, rx)
}

fn image(value: u8) -> PreviewFrame {
    PreviewFrame {
        width: 1,
        height: 1,
        rgba: vec![value, value, value, 255],
    }
}

fn activate(s: &Studio) -> PreviewJob {
    let mut slot = s.preview_slot.0.lock().unwrap();
    let job = slot.pending.take().expect("scheduled preview");
    slot.active = Some(job.cancel.clone());
    job
}

fn complete(s: &Studio, job: &PreviewJob, result: Outcome<PreviewFrame>) {
    let mut slot = s.preview_slot.0.lock().unwrap();
    slot.active = None;
    slot.completed = Some(PreviewReply {
        generation: job.generation,
        revision: job.revision,
        request: job.request,
        result,
    });
}

#[test]
fn identical_pending_seek_reuses_request_and_uncancelled_job() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let request = s.request;
    let cancel = s
        .preview_slot
        .0
        .lock()
        .unwrap()
        .pending
        .as_ref()
        .unwrap()
        .cancel
        .clone();
    for _ in 0..4 {
        s.seek(12); // repeated ruler motion and final release
    }
    assert_eq!(
        s.request, request,
        "identical pending seek must not restart"
    );
    assert!(!cancel.is_cancelled());
    assert_eq!(
        s.preview_slot
            .0
            .lock()
            .unwrap()
            .pending
            .as_ref()
            .unwrap()
            .frame,
        Frame(12)
    );
}

#[test]
fn identical_active_seek_does_not_cancel_or_enqueue_again() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let active = activate(&s);
    s.seek(12);
    assert!(
        !active.cancel.is_cancelled(),
        "same-target active decoder is useful"
    );
    assert_eq!(s.request, active.request);
    assert!(s.preview_slot.0.lock().unwrap().pending.is_none());
    complete(&s, &active, Ok(image(12)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
}

#[test]
fn identical_completed_success_is_reused_before_and_after_poll() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let job = activate(&s);
    complete(&s, &job, Ok(image(12)));
    s.seek(12);
    assert_eq!(
        s.request, job.request,
        "unpolled success must not be discarded"
    );
    s.poll();
    let revision = s.preview_revision;
    s.seek(12);
    assert_eq!(
        s.request, job.request,
        "accepted success must not decode again"
    );
    assert_eq!(s.preview_revision, revision);
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
    assert!(s.preview_slot.0.lock().unwrap().pending.is_none());
}

#[test]
fn identity_uses_clamped_render_target_not_raw_seek_argument() {
    let (mut s, _rx) = ready();
    s.seek(29);
    let job = activate(&s);
    s.seek(300);
    assert_eq!(s.playhead, 30); // existing end-of-timeline transport policy
    assert_eq!(
        s.request, job.request,
        "end position still renders the last frame"
    );
    assert!(!job.cancel.is_cancelled());
    s.seek(-100);
    let zero = activate(&s);
    assert_eq!(zero.frame, Frame(0));
    s.seek(0);
    assert_eq!(s.request, zero.request);
    assert!(!zero.cancel.is_cancelled());
}

#[test]
fn different_target_cancels_active_and_only_latest_pending_survives() {
    let (mut s, _rx) = ready();
    s.seek(5);
    let active = activate(&s);
    s.seek(8);
    let middle = s
        .preview_slot
        .0
        .lock()
        .unwrap()
        .pending
        .as_ref()
        .unwrap()
        .cancel
        .clone();
    s.seek(9);
    assert!(active.cancel.is_cancelled());
    assert!(middle.is_cancelled());
    let slot = s.preview_slot.0.lock().unwrap();
    let latest = slot.pending.as_ref().unwrap();
    assert_eq!(latest.frame, Frame(9));
    assert_eq!(latest.request, s.request);
    assert!(!latest.cancel.is_cancelled());
    assert!(slot.completed.is_none());
}

#[test]
fn same_target_retries_failed_preview_before_and_after_poll() {
    for poll_error in [false, true] {
        let (mut s, _rx) = ready();
        s.preview = Some(image(1));
        s.seek(12);
        let failed = activate(&s);
        complete(&s, &failed, Err("controlled decode failure".into()));
        if poll_error {
            s.poll();
            assert!(s.status.contains("controlled decode failure"));
        }
        s.seek(12);
        assert_ne!(
            s.request, failed.request,
            "failure cannot poison retry identity"
        );
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(1).rgba);
        let retry = activate(&s);
        complete(&s, &retry, Ok(image(12)));
        s.poll();
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
    }
}

#[test]
fn same_target_retries_cancelled_pending_and_active_work() {
    for active in [false, true] {
        let (mut s, _rx) = ready();
        s.seek(12);
        let request = s.request;
        if active {
            activate(&s).cancel.cancel();
        } else {
            s.preview_slot
                .0
                .lock()
                .unwrap()
                .pending
                .as_ref()
                .unwrap()
                .cancel
                .cancel();
        }
        s.seek(12);
        assert_ne!(s.request, request, "cancelled work cannot suppress retry");
        let retry = activate(&s);
        assert!(!retry.cancel.is_cancelled());
    }
}

#[test]
fn document_edit_refreshes_identical_target_and_old_result_is_rejected() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let old = activate(&s);
    s.edit(Edit::SetNotes {
        notes: "new revision".into(),
    });
    assert!(old.cancel.is_cancelled());
    assert_ne!(s.revision, old.revision);
    let current = s.request;
    s.seek(12);
    assert_eq!(
        s.request, current,
        "new revision's pending request is reusable"
    );
    complete(&s, &old, Ok(image(99)));
    s.poll();
    assert!(s.preview.is_none());
    let new = activate(&s);
    assert_eq!(new.revision, s.revision);
    complete(&s, &new, Ok(image(12)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
}

#[test]
fn generation_change_cannot_reuse_previous_document_preview() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let old = activate(&s);
    complete(&s, &old, Ok(image(12)));
    s.poll();
    s.invalidate_generation();
    s.seek(12);
    assert_ne!(s.request, old.request);
    let new = activate(&s);
    assert_ne!(new.generation, old.generation);
    assert_eq!(new.frame, old.frame);
    let status = s.status.clone();
    complete(&s, &old, Err("old document".into()));
    s.poll();
    assert_eq!(s.status, status);
    complete(&s, &new, Ok(image(22)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(22).rgba);
}

#[test]
fn explicit_refresh_and_invalidation_remain_effective_at_same_target() {
    let (mut s, _rx) = ready();
    s.seek(12);
    let old = activate(&s);
    s.request_preview(); // forced refresh is deliberately not a seek dedup
    assert!(old.cancel.is_cancelled());
    assert_ne!(s.request, old.request);
    let refresh = activate(&s);
    complete(&s, &refresh, Ok(image(12)));
    s.poll();
    s.invalidate_preview(false); // keep last-good image, but no valid identity
    s.seek(12);
    assert_ne!(s.request, refresh.request);
    assert!(s.preview_slot.0.lock().unwrap().pending.is_some());
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
}

#[test]
fn late_same_revision_obsolete_request_images_and_errors_are_filtered() {
    let (mut s, _rx) = ready();
    s.preview = Some(image(1));
    s.seek(5);
    let old = activate(&s);
    s.seek(9);
    assert_eq!(s.revision, old.revision);
    assert_ne!(s.request, old.request);
    let status = s.status.clone();
    let presentation = s.preview_revision;
    for result in [Ok(image(99)), Err("late obsolete error".into())] {
        complete(&s, &old, result);
        s.poll();
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(1).rgba);
        assert_eq!(s.preview_revision, presentation);
        assert_eq!(s.status, status);
    }
    let latest = activate(&s);
    complete(&s, &latest, Ok(image(9)));
    s.poll();
    complete(&s, &old, Err("even later obsolete error".into()));
    s.poll();
    s.seek(9);
    assert_eq!(
        s.request, latest.request,
        "obsolete error cannot invalidate success"
    );
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(9).rgba);
    assert_eq!(s.status, status);
}

#[test]
fn playing_seek_still_pauses_cancels_preparation_and_never_auto_resumes() {
    let (mut s, rx) = ready();
    s.seek(12);
    s.toggle_playback();
    let playback = rx.try_recv().unwrap();
    let Work::Playback { cancel, .. } = playback.work else {
        panic!("playback request")
    };
    assert!(s.playing);
    s.seek(12);
    assert!(!s.playing);
    assert!(!s.audio_available);
    assert!(cancel.is_cancelled());
    let still = activate(&s);
    s.seek(12); // release at the same target must remain paused and reuse still
    assert!(!s.playing);
    assert!(!still.cancel.is_cancelled());
    assert_eq!(s.request, still.request);
    assert!(
        rx.try_recv().is_err(),
        "seek must not enqueue playback restart"
    );
    complete(&s, &still, Ok(image(12)));
    s.poll();
    assert!(!s.playing);
}

#[test]
fn bare_playhead_equality_without_valid_work_does_not_suppress_preview() {
    let (mut s, _rx) = ready();
    s.tools = None;
    s.seek(12);
    let request = s.request;
    assert!(s.preview_slot.0.lock().unwrap().pending.is_none());
    s.tools = Some(Toolchain {
        ffmpeg: "unused".into(),
        ffprobe: "unused".into(),
    });
    s.seek(12);
    assert_ne!(s.request, request);
    assert_eq!(activate(&s).frame, Frame(12));
}

#[test]
fn pause_and_resume_reuse_outstanding_playback() {
    let (mut s, rx) = ready();
    s.toggle_playback();
    let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
        panic!("playback request")
    };
    let request = s.playback_request;
    assert!(!paused.load(Ordering::Acquire));
    s.toggle_playback();
    assert!(!s.playing);
    assert!(paused.load(Ordering::Acquire));
    s.poll();
    s.toggle_playback();
    assert!(s.playing);
    assert!(!paused.load(Ordering::Acquire));
    assert!(!cancel.is_cancelled());
    assert_eq!(s.playback_request, request);
    assert!(rx.try_recv().is_err());
}
#[test]
fn paused_playback_is_discarded_on_seek_edit_or_stop() {
    let actions: [fn(&mut Studio); 3] = [|s| s.seek(12), Studio::changed, Studio::stop_playback];
    for invalidate in actions {
        let (mut s, rx) = ready();
        s.toggle_playback();
        let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
            panic!("playback request")
        };
        s.toggle_playback();
        invalidate(&mut s);
        assert!(cancel.is_cancelled());
        assert!(!s.playing);
        s.toggle_playback();
        let Work::Playback { paused: next, .. } = rx.try_recv().unwrap().work else {
            panic!("fresh playback request")
        };
        assert!(!Arc::ptr_eq(&paused, &next));
        assert!(!next.load(Ordering::Acquire));
    }
}
#[test]
fn audio_initializes_until_playing_and_resumes_without_a_false_warning() {
    let (mut s, _rx) = ready();
    s.toggle_playback();
    assert_eq!(s.audio_status(), AudioStatus::Initializing);
    for (status, available, expected) in [
        (PlaybackStatus::Starting, false, AudioStatus::Initializing),
        (PlaybackStatus::Starting, true, AudioStatus::Initializing),
        (PlaybackStatus::Playing, true, AudioStatus::Active),
        (PlaybackStatus::Playing, false, AudioStatus::Unavailable),
    ] {
        s.playback_handle = Some(PlaybackHandle::for_test(status, available));
        s.poll();
        assert_eq!(s.audio_status(), expected);
        assert!(!s.status.contains("no audio output device"));
        s.toggle_playback();
        assert_eq!(s.audio_status(), AudioStatus::Idle);
        assert!(!s.audio_available);
        s.toggle_playback();
        assert_eq!(s.audio_status(), expected);
        assert_eq!(s.audio_available, expected == AudioStatus::Active);
    }
    s.stop_playback();
    assert_eq!(s.audio_status(), AudioStatus::Idle);
}
