use super::{
    PlaybackFrame, PlaybackSnapshot, PlaybackStatus, Shared, Startup, audio,
    clock::{PlaybackClock, due_frame, frame_bytes},
    process::{self, Decoder},
};
use crate::{
    domain::Frame,
    media::Toolchain,
    render::{PreviewFrame, timeline::TimelineRenderPlan},
};
use std::{
    io::{BufReader, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PREFILL_FRAMES: u64 = 2_400; // 50 ms of decoded 48 kHz stereo, not a wall-clock delay.

struct Session {
    video: Option<Decoder>,
    audio: Option<Decoder>,
    readers: Vec<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    audio_state: Option<Arc<audio::State>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(state) = &self.audio_state {
            state.stop.store(true, Ordering::Release);
        }
        // Both children are killed/reaped before either reader can be joined.
        if let Some(child) = &mut self.video {
            child.terminate();
        }
        if let Some(child) = &mut self.audio {
            child.terminate();
        }
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }
}

fn receive(receiver: &Receiver<PlaybackFrame>, pending: &mut Option<PlaybackFrame>) {
    if pending.is_none() {
        *pending = receiver.try_recv().ok();
    }
}

// Only the video reader publishes the requested frame. It can do so while the
// supervisor is still opening the device. Release after publishing: a Playing
// snapshot must never be followed by a late Starting snapshot.
#[derive(Default)]
struct FirstFrame(AtomicBool);

impl FirstFrame {
    fn present(&self, shared: &Shared, frame: PlaybackFrame) {
        shared.publish(PlaybackSnapshot {
            position: frame.index,
            frame: Some(frame),
            status: PlaybackStatus::Starting,
            audio_available: false,
            peak_left: 0.0,
            peak_right: 0.0,
        });
        self.0.store(true, Ordering::Release);
    }

    fn presented(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn start_if_ready(&self, prefilled: bool, audio: Option<&audio::State>) -> bool {
        if !prefilled || !self.presented() {
            return false;
        }
        if let Some(state) = audio {
            state.ready.store(true, Ordering::Release);
        }
        true
    }
}

#[derive(Default)]
struct AudioStartup {
    progress: Option<(u64, Duration)>,
}

impl AudioStartup {
    fn stalled(
        &mut self,
        now: Duration,
        video_pending: bool,
        prefilled: bool,
        decoded: u64,
    ) -> bool {
        if !video_pending || prefilled {
            self.progress = None;
            return false;
        }
        if let Some((previous, since)) = self.progress
            && previous == decoded
        {
            return now - since >= Duration::from_secs(5);
        }
        self.progress = Some((decoded, now));
        false
    }
}

// Wall-clock playback and both audio deadlines share this active timeline.
#[derive(Default)]
struct ActiveTime {
    previous: Option<Instant>,
    elapsed: Duration,
}
impl ActiveTime {
    fn sample(&mut self, now: Instant, paused: bool) -> Option<Duration> {
        if paused {
            self.previous = None;
            return None;
        }
        if let Some(previous) = self.previous.replace(now) {
            self.elapsed += now.duration_since(previous);
        }
        Some(self.elapsed)
    }
}
pub(super) fn run(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    at: Frame,
    shared: &Arc<Shared>,
    startup: Startup,
) -> Result<(), String> {
    let paused = &shared.paused;
    let p = &plan.project().profile;
    let (width, height, rate) = (p.width, p.height, p.frame_rate);
    let end = plan.total_frames();
    let size = frame_bytes(width, height)?;
    let mut clock = PlaybackClock::new(at.0, rate.num, rate.den, end)?;
    let stop = Arc::new(AtomicBool::new(false));
    let mut session = Session {
        video: None,
        audio: None,
        readers: Vec::new(),
        stop: stop.clone(),
        audio_state: None,
    };
    while matches!(startup, Startup::WaitForPlay)
        && paused.load(Ordering::Acquire)
        && !shared.cancel.is_cancelled()
    {
        thread::sleep(Duration::from_millis(3));
    }
    if shared.cancel.is_cancelled() {
        shared.publish(PlaybackSnapshot {
            frame: None,
            position: at,
            status: PlaybackStatus::Cancelled,
            audio_available: false,
            peak_left: 0.0,
            peak_right: 0.0,
        });
        return Ok(());
    }
    let video_job = plan.video_job(&tools, at).map_err(|e| e.to_string())?;
    let (video, mut pipe) = process::spawn(&video_job.executable, &video_job.args)?;
    session.video = Some(video);
    let (tx, rx) = mpsc::sync_channel(2);
    let first = Arc::new(FirstFrame::default());
    let first_video = first.clone();
    let supervisor = thread::current();
    let owner = shared.clone();
    let (cancel, stopped) = (shared.cancel.clone(), stop.clone());
    session.readers.push(
        thread::Builder::new()
            .name("playback-video".into())
            .spawn(move || {
                for index in at.0..end {
                    if cancel.is_cancelled() || stopped.load(Ordering::Acquire) {
                        return;
                    }
                    let mut rgba = vec![0u8; size];
                    if let Err(e) = pipe.read_exact(&mut rgba) {
                        if !cancel.is_cancelled() && !stopped.load(Ordering::Acquire) {
                            let _ = owner
                                .video_error
                                .set(format!("video decode at frame {index}: {e}"));
                            supervisor.unpark();
                        }
                        return;
                    }
                    let mut value = PlaybackFrame {
                        index: Frame(index),
                        image: PreviewFrame {
                            width,
                            height,
                            rgba,
                        },
                    };
                    if index == at.0 {
                        // Stage the first image in the mailbox even while paused.
                        // The handle gates display, so the reader can continue
                        // filling the bounded video channel during preparation.
                        if cancel.is_cancelled() || stopped.load(Ordering::Acquire) {
                            return;
                        }
                        first_video.present(&owner, value);
                        supervisor.unpark();
                        continue;
                    }
                    loop {
                        if cancel.is_cancelled() || stopped.load(Ordering::Acquire) {
                            return;
                        }
                        match tx.try_send(value) {
                            Ok(()) => {
                                supervisor.unpark();
                                break;
                            }
                            Err(TrySendError::Full(frame)) => {
                                value = frame;
                                thread::sleep(Duration::from_millis(2));
                            }
                            Err(TrySendError::Disconnected(_)) => return,
                        }
                    }
                }
            })
            .map_err(|e| format!("video reader spawn: {e}"))?,
    );

    // Let FFmpeg initialize and fill its bounded stdout pipe while CPAL
    // negotiates/starts the stream. A failed open drops and reaps the decoder;
    // no stream crosses threads and no child is started for an absent device.
    let start_audio = || {
        if shared.cancel.is_cancelled() {
            return Err("playback cancelled".to_string());
        }
        let device = audio::default_device()?;
        let job = plan.audio_job(&tools, at).map_err(|e| e.to_string())?;
        if shared.cancel.is_cancelled() {
            return Err("playback cancelled".to_string());
        }
        let (child, pipe) = process::spawn(&job.executable, &job.args)?;
        let (output, producer) = audio::open(
            device,
            shared.cancel.clone(),
            paused.clone(),
            shared.video_error.clone(),
        )?;
        Ok((child, pipe, output, producer))
    };
    let mut output = match start_audio() {
        Ok((child, pipe, output, mut producer)) => {
            let state = output.state.clone();
            session.audio_state = Some(state.clone());
            session.audio = Some(child);
            let supervisor = thread::current();
            let (cancel, stopped) = (shared.cancel.clone(), stop.clone());
            session.readers.push(
                thread::Builder::new()
                    .name("playback-pcm".into())
                    .spawn(move || {
                        let mut pipe = BufReader::with_capacity(8192, pipe);
                        loop {
                            if cancel.is_cancelled()
                                || stopped.load(Ordering::Acquire)
                                || state.stop.load(Ordering::Acquire)
                            {
                                return;
                            }
                            let mut bytes = [0u8; 8];
                            match pipe.read_exact(&mut bytes) {
                                Ok(()) => {}
                                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                                    state.done.store(true, Ordering::Release);
                                    supervisor.unpark();
                                    return;
                                }
                                Err(_) => {
                                    state.failed.store(true, Ordering::Release);
                                    return;
                                }
                            }
                            let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
                            let mut value = [
                                clean(f32::from_le_bytes(bytes[..4].try_into().unwrap())),
                                clean(f32::from_le_bytes(bytes[4..].try_into().unwrap())),
                            ];
                            loop {
                                if cancel.is_cancelled()
                                    || stopped.load(Ordering::Acquire)
                                    || state.stop.load(Ordering::Acquire)
                                {
                                    return;
                                }
                                match producer.push(value) {
                                    Ok(()) => {
                                        if state.decoded.fetch_add(1, Ordering::Release) + 1
                                            == PREFILL_FRAMES
                                        {
                                            supervisor.unpark();
                                        }
                                        break;
                                    }
                                    Err(rtrb::PushError::Full(frame)) => {
                                        value = frame;
                                        thread::sleep(Duration::from_millis(2));
                                    }
                                }
                            }
                        }
                    })
                    .map_err(|e| format!("PCM reader spawn: {e}"))?,
            );
            Some(output)
        }
        Err(error) => {
            if !shared.cancel.is_cancelled() {
                eprintln!("Playback audio unavailable: {error}; video-only fallback");
            }
            None
        }
    };
    let mut timer = ActiveTime::default();
    let mut pending = None;
    let mut latest = None;
    let mut began: Option<Duration> = None;
    let mut position = at.0;
    let mut last_position = at.0;
    let mut last_audio = output.is_some();
    let mut startup = AudioStartup::default();
    let mut audio_progress = (0u64, Duration::ZERO);
    let expected_samples = |frame: i64| {
        (i128::from(frame) * 48_000 * i128::from(rate.den) / i128::from(rate.num)) as u64
    };
    let audio_total = expected_samples(end) - expected_samples(at.0);
    let status = loop {
        if shared.cancel.is_cancelled() {
            break PlaybackStatus::Cancelled;
        }
        // Pausing stops presentation, not decoder supervision. Reap exits and
        // surface failures before Play can release the clock or buffered PCM.
        if let Some(error) = shared.video_error.get() {
            return Err(error.clone());
        }
        if let Some(child) = &mut session.video
            && child.try_wait()?.is_some()
            && let Err(error) = session.video.take().unwrap().finish()
        {
            let _ = shared.video_error.set(error.clone());
            return Err(error);
        }
        if let Some(child) = &mut session.audio
            && child.try_wait()?.is_some()
            && let Err(error) = session.audio.take().unwrap().finish()
        {
            eprintln!("Playback audio decoder failed: {error}");
            if let Some(state) = &session.audio_state {
                state.failed.store(true, Ordering::Release);
            }
        }
        let Some(now) = timer.sample(Instant::now(), paused.load(Ordering::Acquire)) else {
            // Keep the bounded queues intact and both clocks stopped.
            thread::park_timeout(Duration::from_millis(3));
            continue;
        };
        receive(&rx, &mut pending);
        let mut prefilled = true;
        if let Some(out) = &output {
            let consumed = out.state.consumed.load(Ordering::Acquire);
            if consumed != audio_progress.0 {
                audio_progress = (consumed, now);
            }
            let done = out.state.done.load(Ordering::Acquire);
            let decoded = out.state.decoded.load(Ordering::Acquire);
            prefilled = decoded >= PREFILL_FRAMES || done;
            let failed = out.state.failed.load(Ordering::Acquire)
                || (began.is_none() && startup.stalled(now, first.presented(), prefilled, decoded))
                || (began.is_some()
                    && now - audio_progress.1 > Duration::from_secs(2)
                    && consumed < audio_total)
                || (done && decoded < audio_total);
            if failed {
                eprintln!(
                    "Playback audio device/decoder stalled or failed; video-only wall-clock fallback"
                );
                out.state.stop.store(true, Ordering::Release);
                if let Some(child) = &mut session.audio {
                    child.terminate();
                }
                output = None;
                prefilled = true;
                // Losing audio mid-stream rebases the running clock. During
                // startup even video-only playback must wait for the image.
                if began.is_some() {
                    clock = PlaybackClock::new(position.min(end - 1), rate.num, rate.den, end)?;
                    began = Some(now);
                }
            }
        }
        let starting = began.is_none()
            && first.start_if_ready(prefilled, output.as_ref().map(|o| o.state.as_ref()));
        if starting {
            began = Some(now);
            audio_progress.1 = now;
        }
        if let Some(began) = began {
            let consumed = output
                .as_ref()
                .map(|o| o.state.consumed.load(Ordering::Acquire));
            position = if consumed.is_some_and(|n| n >= audio_total) {
                end
            } else {
                clock.position(now - began, consumed)
            };
            while pending
                .as_ref()
                .is_some_and(|f| due_frame(f.index.0, position))
            {
                latest = pending.take();
                receive(&rx, &mut pending);
            }
        }
        let available = output.is_some();
        if starting || latest.is_some() || position != last_position || available != last_audio {
            let (left, right) = output
                .as_ref()
                .map(|o| {
                    (
                        f32::from_bits(o.state.left.load(Ordering::Relaxed)),
                        f32::from_bits(o.state.right.load(Ordering::Relaxed)),
                    )
                })
                .unwrap_or((0.0, 0.0));
            shared.publish(PlaybackSnapshot {
                frame: latest.take(),
                position: Frame(position),
                status: if began.is_some() {
                    PlaybackStatus::Playing
                } else {
                    PlaybackStatus::Starting
                },
                audio_available: available,
                peak_left: left,
                peak_right: right,
            });
            last_position = position;
            last_audio = available;
        }
        if position >= end && session.video.is_none() && pending.is_none() {
            break PlaybackStatus::Ended;
        }
        // A frame or PCM prefill can wake us early. Keep the bounded tick
        // for the audio clock, cancellation and decoder failures.
        thread::park_timeout(Duration::from_millis(3));
    };
    drop(output);
    drop(session);
    shared.publish(PlaybackSnapshot {
        frame: None,
        position: Frame(position),
        status,
        audio_available: false,
        peak_left: 0.0,
        peak_right: 0.0,
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn image(index: i64) -> PlaybackFrame {
        PlaybackFrame {
            index: Frame(index),
            image: PreviewFrame {
                width: 1,
                height: 1,
                rgba: vec![17; 4],
            },
        }
    }

    #[test]
    fn prepared_first_frame_waits_in_the_mailbox_without_running_the_clock() {
        let mut handle = super::super::PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        handle.shared.paused.store(true, Ordering::Release);
        let first = FirstFrame::default();
        first.present(&handle.shared, image(9));
        let mut timer = ActiveTime::default();
        let start = Instant::now();
        for now in [start, start + Duration::from_secs(30)] {
            assert_eq!(
                timer.sample(now, handle.shared.paused.load(Ordering::Acquire)),
                None
            );
            let snapshot = handle.poll();
            assert_eq!(snapshot.status, PlaybackStatus::Starting);
            assert_eq!(snapshot.position, Frame(9));
            assert!(snapshot.frame.is_none());
        }
        handle.shared.paused.store(false, Ordering::Release);
        assert_eq!(
            timer.sample(start + Duration::from_secs(31), false),
            Some(Duration::ZERO)
        );
        assert_eq!(handle.poll().frame.unwrap().index, Frame(9));
        assert!(handle.poll().frame.is_none());
    }

    #[test]
    fn first_frame_is_visible_before_audio_and_does_not_start_the_clock() {
        let mut handle = super::super::PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        let video = FirstFrame::default();
        let pcm = audio::State::default();
        assert!(!video.start_if_ready(true, Some(&pcm)));
        assert!(!pcm.ready.load(Ordering::Acquire));
        let frame = image(153);
        let pixels = frame.image.rgba.as_ptr();
        video.present(&handle.shared, frame);
        let first = handle.poll();
        assert_eq!(first.status, PlaybackStatus::Starting);
        assert_eq!(first.position, Frame(153));
        assert_eq!(first.frame.unwrap().image.rgba.as_ptr(), pixels);
        assert!(!first.audio_available);
        assert!(!video.start_if_ready(false, Some(&pcm)));
        assert!(!pcm.ready.load(Ordering::Acquire));
        assert!(handle.poll().frame.is_none());
        assert!(video.start_if_ready(true, Some(&pcm)));
        assert!(pcm.ready.load(Ordering::Acquire));
    }

    #[test]
    fn video_only_start_keeps_the_only_frame_across_a_slow_poll() {
        let mut handle = super::super::PlaybackHandle::for_test(PlaybackStatus::Starting, false);
        let video = FirstFrame::default();
        assert!(!video.start_if_ready(true, None));
        video.present(&handle.shared, image(9));
        assert!(video.start_if_ready(true, None));
        // No next frame is required to start. Metadata may beat the UI poll.
        handle.shared.publish(PlaybackSnapshot {
            status: PlaybackStatus::Playing,
            position: Frame(9),
            ..handle.last_snapshot().clone()
        });
        let first = handle.poll();
        assert_eq!(first.status, PlaybackStatus::Playing);
        assert_eq!(first.frame.unwrap().index, Frame(9));
        assert!(handle.poll().frame.is_none());
    }

    #[test]
    fn cancelled_start_hides_both_queued_and_late_first_frames() {
        for cancel_first in [true, false] {
            let mut handle =
                super::super::PlaybackHandle::for_test(PlaybackStatus::Starting, false);
            if cancel_first {
                handle.cancel();
            }
            FirstFrame::default().present(&handle.shared, image(15));
            handle.cancel();
            let snapshot = handle.poll();
            assert!(snapshot.frame.is_none());
            assert_eq!(snapshot.position, Frame(0));
            assert!(!snapshot.audio_available);
        }
    }

    #[test]
    fn delayed_video_does_not_spend_audio_startup_budget() {
        let mut startup = AudioStartup::default();
        assert!(!startup.stalled(Duration::ZERO, false, false, 0));
        assert!(!startup.stalled(Duration::from_secs(7), false, false, 0));
        assert!(!startup.stalled(Duration::from_secs(8), true, false, 0));
        assert!(!startup.stalled(Duration::from_secs(14), true, true, 2400));
        assert!(!startup.stalled(Duration::from_secs(20), true, true, 2400));
    }

    #[test]
    fn decoded_progress_restarts_audio_startup_budget() {
        let mut startup = AudioStartup::default();
        assert!(!startup.stalled(Duration::ZERO, true, false, 0));
        assert!(!startup.stalled(Duration::from_secs(4), true, false, 100));
        assert!(!startup.stalled(Duration::from_secs(8), true, false, 100));
        assert!(!startup.stalled(Duration::from_secs(9), true, false, 200));
    }

    #[test]
    fn incomplete_pcm_stalls_after_five_active_seconds() {
        let mut startup = AudioStartup::default();
        assert!(!startup.stalled(Duration::ZERO, true, false, 100));
        assert!(!startup.stalled(Duration::from_millis(4999), true, false, 100));
        assert!(startup.stalled(Duration::from_secs(5), true, false, 100));
    }

    #[test]
    fn long_pause_excludes_time_from_video_and_watchdogs() {
        let mut timer = ActiveTime::default();
        let start = Instant::now();
        let tick = Duration::from_millis(100);
        assert_eq!(timer.sample(start, false), Some(Duration::ZERO));
        assert_eq!(timer.sample(start + tick, false), Some(tick));
        assert_eq!(timer.sample(start + tick, true), None);
        let resume = start + Duration::from_secs(60);
        assert_eq!(timer.sample(resume, false), Some(tick));
        assert_eq!(timer.sample(resume + tick, false), Some(tick * 2));
    }
}
