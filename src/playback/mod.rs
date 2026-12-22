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
    sync::{Arc, atomic::AtomicBool},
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
    latest: clock::Latest<PlaybackSnapshot>,
}
impl Shared {
    fn publish(&self, snapshot: PlaybackSnapshot) {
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
        if let Some(snapshot) = self.shared.latest.take() {
            self.last = PlaybackSnapshot {
                frame: None,
                position: snapshot.position,
                status: snapshot.status.clone(),
                audio_available: snapshot.audio_available,
                peak_left: snapshot.peak_left,
                peak_right: snapshot.peak_right,
            };
            snapshot
        } else {
            self.last.clone()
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
            if let Err(error) = worker::run(plan, tools, at, &owner, paused) {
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

    #[test]
    fn pre_cancelled_worker_retains_cancelled_terminal_snapshot() {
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
        let plan = compile(&project, Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let at = Frame(17);
        let shared = Arc::new(Shared {
            cancel: CancelToken::default(),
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
        worker::run(plan, tools, at, &shared, Arc::new(AtomicBool::new(true))).unwrap();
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
