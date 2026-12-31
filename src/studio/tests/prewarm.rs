//! Exercise playback admission without opening an audio device. The monitor
//! integration test also uses a short real video to cover cold and warm seeks.
use super::*;

fn fixture() -> (Studio, Receiver<Job>) {
    let mut s = Studio::new(None, ".".into());
    s.preview_slot.0.lock().unwrap().stop = true;
    s.preview_slot.1.notify_one();
    s.preview_slot = Arc::new((Mutex::new(PreviewSlot::default()), Condvar::new()));
    let (tx, rx) = mpsc::sync_channel(IO_CAPACITY);
    s.sender = Some(tx);
    s.tools = Some(Toolchain {
        ffmpeg: "unused".into(),
        ffprobe: "unused".into(),
    });
    let mut track = timeline::SubtitleTrack::new("subs", "Subs");
    track.cues.push(timeline::SubtitleCue {
        id: "cue".into(),
        start: Frame(0),
        end: Frame(30),
        text: "test".into(),
        style: Default::default(),
    });
    s.project.subtitle_tracks.push(track);
    (s, rx)
}

fn finish(s: &mut Studio, success: bool) {
    let mut slot = s.preview_slot.0.lock().unwrap();
    let job = slot.pending.take().unwrap();
    slot.completed = Some(PreviewReply {
        generation: job.generation,
        revision: job.revision,
        request: job.request,
        result: if success {
            Ok(PreviewFrame {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 255],
            })
        } else {
            Err("failed still".into())
        },
    });
    drop(slot);
    s.poll();
}

fn admission(rx: &Receiver<Pending>) -> Weak<Candidate> {
    rx.try_recv().unwrap().lock().unwrap().take().unwrap()
}

fn opt_in(s: &mut Studio) -> Receiver<Pending> {
    s.enable_preroll();
    let (tx, rx) = mpsc::sync_channel(1);
    s.preroll.as_mut().unwrap().sender = Some(tx);
    s.enable_preroll(); // idempotent
    rx
}

#[test]
fn only_a_successful_interactive_seek_arms_preroll() {
    let (mut s, _) = fixture();
    s.seek(2);
    finish(&mut s, true);
    assert!(s.preroll.is_none());
    let rx = opt_in(&mut s);
    s.request_preview();
    finish(&mut s, true);
    s.seek(30); // still is frame 29 but Play would restart at zero
    finish(&mut s, true);
    s.seek(6);
    finish(&mut s, false);
    s.seek(7);
    assert!(rx.try_recv().is_err());
    let before = Instant::now();
    finish(&mut s, true);
    let work = admission(&rx);
    assert!(work.upgrade().unwrap().not_before >= before + SETTLE);
    s.seek(8);
    assert!(work.upgrade().is_none());
    finish(&mut s, true);
    assert!(admission(&rx).upgrade().is_some());
    assert!(!s.playing && s.playback_paused.is_none());
    assert_eq!(s.audio_status(), AudioStatus::Idle);
}

#[test]
fn drag_release_on_the_displayed_frame_rearms_without_another_decode() {
    let (mut s, _) = fixture();
    let rx = opt_in(&mut s);
    s.seek(5);
    finish(&mut s, true);
    let previous = admission(&rx);
    let revision = s.preview_revision;
    s.seek(5);
    assert!(!s.preview_pending());
    assert_eq!(revision, s.preview_revision);
    assert!(previous.upgrade().is_none());
    assert!(admission(&rx).upgrade().is_some());
}

#[test]
fn completed_drag_still_does_not_arm_until_release() {
    let (mut s, _) = fixture();
    let rx = opt_in(&mut s);
    s.seek_preview(5);
    finish(&mut s, true);
    assert!(rx.try_recv().is_err());
    let revision = s.preview_revision;
    s.seek(5); // release reuses the accepted still
    assert!(!s.preview_pending());
    assert_eq!(s.preview_revision, revision);
    let previous = admission(&rx);
    s.seek_preview(5); // a new drag cancels even if the position hasn't changed
    assert!(previous.upgrade().is_none());
    assert!(rx.try_recv().is_err());
    s.seek_preview(6);
    s.seek(6); // release before the still arrives
    assert!(rx.try_recv().is_err());
    finish(&mut s, true);
    assert!(admission(&rx).upgrade().is_some());
}

