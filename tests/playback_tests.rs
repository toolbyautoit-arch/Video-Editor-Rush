// These pure production helpers also run with rustc --test while sibling modules integrate.
#[path = "../src/playback/clock.rs"]
mod clock;

#[path = "../src/playback/process.rs"]
mod process;

use clock::{PlaybackClock, due_frame, frame_bytes};
use std::{
    ffi::OsString,
    io::{Cursor, Read},
    path::Path,
};

#[test]
fn stderr_is_capped_but_fully_drained() {
    let bytes = vec![b'x'; 200_000];
    let mut reader = Cursor::new(bytes);
    let kept = process::drain_stderr(&mut reader).unwrap();
    assert_eq!(kept.len(), 16 * 1024);
    assert_eq!(reader.position(), 200_000);
}

#[test]
fn batch_executables_are_rejected_before_spawn() {
    for path in ["unsafe.CmD", "unsafe.BAT"] {
        assert!(
            process::spawn(Path::new(path), &[])
                .err()
                .unwrap()
                .contains("batch")
        );
    }
}

#[test]
fn real_persistent_video_pipe_has_bounded_reads_and_kill_reaps() {
    let Some(exe) = std::env::var_os("FFMPEG_PATH") else {
        eprintln!("SKIP: FFMPEG_PATH not set for direct process smoke");
        return;
    };
    let args: Vec<OsString> = [
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=32x32:r=30",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "pipe:1",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    let (mut decoder, mut stdout) = process::spawn(Path::new(&exe), &args).unwrap();
    let mut frame = vec![0u8; 32 * 32 * 4];
    for _ in 0..8 {
        stdout.read_exact(&mut frame).unwrap();
    }
    assert!(
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[2] > 200 && p[0] < 20)
    );
    assert!(decoder.try_wait().unwrap().is_none());
    decoder.terminate();
    assert!(decoder.try_wait().unwrap().is_some());
    drop(stdout);
    decoder.finish().unwrap_err(); // killed child cannot claim successful decode
}

use std::time::Duration;

#[test]
fn audio_consumption_is_master_and_underrun_does_not_advance() {
    let clock = PlaybackClock::new(12, 30000, 1001, 500).unwrap();
    assert_eq!(clock.position(Duration::from_secs(9), Some(0)), 12);
    assert_eq!(clock.position(Duration::ZERO, Some(48_000)), 41);
    assert_eq!(clock.position(Duration::from_secs(99), Some(48_000)), 41);
}

#[test]
fn wall_clock_is_exact_at_ntsc_boundaries_and_clamps() {
    let clock = PlaybackClock::new(7, 30000, 1001, 100).unwrap();
    assert_eq!(clock.position(Duration::from_millis(1000), None), 36);
    assert_eq!(clock.position(Duration::from_millis(1001), None), 37);
    assert_eq!(clock.position(Duration::from_secs(99), None), 100);
}

#[test]
fn clocks_reject_invalid_inputs_and_use_wide_intermediates() {
    assert!(PlaybackClock::new(-1, 30, 1, 100).is_err());
    assert!(PlaybackClock::new(100, 30, 1, 100).is_err());
    assert!(PlaybackClock::new(0, 0, 1, 100).is_err());
    let clock = PlaybackClock::new(0, 120, 1, i64::MAX).unwrap();
    assert_eq!(clock.position(Duration::MAX, None), i64::MAX);
    assert_eq!(frame_bytes(4096, 4096).unwrap(), 67_108_864);
    assert!(frame_bytes(u32::MAX, u32::MAX).is_err());
}

#[test]
fn presenter_holds_early_frames_and_replaces_only_with_eligible_frames() {
    assert!(!due_frame(16, 15));
    assert!(due_frame(15, 15));
    assert!(due_frame(3, 15));
}

#[test]
fn latest_metadata_keeps_an_unpolled_image() {
    let latest = clock::Latest::new();
    latest.publish((Some(7), 12));
    latest.publish_with((None, 13), |old, new| (new.0.or(old.0), new.1));
    assert_eq!(latest.take(), Some((Some(7), 13)));
}

#[test]
fn latest_mailbox_replaces_instead_of_queuing_and_poll_is_nonblocking() {
    let latest = clock::Latest::new();
    latest.publish(vec![1]);
    latest.publish(vec![2]);
    assert_eq!(latest.take(), Some(vec![2]));
    assert_eq!(latest.take(), None);
}
fn real_plan() -> Option<(
    shotcut::render::timeline::TimelineRenderPlan,
    shotcut::media::Toolchain,
    std::path::PathBuf,
)> {
    use shotcut::{
        domain::{AssetId, Frame, Rate},
        media::{self, CancelToken, JobSpec, Toolchain},
        timeline::{self, Clip, Effects, SourceFrame},
    };
    let tools = match Toolchain::discover() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("SKIP plan smoke: {e}");
            return None;
        }
    };
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("playback-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("source.mkv");
    let args: Vec<OsString> = [
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=32x32:r=30:d=2",
        "-c:v",
        "ffv1",
    ]
    .into_iter()
    .map(Into::into)
    .chain([path.as_os_str().to_owned()])
    .collect();
    media::run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
    asset.path = "source.mkv".into();
    let mut project = timeline::Project::default();
    project.profile.width = 32;
    project.profile.height = 32;
    let id = AssetId::new("playback-source").unwrap();
    project.assets.insert(id.clone(), asset);
    project.tracks[0].clips.push(Clip {
        id: "playback-clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(60),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(60)),
    });
    let plan = shotcut::render::timeline::compile(&project, &dir).unwrap();
    Some((plan, tools, dir))
}
#[test]
fn actual_plan_session_delivers_frames_and_cancel_drop_never_join_ui() {
    use shotcut::{
        domain::Frame,
        playback::{self, PlaybackStatus},
    };
    use std::time::Instant;
    let Some((plan, tools, dir)) = real_plan() else {
        return;
    };
    let mut handle = playback::start(plan.clone(), tools.clone(), Frame(0)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = 0;
    let mut audio_seen = false;
    loop {
        let before = Instant::now();
        let snapshot = handle.poll();
        assert!(before.elapsed() < Duration::from_millis(50));
        audio_seen |= snapshot.audio_available;
        if let Some(frame) = snapshot.frame {
            assert_eq!(frame.image.rgba.len(), 32 * 32 * 4);
            seen += 1;
        }
        match snapshot.status {
            PlaybackStatus::Ended => break,
            PlaybackStatus::Failed(e) => panic!("session failed: {e}"),
            _ => {}
        }
        assert!(Instant::now() < deadline, "session did not terminate");
        std::thread::sleep(Duration::from_millis(35));
    }
    assert!(seen > 5, "must decode real continuous frames, got {seen}");
    eprintln!(
        "real session: {seen} frame updates; OS audio output negotiated={audio_seen}; audible output NOT verified"
    );
    let mut cancel = playback::start(plan, tools, Frame(0)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let before = Instant::now();
    cancel.cancel();
    assert!(before.elapsed() < Duration::from_millis(30));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if cancel.poll().status == PlaybackStatus::Cancelled {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let before = Instant::now();
    drop(cancel);
    drop(handle);
    assert!(before.elapsed() < Duration::from_millis(30));
    std::fs::remove_dir_all(dir).unwrap();
}
