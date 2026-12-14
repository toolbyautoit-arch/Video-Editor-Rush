use super::{
    PlaybackFrame, PlaybackSnapshot, PlaybackStatus, Shared, audio,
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
    paused: Arc<AtomicBool>,
) -> Result<(), String> {
    let p = &plan.project().profile;
    let (width, height, rate) = (p.width, p.height, p.frame_rate);
    let end = plan.total_frames();
    let size = frame_bytes(width, height)?;
    let mut clock = PlaybackClock::new(at.0, rate.num, rate.den, end)?;
    let stop = Arc::new(AtomicBool::new(false));
    let errors = Arc::new(super::clock::Latest::<String>::new());
    let mut session = Session {
        video: None,
        audio: None,
        readers: Vec::new(),
        stop: stop.clone(),
        audio_state: None,
    };
    while paused.load(Ordering::Acquire) && !shared.cancel.is_cancelled() {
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
    let (cancel, stopped, faults) = (shared.cancel.clone(), stop.clone(), errors.clone());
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
                            faults.publish(format!("video decode at frame {index}: {e}"));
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
                    loop {
                        if cancel.is_cancelled() || stopped.load(Ordering::Acquire) {
                            return;
                        }
                        match tx.try_send(value) {
                            Ok(()) => break,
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

    let mut output = match audio::open(shared.cancel.clone(), paused.clone()) {
        Ok((output, mut producer)) => {
            let state = output.state.clone();
            session.audio_state = Some(state.clone());
            match plan
                .audio_job(&tools, at)
                .map_err(|e| e.to_string())
                .and_then(|job| process::spawn(&job.executable, &job.args))
            {
                Ok((child, pipe)) => {
                    session.audio = Some(child);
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
                                                state.decoded.fetch_add(1, Ordering::Release);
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
                    eprintln!("Playback audio unavailable: {error}; video-only fallback");
                    None
                }
            }
        }
        Err(error) => {
            eprintln!("Playback audio unavailable: {error}");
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
        let Some(now) = timer.sample(Instant::now(), paused.load(Ordering::Acquire)) else {
            // The bounded channel and PCM ring backpressure both readers.
            thread::sleep(Duration::from_millis(3));
            continue;
        };
        if let Some(error) = errors.take() {
            return Err(error);
        }
        receive(&rx, &mut pending);
        if let Some(child) = &mut session.video
            && child.try_wait()?.is_some()
        {
            session.video.take().unwrap().finish()?;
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
        let mut prefilled = true;
        if let Some(out) = &output {
            let consumed = out.state.consumed.load(Ordering::Acquire);
            if consumed != audio_progress.0 {
                audio_progress = (consumed, now);
            }
            let done = out.state.done.load(Ordering::Acquire);
            let decoded = out.state.decoded.load(Ordering::Acquire);
            prefilled = decoded >= 2400 || done;
            let failed = out.state.failed.load(Ordering::Acquire)
                || (began.is_none() && startup.stalled(now, pending.is_some(), prefilled, decoded))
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
                clock = PlaybackClock::new(position.min(end - 1), rate.num, rate.den, end)?;
                began = Some(now);
            }
        }
        if began.is_none() && pending.is_some() && prefilled {
            began = Some(now);
            audio_progress.1 = now;
            if let Some(out) = &output {
                out.state.ready.store(true, Ordering::Release);
            }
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
        if latest.is_some() || position != last_position || available != last_audio {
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
        thread::sleep(Duration::from_millis(3));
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
