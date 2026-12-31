//! Bounded continuous FFmpeg video/PCM playback with a nonblocking UI handle.
mod audio;
mod clock;
mod process;
mod worker;

use crate::{
    domain::Frame,
    media::{CancelToken, Toolchain},
    render::{PreviewFrame, timeline::TimelineRenderPlan},
};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Starting,
    Playing,
    Ended,
    Cancelled,
    Failed(String),
}
impl PlaybackStatus {
    fn is_terminal(&self) -> bool {
        matches!(self, Self::Ended | Self::Cancelled | Self::Failed(_))
    }
}
#[derive(Clone, Debug)]
pub struct PlaybackFrame {
    pub index: Frame,
    pub image: PreviewFrame,
}
#[derive(Clone, Debug)]
pub struct PlaybackSnapshot {
    pub frame: Option<PlaybackFrame>,
    pub position: Frame,
    pub status: PlaybackStatus,
    pub audio_available: bool,
    pub peak_left: f32,
    pub peak_right: f32,
}

struct Shared {
    cancel: CancelToken,
    paused: Arc<AtomicBool>,
    // The reader may fail while the supervisor is still opening or dropping the device.
    video_error: Arc<OnceLock<String>>,
    latest: clock::Latest<PlaybackSnapshot>,
}
impl Shared {
    fn publish(&self, mut snapshot: PlaybackSnapshot) {
        if self.cancel.is_cancelled() && !snapshot.status.is_terminal() {
            return;
        }
        if matches!(
            snapshot.status,
            PlaybackStatus::Cancelled | PlaybackStatus::Failed(_)
        ) {
            snapshot.frame = None;
            self.latest.publish(snapshot);
            return;
        }
        self.latest.publish_with(snapshot, |old, mut new| {
            if new.frame.is_none() {
                new.frame = old.frame;
            }
            new
        });
    }
}
/// Dropping/cancelling only signals the background owner; never joins on the UI.
pub struct PlaybackHandle {
    shared: Arc<Shared>,
    last: PlaybackSnapshot,
}
impl PlaybackHandle {
    #[cfg(test)]
    pub(crate) fn for_test(status: PlaybackStatus, audio_available: bool) -> Self {
        Self {
            shared: Arc::new(Shared {
                cancel: CancelToken::default(),
                paused: Arc::default(),
                video_error: Arc::default(),
                latest: clock::Latest::new(),
            }),
            last: PlaybackSnapshot {
                frame: None,
                position: Frame(0),
                status,
                audio_available,
                peak_left: 0.0,
                peak_right: 0.0,
            },
        }
    }
    pub(crate) fn last_snapshot(&self) -> &PlaybackSnapshot {
        &self.last
    }
    /// Moves the latest decoded image out of a one-slot mailbox. No waiting and
    /// no RGBA copy. An unchanged poll returns metadata and no duplicate image.
    pub fn poll(&mut self) -> PlaybackSnapshot {
        if self.shared.paused.load(Ordering::Acquire) {
            return self.poll_paused();
        }
        self.update(self.shared.latest.take())
    }
    /// Poll status without taking or cloning the image. A pause can race
    /// publication of the only frame left in the timeline. Keep that image
    /// in the mailbox, where newer metadata can still merge with it.
    pub(crate) fn poll_paused(&mut self) -> PlaybackSnapshot {
        let latest = self.shared.latest.peek(|snapshot| PlaybackSnapshot {
            frame: None,
            position: snapshot.position,
            status: snapshot.status.clone(),
            audio_available: snapshot.audio_available,
            peak_left: snapshot.peak_left,
            peak_right: snapshot.peak_right,
        });
        self.update(latest)
    }
    fn update(&mut self, latest: Option<PlaybackSnapshot>) -> PlaybackSnapshot {
        if self.shared.cancel.is_cancelled() {
            // Freeze the displayed position even if a decode raced cancellation.
            // The worker still reports completion after releasing its resources.
            if let Some(snapshot) = latest
                && snapshot.status.is_terminal()
            {
                self.last.status = snapshot.status;
            }
            self.last.audio_available = false;
            self.last.peak_left = 0.0;
            self.last.peak_right = 0.0;
        } else if let Some(error) = self.shared.video_error.get() {
            // Reject promotion even if the mailbox is busy or teardown is pending.
            self.last.status = PlaybackStatus::Failed(error.clone());
            self.last.audio_available = false;
            self.last.peak_left = 0.0;
            self.last.peak_right = 0.0;
        } else if let Some(snapshot) = latest {
            self.last = snapshot;
        }
        let frame = self.last.frame.take();
        PlaybackSnapshot {
            frame,
            ..self.last.clone()
        }
    }
    pub fn cancel(&self) {
        self.shared.cancel.cancel();
    }
}
impl Drop for PlaybackHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn start(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    at: Frame,
) -> Result<PlaybackHandle, String> {
    start_with_pause(plan, tools, at, Arc::new(AtomicBool::new(false)))
}
pub(crate) fn start_with_pause(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    at: Frame,
    paused: Arc<AtomicBool>,
) -> Result<PlaybackHandle, String> {
    start_inner(plan, tools, at, paused, Startup::WaitForPlay)
}
/// Initialize the device and fill the bounded decoder queues even if paused.
/// The same pause flag still gates display, the clock and PCM consumption.
pub(crate) fn start_prepared(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    at: Frame,
    paused: Arc<AtomicBool>,
) -> Result<PlaybackHandle, String> {
    start_inner(plan, tools, at, paused, Startup::Prepare)
}
enum Startup {
    WaitForPlay,
    Prepare,
}
fn start_inner(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    at: Frame,
    paused: Arc<AtomicBool>,
    startup: Startup,
) -> Result<PlaybackHandle, String> {
    let profile = &plan.project().profile;
    clock::frame_bytes(profile.width, profile.height)?;
    clock::PlaybackClock::new(
        at.0,
        profile.frame_rate.num,
        profile.frame_rate.den,
        plan.total_frames(),
    )?;
    if profile.sample_rate != 48_000 {
        return Err("playback requires a 48000 Hz project".into());
    }
    let shared = Arc::new(Shared {
        cancel: CancelToken::default(),
        paused,
        video_error: Arc::default(),
        latest: clock::Latest::new(),
    });
    let initial = PlaybackSnapshot {
        frame: None,
        position: at,
        status: PlaybackStatus::Starting,
        audio_available: false,
        peak_left: 0.0,
        peak_right: 0.0,
    };
    let owner = shared.clone();
    thread::Builder::new()
        .name("playback-supervisor".into())
        .spawn(move || {
            if let Err(error) = worker::run(plan, tools, at, &owner, startup) {
                owner.publish(PlaybackSnapshot {
                    frame: None,
                    position: at,
                    status: if owner.cancel.is_cancelled() {
                        PlaybackStatus::Cancelled
                    } else {
                        PlaybackStatus::Failed(error)
                    },
                    audio_available: false,
                    peak_left: 0.0,
                    peak_right: 0.0,
                });
            }
        })
        .map_err(|e| format!("playback supervisor spawn: {e}"))?;
    Ok(PlaybackHandle {
        shared,
        last: initial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{AssetId, Rate, VideoInfo},
        render::timeline::compile,
        timeline::{Asset, Clip, Effects, Project, SourceFrame},
    };
    use std::path::Path;

    fn playing(index: i64) -> PlaybackSnapshot {
        PlaybackSnapshot {
            frame: Some(PlaybackFrame {
                index: Frame(index),
                image: PreviewFrame {
                    width: 1,
                    height: 1,
                    rgba: vec![127; 4],
                },
            }),
            position: Frame(index),
            status: PlaybackStatus::Playing,
            audio_available: true,
            peak_left: 0.5,
            peak_right: 0.25,
        }
    }

    #[test]
    fn paused_polls_keep_the_racing_image_across_metadata_until_resume() {
        let mut handle = PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        let first = playing(17);
        let pixels = first.frame.as_ref().unwrap().image.rgba.as_ptr();
        handle.shared.publish(first);
        // Pause just after publication. Even a metadata poll that races
        // resume must leave the image for the next regular poll.
        let paused = handle.poll_paused();
        assert_eq!(paused.status, PlaybackStatus::Playing);
        assert!(paused.audio_available);
        assert!(paused.frame.is_none());
        assert!(handle.last_snapshot().frame.is_none());
        handle.shared.publish(PlaybackSnapshot {
            audio_available: false,
            ..handle.last_snapshot().clone()
        });
        assert!(!handle.poll_paused().audio_available);
        assert!(handle.poll_paused().frame.is_none());
        let resumed = handle.poll();
        assert_eq!(resumed.position, Frame(17));
        assert_eq!(resumed.frame.unwrap().image.rgba.as_ptr(), pixels);
        assert!(handle.poll().frame.is_none());
    }

    #[test]
    fn cancellation_discards_an_image_held_by_a_paused_poll() {
        let mut handle = PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        handle.shared.publish(playing(42));
        assert!(handle.poll_paused().frame.is_none());
        handle.cancel();
        assert!(!handle.poll_paused().audio_available);
        assert!(handle.poll().frame.is_none());
    }

    #[test]
    fn cancel_during_decode_hides_queued_and_racing_updates() {
        let mut handle = PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        handle.shared.publish(playing(41));
        assert_eq!(handle.poll().position, Frame(41));
        handle.shared.publish(playing(42));
        handle.cancel();
        for index in [43, 44] {
            let stopped = handle.poll();
            assert!(stopped.frame.is_none());
            assert_eq!(stopped.position, Frame(41));
            assert!(!stopped.audio_available);
            assert_eq!((stopped.peak_left, stopped.peak_right), (0.0, 0.0));
            handle.shared.publish(playing(index));
        }
        handle.shared.publish(PlaybackSnapshot {
            status: PlaybackStatus::Cancelled,
            frame: None,
            ..handle.last_snapshot().clone()
        });
        assert_eq!(handle.poll().status, PlaybackStatus::Cancelled);
        assert_eq!(handle.poll().status, PlaybackStatus::Cancelled);
    }

    #[test]
    fn only_successful_end_can_carry_an_unpolled_final_image() {
        for status in [
            PlaybackStatus::Cancelled,
            PlaybackStatus::Failed("decode".into()),
            PlaybackStatus::Ended,
        ] {
            let mut handle = PlaybackHandle::for_test(PlaybackStatus::Starting, false);
            handle.shared.publish(playing(17));
            handle.shared.publish(PlaybackSnapshot {
                status: status.clone(),
                position: Frame(18),
                ..handle.last_snapshot().clone()
            });
            let terminal = handle.poll();
            assert_eq!(terminal.status, status);
            assert_eq!(
                terminal.frame.map(|f| f.index),
                (status == PlaybackStatus::Ended).then_some(Frame(17))
            );
            assert!(handle.poll().frame.is_none());
        }
    }

    fn local_plan() -> TimelineRenderPlan {
        let mut project = Project::default();
        project.profile.width = 32;
        project.profile.height = 32;
        let rate = Rate::new(30, 1).unwrap();
        let id = AssetId::new("pre-cancel-source").unwrap();
        // Compilation checks a local file and metadata only. Cancellation must
        // return before trying to decode this non-media file or open a device.
        project.assets.insert(
            id.clone(),
            Asset {
                path: "tests/playback_tests.rs".into(),
                duration: Frame(60),
                duration_rate: rate,
                video: Some(VideoInfo {
                    stream_index: 0,
                    width: 32,
                    height: 32,
                    frame_rate: rate,
                    time_base: Rate::new(1, 30).unwrap(),
                    start_pts: 0,
                }),
                audio: None,
                still_image: false,
            },
        );
        project.tracks[0].clips.push(Clip {
            id: "pre-cancel-clip".into(),
            asset_id: id,
            start: Frame(0),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(60),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(60)),
        });
        compile(&project, Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap()
    }
    #[test]
    fn only_prepared_start_attempts_decoder_setup_while_paused() {
        use std::time::{Duration, Instant};
        let plan = local_plan();
        let at = Frame(17);
        // The playback spawner rejects .cmd before launching any process.
        let tools = Toolchain {
            ffmpeg: "never-run.cmd".into(),
            ffprobe: "never-run.cmd".into(),
        };
        let paused = Arc::new(AtomicBool::new(true));
        let mut cold = start_with_pause(plan.clone(), tools.clone(), at, paused.clone()).unwrap();
        let mut warm = start_prepared(plan, tools, at, paused).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let snapshot = warm.poll_paused();
            assert_eq!(snapshot.position, at);
            assert!(snapshot.frame.is_none());
            assert_eq!(cold.poll_paused().status, PlaybackStatus::Starting);
            if let PlaybackStatus::Failed(error) = snapshot.status {
                assert!(error.contains("batch executables"), "{error}");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "prepared startup waited for play"
            );
            thread::sleep(Duration::from_millis(2));
        }
        cold.cancel();
    }
    #[test]
    fn paused_poll_rejects_a_known_video_fault_even_before_supervisor_teardown() {
        let mut handle = PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        handle.shared.paused.store(true, Ordering::Release);
        handle.shared.publish(playing(17));
        handle.shared.video_error.set("decode".into()).unwrap();
        let snapshot = handle.poll_paused();
        assert_eq!(snapshot.status, PlaybackStatus::Failed("decode".into()));
        assert!(snapshot.frame.is_none());
        assert!(!snapshot.audio_available);
    }

    #[test]
    fn prepared_decode_error_is_terminal_before_play() {
        use std::time::{Duration, Instant};

        let Ok(tools) = Toolchain::discover() else {
            eprintln!("SKIP paused decoder failure: FFmpeg unavailable");
            return;
        };
        // local_plan points to Rust source: setup succeeds, decoding fails.
        let at = Frame(17);
        let paused = Arc::new(AtomicBool::new(true));
        let mut handle = start_prepared(local_plan(), tools, at, paused.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snapshot = handle.poll_paused();
            assert_eq!(snapshot.position, at);
            assert!(snapshot.frame.is_none());
            assert!(!snapshot.audio_available);
            assert_eq!((snapshot.peak_left, snapshot.peak_right), (0.0, 0.0));
            if let PlaybackStatus::Failed(error) = snapshot.status {
                assert!(error.contains("decode"), "{error}");
                // The supervisor must also reap and publish without waiting for resume.
                if handle.shared.latest.peek(|s| s.status.is_terminal()) != Some(true) {
                    assert!(Instant::now() < deadline, "paused worker did not terminate");
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                break;
            }
            assert_eq!(snapshot.status, PlaybackStatus::Starting);
            assert!(
                Instant::now() < deadline,
                "paused worker hid decode failure"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(paused.load(Ordering::Acquire));
        assert!(matches!(
            handle.poll_paused().status,
            PlaybackStatus::Failed(_)
        ));
    }

    #[test]
    fn pre_cancelled_worker_retains_cancelled_terminal_snapshot() {
        let plan = local_plan();
        let at = Frame(17);
        let shared = Arc::new(Shared {
            cancel: CancelToken::default(),
            paused: Arc::new(AtomicBool::new(true)),
            video_error: Arc::default(),
            latest: clock::Latest::new(),
        });
        let mut handle = PlaybackHandle {
            shared: shared.clone(),
            last: PlaybackSnapshot {
                frame: None,
                position: at,
                status: PlaybackStatus::Starting,
                audio_available: false,
                peak_left: 0.0,
                peak_right: 0.0,
            },
        };
        assert_eq!(handle.poll().status, PlaybackStatus::Starting);
        handle.cancel();
        let tools = Toolchain {
            ffmpeg: "pre-cancel-must-not-spawn.exe".into(),
            ffprobe: "pre-cancel-must-not-spawn.exe".into(),
        };
        // Explicitly enter the worker after cancellation, rather than relying
        // on the scheduling race between public start() and cancel().
        worker::run(plan, tools, at, &shared, Startup::WaitForPlay).unwrap();
        let terminal = handle.poll();
        assert_eq!(terminal.status, PlaybackStatus::Cancelled);
        assert_eq!(terminal.position, at);
        assert!(terminal.frame.is_none());
        assert!(!terminal.audio_available);
        assert_eq!((terminal.peak_left, terminal.peak_right), (0.0, 0.0));
        // Keep the handle alive: terminal status must survive an empty mailbox.
        assert_eq!(handle.poll().status, PlaybackStatus::Cancelled);
        assert_eq!(handle.poll().status, PlaybackStatus::Cancelled);
    }
}