#[test]
fn burst_keeps_only_the_latest_admission_while_the_worker_is_busy() {
    let (mut s, _) = fixture();
    let rx = opt_in(&mut s);
    for frame in 1..=24 {
        s.seek(frame);
        finish(&mut s, true);
    }
    let newest = admission(&rx).upgrade().expect("stale request queued");
    assert_eq!(newest.seek.frame, Frame(24));
    assert!(rx.try_recv().is_err());
}

#[test]
fn monitor_proxy_delivers_first_still_and_reuses_warm_drag_frame_on_release() {
    use std::{fs, process::Command};
    struct Movie(PathBuf);
    impl Drop for Movie {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let tools = Toolchain::discover().unwrap();
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    let name = format!("studio-monitor-{}.mp4", std::process::id());
    let movie = Movie(base.join(&name));
    let output = Command::new(&tools.ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=640x360:r=30",
            "-frames:v",
            "12",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "1",
        ])
        .arg(&movie.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut asset = media::probe_asset(&movie.0, &tools, &CancelToken::default()).unwrap();
    asset.path = name.into();
    let mut s = Studio::new(Some(tools), base);
    let rx = opt_in(&mut s); // Observe admissions without opening a playback device.
    s.project.profile.width = 640;
    s.project.profile.height = 360;
    s.project.profile.frame_rate = Rate::new(30, 1).unwrap();
    let id = AssetId::new("monitor").unwrap();
    s.project.assets.insert(id.clone(), asset);
    s.append(id);
    let deadline = Instant::now() + Duration::from_secs(5);
    let wait = |s: &mut Studio| {
        while s.preview_pending() {
            assert!(Instant::now() < deadline, "monitor stalled");
            s.poll();
            thread::sleep(Duration::from_millis(2));
        }
        s.preview.as_ref().unwrap().width
    };
    assert_eq!(wait(&mut s), 480); // The first request can use the verified proxy.
    let mut at = 1;
    loop {
        s.seek_preview(at);
        if wait(&mut s) == 480 {
            break;
        }
        assert!(Instant::now() < deadline, "no proxy hit across seeks");
        at = 3 - at;
    }
    assert!(rx.try_recv().is_err());
    let revision = s.preview_revision;
    s.seek(at);
    assert!(!s.preview_pending());
    assert_eq!(s.preview_revision, revision);
    assert_eq!(admission(&rx).upgrade().unwrap().seek.frame, Frame(at));
}

fn wait_for_rejected_decoder(s: &Studio, frame: Frame) {
    // Reaching the .cmd rejection proves the worker actually started this
    // session, not just that Studio put a candidate in the mailbox.
    let current = s.preroll.as_ref().unwrap().current.as_ref().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        assert!(current.paused.load(Ordering::Acquire));
        if let Some(handle) = current.ready.lock().unwrap().as_mut() {
            let snapshot = handle.poll_paused();
            assert_eq!(snapshot.position, frame);
            if let PlaybackStatus::Failed(error) = snapshot.status {
                assert!(error.contains("batch executables"), "{error}");
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "worker did not prepare {frame:?}"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn rapid_replacement_retries_while_the_previous_supervisor_closes() {
    let (mut s, jobs) = fixture();
    s.project.subtitle_tracks[0].hidden = true;
    s.tools.as_mut().unwrap().ffmpeg = "never-run.cmd".into();
    s.enable_preroll();
    s.seek(3);
    finish(&mut s, true);
    wait_for_rejected_decoder(&s, Frame(3));
    // Keep just the supervisor's lifetime marker past the replacement's settle time.
    let warm = s.preroll.as_ref().unwrap();
    let closing = warm.current.as_ref().unwrap().paused.clone();
    s.seek(4);
    finish(&mut s, true);
    let warm = s.preroll.as_ref().unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while warm.pending.lock().unwrap().is_some() {
        assert!(Instant::now() < deadline, "replacement was not dequeued");
        thread::sleep(Duration::from_millis(1));
    }
    thread::sleep(SETTLE + Duration::from_millis(12));
    let current = warm.current.as_ref().unwrap();
    assert!(
        current.ready.lock().unwrap().is_none(),
        "sessions overlapped"
    );
    drop(closing);
    wait_for_rejected_decoder(&s, Frame(4));
    assert!(!s.playing && jobs.try_recv().is_err());
}

#[test]
fn teardown_wait_stops_on_cancel_expiry_or_stuck_supervisor() {
    let (mut s, _) = fixture();
    let rx = opt_in(&mut s);
    s.seek(7);
    finish(&mut s, true);
    let work = admission(&rx);
    let closing = Arc::new(AtomicBool::new(true));
    let previous = Arc::downgrade(&closing);
    let start = Instant::now();
    assert!(!wait_for_teardown(&work, &previous, start + IDLE));
    assert!((TEARDOWN_GRACE..Duration::from_secs(2)).contains(&start.elapsed()));
    let expired = Instant::now();
    drop(closing);
    assert!(!wait_for_teardown(&work, &previous, expired));
    assert!(wait_for_teardown(&work, &previous, expired + IDLE));
    work.upgrade().unwrap().seek.cancel.cancel();
    assert!(!wait_for_teardown(&work, &previous, expired + IDLE));
    s.stop_playback();
    assert!(!wait_for_teardown(&work, &previous, Instant::now() + IDLE));
}

#[test]
fn real_worker_admits_after_release_and_cancels_on_new_scrub() {
    let (mut s, jobs) = fixture();
    // A hidden cue supplies duration without graph files. The real playback
    // spawner rejects .cmd before starting a process or opening an audio device.
    s.project.subtitle_tracks[0].hidden = true;
    s.tools.as_mut().unwrap().ffmpeg = "never-run.cmd".into();
    s.enable_preroll();
    s.seek_preview(7);
    finish(&mut s, true);
    assert!(s.preroll.as_ref().unwrap().sender.is_none());
    s.seek(7);
    let candidate = Arc::downgrade(s.preroll.as_ref().unwrap().current.as_ref().unwrap());
    wait_for_rejected_decoder(&s, Frame(7));
    assert!(!s.playing && s.playback_handle.is_none());
    assert_eq!(s.playhead, 7);
    assert!(jobs.try_recv().is_err());
    s.seek_preview(8);
    assert!(candidate.upgrade().is_none());
    finish(&mut s, true);
    assert!(s.preroll.as_ref().unwrap().current.is_none());
}

#[test]
fn admitted_io_between_seek_and_completion_does_not_arm_preroll() {
    let (mut s, _jobs) = fixture();
    let rx = opt_in(&mut s);
    s.seek(4);
    s.export_mlt("out.mlt".into());
    finish(&mut s, true);
    assert!(rx.try_recv().is_err());
    assert!(!s.playing && s.preview.is_some());
}

fn prepared(s: &mut Studio, status: PlaybackStatus) -> (Weak<Candidate>, Arc<AtomicBool>) {
    let rx = opt_in(s);
    s.seek(4);
    finish(s, true);
    let work = admission(&rx);
    let current = work.upgrade().unwrap();
    assert!(current.paused.load(Ordering::Acquire));
    *current.ready.lock().unwrap() = Some(PlaybackHandle::for_test(status, true));
    (work, current.paused.clone())
}

#[test]
fn play_promotes_only_on_command_and_reuses_the_audio_video_session() {
    let (mut s, rx) = fixture();
    let (work, paused) = prepared(&mut s, PlaybackStatus::Playing);
    let revision = s.preview_revision;
    let status = s.status.clone();
    s.poll();
    assert!(paused.load(Ordering::Acquire));
    assert_eq!(s.status, status);
    assert_eq!(s.playhead, 4);
    s.toggle_playback();
    assert!(work.upgrade().is_none());
    assert!(s.playing && s.playback_handle.is_some());
    assert!(!paused.load(Ordering::Acquire));
    assert!(s.preview_identity.is_none());
    assert_eq!(s.preview_revision, revision);
    assert_eq!(s.audio_status(), AudioStatus::Active);
    s.toggle_playback();
    s.poll();
    assert!(paused.load(Ordering::Acquire));
    assert_eq!(s.playhead, 4);
    assert_eq!(s.audio_status(), AudioStatus::Idle);
    s.toggle_playback();
    assert!(!paused.load(Ordering::Acquire));
    s.seek(10);
    assert!(paused.load(Ordering::Acquire));
    assert!(rx.try_recv().is_err());
}

#[test]
fn invalidation_and_background_work_retire_the_warm_session() {
    for action in [
        Studio::stop_playback as fn(&mut Studio),
        Studio::new_project,
        |s| s.seek(9),
        |s| s.save("out.json".into()),
        |s| s.export("out.mp4".into()),
        |s| s.export_mlt("out.mlt".into()),
        |s| {
            s.edit(Edit::SetNotes {
                notes: "new".into(),
            })
        },
        |s| s.invalidate_preview(false),
    ] {
        let (mut s, _rx) = fixture();
        let (work, paused) = prepared(&mut s, PlaybackStatus::Starting);
        action(&mut s);
        assert!(work.upgrade().is_none());
        assert!(paused.load(Ordering::Acquire) && !s.playing);
    }
}

#[test]
fn play_racing_expiry_never_waits_or_releases_the_retiring_handle() {
    let (mut s, rx) = fixture();
    let (candidate, paused) = prepared(&mut s, PlaybackStatus::Starting);
    let current = candidate.upgrade().unwrap();
    // Model the expiry worker winning the ready lock just before Play.
    let mut retiring = current.ready.lock().unwrap();
    s.toggle_playback();
    assert!(retiring.take().is_some());
    assert!(paused.load(Ordering::Acquire));
    assert!(s.playing && s.playback_handle.is_none());
    assert!(matches!(
        rx.try_recv().unwrap().work,
        Work::Playback { at: Frame(4), .. }
    ));
}

#[test]
fn expired_session_is_never_released_for_playback() {
    let (mut s, rx) = fixture();
    let (_, paused) = prepared(&mut s, PlaybackStatus::Starting);
    let current = s.preroll.as_mut().unwrap().current.as_mut().unwrap();
    Arc::get_mut(current).unwrap().not_before = Instant::now() - IDLE;
    s.toggle_playback();
    assert!(paused.load(Ordering::Acquire));
    assert!(matches!(
        rx.try_recv().unwrap().work,
        Work::Playback { at: Frame(4), .. }
    ));
    assert!(s.playing && s.playback_handle.is_none());
}

#[test]
fn failed_or_stale_preparation_falls_back_to_a_cold_start() {
    for status in [
        PlaybackStatus::Failed("decoder".into()),
        PlaybackStatus::Starting,
    ] {
        let (mut s, rx) = fixture();
        let stale = status == PlaybackStatus::Starting;
        let (_, paused) = prepared(&mut s, status);
        if stale {
            s.base_dir = "other".into();
        }
        s.toggle_playback();
        assert!(paused.load(Ordering::Acquire));
        assert!(matches!(
            rx.try_recv().unwrap().work,
            Work::Playback { at: Frame(4), .. }
        ));
        assert!(s.playing && s.playback_handle.is_none());
    }
}
