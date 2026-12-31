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

impl Studio {
    pub(crate) fn monitor_fixture() -> Self {
        let (mut s, _rx) = ready();
        s.enable_preroll();
        s.seek_preview(12);
        let initial = activate(&s);
        complete(&s, &initial, Ok(image(12)));
        s.poll();
        s
    }

    pub(crate) fn fail_monitor_request(&mut self) {
        let request = activate(self);
        complete(self, &request, Err("controlled failure".into()));
        self.poll();
    }
}

#[test]
fn speed_reuses_the_in_point_only_and_refreshes_other_source_positions() {
    for at in [0, 12] {
        let (mut s, _) = ready();
        s.enable_preroll();
        s.seek_preview(at);
        let job = activate(&s);
        complete(&s, &job, Ok(image(11)));
        s.poll();
        let clip = s.selected_clip().unwrap().id.clone();
        s.edit(Edit::SetSpeed {
            clip,
            speed: Rate::new(2, 1).unwrap(),
            ripple: false,
        });
        assert_eq!(s.project.duration().unwrap(), Frame(15));
        assert_eq!(s.reused_preview_pixels(), at == 0);
        assert_eq!(s.preview_pending(), at != 0);
        if at != 0 {
            let next = activate(&s);
            assert_eq!(
                next.project.tracks[0].clips[0].integer_source_frame(at),
                Some(24)
            );
            complete(&s, &next, Ok(image(22)));
            s.poll();
            assert_eq!(s.preview.as_ref().unwrap().rgba, image(22).rgba);
        }
        s.undo();
        assert_eq!(s.project.duration().unwrap(), Frame(30));
        assert_eq!(s.preview_pending(), at != 0);
    }
}

#[test]
fn split_retries_a_failed_refresh_of_the_same_picture() {
    let mut s = Studio::monitor_fixture();
    s.request_preview();
    s.fail_monitor_request();
    assert!(s.preview.is_some());
    s.split_selected();
    assert!(s.preview_pending());
    assert_eq!(activate(&s).revision, s.revision);
}

#[test]
fn desktop_split_keeps_accepted_pixels_and_updates_the_next_seek_graph() {
    for playback in [false, true] {
        let (mut s, rx) = ready();
        s.enable_preroll();
        s.project.tracks[0].clips[0].effects.grayscale = true;
        s.seek_preview(12);
        let initial = activate(&s);
        complete(&s, &initial, Ok(image(12)));
        s.poll();
        if playback {
            // Playback owns the accepted image, without an active still request.
            s.toggle_playback();
            assert!(s.preview_identity.is_none());
            assert!(matches!(rx.try_recv().unwrap().work, Work::Playback { .. }));
        }
        let pixels = s.preview.as_ref().unwrap().rgba.as_ptr();
        for (command, count) in [
            (Studio::split_selected as fn(&mut Studio), 2),
            (Studio::undo, 1),
            (Studio::redo, 2),
        ] {
            let before = s.preview_revision;
            command(&mut s);
            assert_eq!(s.project.tracks[0].clips.len(), count);
            assert!(!s.playing && !s.preview_pending());
            assert_eq!(s.preview_revision, before + 1);
            assert!(s.reused_preview_pixels());
            assert_eq!(s.preview.as_ref().unwrap().rgba.as_ptr(), pixels);
            assert_eq!(
                s.preview_identity.as_ref().unwrap().project.as_ref(),
                &s.project
            );
            s.seek_preview(12);
            assert!(!s.preview_pending());
        }
        s.seek_preview(14);
        let next = activate(&s);
        assert_eq!(next.project.as_ref(), &s.project);
        assert_eq!(next.frame, Frame(14));
        complete(&s, &next, Ok(image(14)));
        s.poll();
        assert!(!s.reused_preview_pixels());
    }
}

#[test]
fn desktop_split_preserves_only_matching_in_flight_work() {
    for completed in [false, true] {
        let (mut s, _rx) = ready();
        s.enable_preroll();
        s.seek_preview(3);
        let previous = activate(&s);
        complete(&s, &previous, Ok(image(3)));
        s.poll();
        s.seek_preview(12);
        let job = activate(&s);
        if completed {
            complete(&s, &job, Ok(image(12)));
        }
        s.split_selected();
        assert_eq!(s.request, job.request);
        assert!(s.preview_pending() && !job.cancel.is_cancelled());
        assert!(!s.reused_preview_pixels());
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(3).rgba);
        if !completed {
            complete(&s, &job, Ok(image(12)));
        }
        s.poll();
        let (generation, revision) = s.gesture_stamp();
        assert_eq!(s.preview_snapshot, Some((generation, revision, Frame(12))));
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
        s.seek_preview(13);
        assert!(job.cancel.is_cancelled());
        let next = activate(&s);
        complete(&s, &job, Ok(image(99)));
        s.poll();
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
        complete(&s, &next, Ok(image(13)));
        s.poll();
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(13).rgba);
    }
}

#[test]
fn desktop_split_does_not_keep_a_stale_playback_frame_or_unpolled_error() {
    for failure in [false, true] {
        let (mut s, _rx) = ready();
        s.enable_preroll();
        s.seek_preview(4);
        let job = activate(&s);
        if failure {
            complete(&s, &job, Err("failed frame".into()));
        } else {
            complete(&s, &job, Ok(image(4)));
            s.poll();
            s.toggle_playback();
            s.playhead = 12;
        }
        s.split_selected();
        let fresh = activate(&s);
        assert_ne!(job.request, fresh.request);
        assert_eq!(fresh.revision, s.revision);
        assert_eq!(fresh.frame, Frame(s.playhead));
        assert!(!s.reused_preview_pixels());
    }
}

#[test]
fn ripple_can_follow_the_same_picture_but_never_a_different_layer_or_source() {
    for (at, overlay, reusable) in [
        (13, false, true),
        (12, false, true),
        (4, false, false),
        (13, true, false),
    ] {
        let (mut s, _rx) = ready();
        s.enable_preroll();
        if overlay {
            let mut other = s.project.tracks[0].clone();
            other.id = "overlay".into();
            other.clips[0].id = "top".into();
            s.project.tracks.push(other);
        }
        s.seek_preview(12);
        s.split_selected();
        s.seek_preview(at);
        let job = activate(&s);
        complete(&s, &job, Ok(image(20)));
        s.poll();
        let before = s.preview_revision;
        s.delete_selected(true);
        assert_eq!(s.playhead, (at - 12).max(0));
        assert_eq!(s.preview_pending(), !reusable);
        assert_eq!(s.preview_revision != before, reusable);
        if reusable {
            assert_eq!(s.preview.as_ref().unwrap().rgba, image(20).rgba);
            s.undo();
            assert_eq!(s.playhead, at);
            assert!(!s.preview_pending());
        } else {
            let request = activate(&s);
            assert_eq!(request.frame, Frame(s.playhead));
        }
    }
}

#[test]
fn open_preroll_requires_opt_in_and_an_accepted_first_still_without_missing_media() {
    for (enabled, missing, success) in [
        (false, false, true),
        (true, true, true),
        (true, false, false),
        (true, false, true),
    ] {
        let (mut s, rx) = ready();
        if enabled {
            s.enable_preroll();
        }
        s.open("opened.json".into());
        let open = rx.try_recv().unwrap();
        reply(
            &s,
            &open,
            Done::Open(Ok(Opened {
                project: s.project.clone(),
                base: ".".into(),
                path: "opened.json".into(),
                missing: if missing {
                    vec!["clip.mp4".into()]
                } else {
                    vec![]
                },
            })),
        );
        s.poll();
        let first = activate(&s);
        assert_eq!(first.frame, Frame(0));
        // The mailbox is simulated: only this job and the identity own the
        // snapshot until the accepted still admits a paused preroll candidate.
        let owners = Arc::strong_count(&first.project);
        let result = success.then(|| image(1)).ok_or_else(|| "bad still".into());
        complete(&s, &first, result);
        s.poll();
        assert_eq!(
            Arc::strong_count(&first.project) > owners,
            enabled && !missing && success
        );
        assert!(!s.playing && s.playback_paused.is_none() && s.playback_handle.is_none());
        assert_eq!(s.audio_status(), AudioStatus::Idle);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn monitor_proxy_requires_interactive_opt_in_for_drag_and_seek() {
    let (mut s, _rx) = ready();
    let monitor = |s: &Studio| {
        let slot = s.preview_slot.0.lock().unwrap();
        assert!(slot.pending.is_some());
        slot.monitor_proxy
    };
    s.seek(1);
    assert!(!monitor(&s));
    s.seek_preview(2);
    assert!(!monitor(&s));
    s.enable_preroll();
    s.seek_preview(3);
    assert!(monitor(&s));
    s.seek(4);
    assert!(monitor(&s));
}

#[test]
fn scrub_burst_shares_one_project_until_a_cut_or_forced_refresh() {
    let (mut s, _rx) = ready();
    s.seek(2);
    let first = activate(&s);
    for frame in 3..12 {
        s.seek(frame);
    }
    let latest = activate(&s);
    assert!(first.cancel.is_cancelled());
    assert!(std::ptr::eq(
        &first.project.tracks[0],
        &latest.project.tracks[0]
    ));
    assert_eq!(latest.frame, Frame(11));

    s.split_selected();
    let split = activate(&s);
    assert!(latest.cancel.is_cancelled());
    assert_eq!(first.project.tracks[0].clips.len(), 1);
    assert_eq!(split.project.tracks[0].clips.len(), 2);
    s.request_preview();
    let refresh = activate(&s);
    assert!(split.cancel.is_cancelled());
    assert!(!std::ptr::eq(
        &split.project.tracks[0],
        &refresh.project.tracks[0]
    ));
    s.cut();
    let cut = activate(&s);
    assert!(refresh.cancel.is_cancelled());
    assert_eq!(cut.project.tracks[0].clips.len(), 1);
    assert!(s.can_paste());
    complete(&s, &refresh, Ok(image(99)));
    s.poll();
    assert!(s.preview.is_none());
    complete(&s, &cut, Ok(image(11)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(11).rgba);
    s.undo();
    assert_eq!(s.project.tracks[0].clips.len(), 2);
    s.redo();
    assert_eq!(s.project.tracks[0].clips.len(), 1);
}

#[test]
fn cancelled_completion_is_ignored_even_before_a_new_seek() {
    let (mut s, _rx) = ready();
    s.seek(5);
    let job = activate(&s);
    let status = s.status.clone();
    let presentation = s.preview_revision;
    complete(&s, &job, Ok(image(5)));
    job.cancel.cancel();
    s.poll();
    complete(&s, &job, Err("cancelled".into()));
    s.poll();
    assert!(s.preview.is_none());
    assert_eq!(s.preview_revision, presentation);
    assert_eq!(s.status, status);
    s.seek(5);
    assert_ne!(activate(&s).request, job.request);
}

#[test]
fn failed_playback_enqueue_keeps_the_requested_still() {
    let (mut s, rx) = ready();
    drop(rx);
    s.seek(9);
    let job = activate(&s);
    s.toggle_playback();
    assert!(!s.playing);
    assert!(s.status.contains("queue"));
    assert!(!job.cancel.is_cancelled());
    complete(&s, &job, Ok(image(9)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(9).rgba);
}

#[test]
fn pause_before_first_playback_image_restores_missing_or_edited_picture() {
    for previous_picture in [false, true] {
        let (mut s, rx) = ready();
        s.seek(12);
        if previous_picture {
            let previous = activate(&s);
            complete(&s, &previous, Ok(image(1)));
            s.poll();
        }
        s.split_selected();
        let edited = activate(&s);
        s.toggle_playback();
        let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
            panic!("playback request")
        };
        let request = s.playback_request;
        assert!(edited.cancel.is_cancelled());
        s.toggle_playback();
        assert!(!s.playing && paused.load(Ordering::Acquire));
        assert!(!cancel.is_cancelled());
        assert_eq!(s.playback_request, request);
        let still = activate(&s);
        assert_eq!(still.frame, Frame(12));
        assert_eq!(still.revision, s.revision);
        assert_ne!(still.request, edited.request);
        complete(&s, &edited, Ok(image(99)));
        s.poll();
        assert_eq!(s.preview.is_some(), previous_picture);
        complete(&s, &still, Ok(image(12)));
        s.poll();
        assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
        let (generation, revision) = s.gesture_stamp();
        assert_eq!(s.preview_snapshot, Some((generation, revision, Frame(12))));
        assert_eq!(s.status, "Playback paused");
        assert!(!s.playing && paused.load(Ordering::Acquire));
        assert!(!cancel.is_cancelled());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn resume_cancels_pause_still_without_restarting_playback() {
    let (mut s, rx) = ready();
    s.toggle_playback();
    let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
        panic!("playback request")
    };
    let request = s.playback_request;
    s.toggle_playback();
    let still = activate(&s);
    s.toggle_playback();
    assert!(s.playing && !paused.load(Ordering::Acquire));
    assert!(!cancel.is_cancelled());
    assert_eq!(s.playback_request, request);
    assert!(still.cancel.is_cancelled());
    for result in [Ok(image(99)), Err("obsolete paused still".into())] {
        complete(&s, &still, result);
        s.poll();
        assert!(s.preview.is_none());
        assert_eq!(s.status, "Resuming playback");
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn pause_during_same_revision_seek_restores_the_requested_position() {
    let (mut s, rx) = ready();
    s.seek(2);
    let previous = activate(&s);
    complete(&s, &previous, Ok(image(2)));
    s.poll();
    s.seek(12);
    let seeking = activate(&s);
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(2).rgba);
    assert_eq!(seeking.revision, previous.revision);
    s.toggle_playback();
    let Work::Playback {
        paused, cancel, at, ..
    } = rx.try_recv().unwrap().work
    else {
        panic!("playback request")
    };
    assert_eq!(at, Frame(12));
    s.toggle_playback();
    assert!(seeking.cancel.is_cancelled());
    let still = activate(&s);
    assert_eq!(still.frame, Frame(12));
    complete(&s, &still, Ok(image(12)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
    assert_eq!(s.playhead, 12);
    assert!(!s.playing && paused.load(Ordering::Acquire));
    assert!(!cancel.is_cancelled());
}

#[test]
fn play_from_end_then_immediate_pause_requests_the_restart_picture() {
    let (mut s, rx) = ready();
    s.seek(30);
    let last = activate(&s);
    assert_eq!(last.frame, Frame(29));
    complete(&s, &last, Ok(image(29)));
    s.poll();
    assert_eq!(s.playhead, 30);
    s.toggle_playback();
    let Work::Playback {
        paused, cancel, at, ..
    } = rx.try_recv().unwrap().work
    else {
        panic!("playback request")
    };
    assert_eq!(at, Frame(0));
    assert_eq!(s.playhead, 0);
    s.toggle_playback();
    let first = activate(&s);
    assert_eq!(first.frame, Frame(0));
    complete(&s, &first, Ok(image(0)));
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(0).rgba);
    assert_eq!(s.playhead, 0);
    assert!(!s.playing && paused.load(Ordering::Acquire));
    assert!(!cancel.is_cancelled());
}

#[test]
fn pause_still_preserves_decode_errors() {
    let (mut s, rx) = ready();
    s.toggle_playback();
    let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
        panic!("playback request")
    };
    s.toggle_playback();
    let still = activate(&s);
    complete(&s, &still, Err("controlled paused decode failure".into()));
    s.poll();
    assert!(s.preview.is_none());
    assert!(s.status.contains("controlled paused decode failure"));
    assert!(s.preview_identity.is_none());
    assert!(!s.preview_pending());
    assert!(!s.playing && paused.load(Ordering::Acquire));
    assert!(!cancel.is_cancelled());
}

#[test]
fn superseded_start_is_paused_before_its_handle_can_arrive() {
    let (mut s, rx) = ready();
    s.seek(4);
    s.toggle_playback();
    let old = rx.try_recv().unwrap();
    let Work::Playback {
        paused,
        cancel,
        request,
        ..
    } = &old.work
    else {
        panic!("playback request")
    };
    s.seek(12);
    assert!(paused.load(Ordering::Acquire));
    assert!(cancel.is_cancelled());
    s.toggle_playback();
    let current = rx.try_recv().unwrap();
    let Work::Playback {
        paused: current_pause,
        cancel: current_cancel,
        request: current_request,
        at,
        ..
    } = &current.work
    else {
        panic!("new playback request")
    };
    assert_eq!(*at, Frame(12));
    reply(
        &s,
        &old,
        Done::Playback {
            request: *request,
            cancel: cancel.clone(),
            result: Ok(PlaybackHandle::for_test(PlaybackStatus::Ended, false)),
        },
    );
    s.poll();
    assert!(s.playing && s.playback_handle.is_none());
    reply(
        &s,
        &current,
        Done::Playback {
            request: *current_request,
            cancel: current_cancel.clone(),
            result: Ok(PlaybackHandle::for_test(PlaybackStatus::Playing, true)),
        },
    );
    s.poll();
    for _ in 0..12 {
        s.toggle_playback();
        s.poll();
        assert!(current_pause.load(Ordering::Acquire));
        assert_eq!(s.audio_status(), AudioStatus::Idle);
        s.toggle_playback();
        assert!(!current_pause.load(Ordering::Acquire));
        assert_eq!(s.audio_status(), AudioStatus::Active);
    }
    assert_eq!(s.playback_request, *current_request);
    assert!(!current_cancel.is_cancelled());
    assert!(rx.try_recv().is_err());
}

#[test]
fn same_base_save_does_not_start_a_competing_still_during_playback_or_pause() {
    for pause in [false, true] {
        let (mut s, rx) = ready();
        s.seek(12);
        let still = activate(&s);
        complete(&s, &still, Ok(image(12)));
        s.poll();
        s.toggle_playback();
        let _play = rx.try_recv().unwrap();
        if pause {
            s.toggle_playback();
        }
        let presentation = s.preview_revision;
        s.save("saved.json".into());
        let save = rx.try_recv().unwrap();
        reply(
            &s,
            &save,
            Done::Save(Ok(Saved {
                missing: vec![],
                project: s.project.clone(),
                base: s.base_dir.clone(),
                path: "saved.json".into(),
            })),
        );
        s.poll();
        assert!(!s.saving && !s.dirty);
        assert_eq!(s.playing, !pause);
        assert_eq!(s.preview_revision, presentation);
        assert!(s.preview_slot.0.lock().unwrap().pending.is_none());
    }
}

#[test]
fn same_base_save_normalizing_media_path_keeps_paused_frame() {
    let (mut s, rx) = ready();
    let id = AssetId::new("seek-fixture").unwrap();
    s.project.assets.get_mut(&id).unwrap().path = "./clip.mp4".into();
    s.seek(12);
    let still = activate(&s);
    complete(&s, &still, Ok(image(12)));
    s.poll();
    s.toggle_playback();
    let Work::Playback { paused, cancel, .. } = rx.try_recv().unwrap().work else {
        panic!("playback request")
    };
    s.toggle_playback();
    let presentation = s.preview_revision;

    s.save("saved.json".into());
    let save = rx.try_recv().unwrap();
    let mut project = s.project.clone();
    project.assets.get_mut(&id).unwrap().path = "clip.mp4".into();
    reply(
        &s,
        &save,
        Done::Save(Ok(Saved {
            missing: vec![],
            project,
            base: s.base_dir.clone(),
            path: "saved.json".into(),
        })),
    );
    s.poll();
    assert_eq!(s.project.assets[&id].path, Path::new("clip.mp4"));
    assert!(!s.saving && !s.dirty && !s.playing);
    assert_eq!(s.preview.as_ref().unwrap().rgba, image(12).rgba);
    assert_eq!(s.preview_revision, presentation);
    assert!(s.preview_slot.0.lock().unwrap().pending.is_none());
    assert!(paused.load(Ordering::Acquire));
    s.toggle_playback();
    assert!(!paused.load(Ordering::Acquire) && !cancel.is_cancelled());
    assert!(rx.try_recv().is_err());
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
