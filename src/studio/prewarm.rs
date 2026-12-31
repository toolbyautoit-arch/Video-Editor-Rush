//! Only an accepted interactive seek or initial Open still may prepare playback.
//! Speculation never owns the monitor, changes transport state, or waits on Studio I/O.
use super::*;
use std::{
    sync::Weak,
    time::{Duration, Instant},
};

const SETTLE: Duration = Duration::from_millis(20);
const TEARDOWN_GRACE: Duration = Duration::from_millis(120);
const IDLE: Duration = Duration::from_secs(8);

// At most one pending notification: new seeks replace the target in place.
type Pending = Arc<Mutex<Option<Weak<Candidate>>>>;

#[derive(Default)]
pub(super) struct Preroll {
    sender: Option<SyncSender<Pending>>,
    pending: Pending,
    waiting: Option<u64>,
    current: Option<Arc<Candidate>>,
}

struct Candidate {
    seek: PreviewIdentity,
    tools: Toolchain,
    not_before: Instant,
    paused: Arc<AtomicBool>,
    ready: Mutex<Option<PlaybackHandle>>,
}

impl Studio {
    /// Opt in once for interactive clients. No worker is started until a seek succeeds.
    pub fn enable_preroll(&mut self) {
        self.preroll.get_or_insert_with(Preroll::default);
    }

    /// Update the still during a scrub. Only the final `seek` on release may arm playback.
    pub fn seek_preview(&mut self, frame: i64) {
        self.stop_playback();
        self.playhead = frame;
        self.schedule_preview(false);
    }

    pub(super) fn cancel_preroll(&mut self) {
        if let Some(warm) = &mut self.preroll {
            warm.waiting = None;
            // Dropping a PlaybackHandle only signals cancellation; it never joins.
            warm.current = None;
        }
    }

    pub(super) fn expect_seek(&mut self) {
        if let Some(warm) = &mut self.preroll {
            warm.waiting = self.preview_identity.as_ref().map(|p| p.request);
            // A drag release may reuse the already accepted still. No reply will follow.
            if warm.waiting.is_some() && self.preview.is_some() && !self.preview_pending() {
                self.prepare_seek();
            }
        }
    }

    fn can_prepare(&self, seek: &PreviewIdentity) -> bool {
        !self.playing
            && self.playback_paused.is_none()
            && !self.saving
            && !self.exporting
            && !self.relinking()
            && self.pending_imports.is_empty()
            && self.pending_subtitles.is_empty()
            && self.missing.is_empty()
            && self.gesture_stamp() == (seek.generation, seek.revision)
            && self.request == seek.request
            && self.base_dir == seek.base
            // At the end sentinel the still is the last frame but Play restarts at zero.
            && self.playhead == seek.frame.0
            && !seek.cancel.is_cancelled()
    }

    pub(super) fn prepare_seek(&mut self) {
        let Some(request) = self.preroll.as_mut().and_then(|warm| warm.waiting.take()) else {
            return;
        };
        let (Some(seek), Some(tools)) = (&self.preview_identity, &self.tools) else {
            return;
        };
        if request != seek.request || !self.can_prepare(seek) {
            return;
        }
        let warm = self.preroll.as_mut().unwrap();
        if warm.sender.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            if thread::Builder::new()
                .name("studio-preroll".into())
                .spawn(move || run(rx))
                .is_err()
            {
                return; // Optional optimization: ordinary playback is still available.
            }
            warm.sender = Some(tx);
        }
        let candidate = Arc::new(Candidate {
            seek: seek.clone(),
            tools: tools.clone(),
            not_before: Instant::now() + SETTLE,
            paused: Arc::new(AtomicBool::new(true)),
            ready: Mutex::new(None),
        });
        let mut pending = warm.pending.lock().unwrap();
        if pending.replace(Arc::downgrade(&candidate)).is_some()
            || warm
                .sender
                .as_ref()
                .unwrap()
                .try_send(warm.pending.clone())
                .is_ok()
        {
            warm.current = Some(candidate);
        } else {
            *pending = None;
            warm.sender = None;
        }
    }

    pub(super) fn promote_preroll(&mut self) -> bool {
        let Some(candidate) = self.preroll.as_mut().and_then(|warm| warm.current.take()) else {
            return false;
        };
        if !self.can_prepare(&candidate.seek) {
            return false;
        }
        // Never wait for compilation or consume the first queued image to check status.
        let Some(mut handle) = candidate.ready.try_lock().ok().and_then(|mut h| h.take()) else {
            return false;
        };
        // Check expiry after claiming the handle: Play can race the worker's timeout.
        if !matches!(
            handle.poll_paused().status,
            PlaybackStatus::Starting | PlaybackStatus::Playing
        ) || Instant::now() >= candidate.not_before + IDLE
        {
            return false;
        }
        self.invalidate_preview(false);
        self.playback_request = self.playback_request.wrapping_add(1);
        self.playback_handle = Some(handle);
        self.playback_paused = Some(candidate.paused.clone());
        self.playing = true;
        self.audio_available = self.audio_status() == AudioStatus::Active;
        self.status = "Starting playback".into();
        // Release both the audio and video clocks only after ownership has transferred.
        candidate.paused.store(false, Ordering::Release);
        true
    }
}

// The previous supervisor retains its pause flag through device teardown. Only
// wait on the worker, and never hold a candidate alive across a sleep.
fn wait_for_teardown(
    work: &Weak<Candidate>,
    previous: &Weak<AtomicBool>,
    expires: Instant,
) -> bool {
    let deadline = (Instant::now() + TEARDOWN_GRACE).min(expires);
    loop {
        if work.upgrade().is_none_or(|c| c.seek.cancel.is_cancelled()) {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        if previous.strong_count() == 0 {
            return true;
        }
        thread::sleep((deadline - now).min(Duration::from_millis(2)));
    }
}

// Only Studio keeps a strong reference between steps. Replacing a seek cancels
// stale work even while the worker is waiting, compiling or publishing a handle.
fn run(rx: Receiver<Pending>) {
    let mut next = None;
    let mut previous_session = Weak::<AtomicBool>::new();
    while let Some(slot) = next.take().or_else(|| rx.recv().ok()) {
        let Some(work) = slot.lock().unwrap().take() else {
            continue;
        };
        let Some(start) = work.upgrade().map(|c| c.not_before) else {
            continue;
        };
        thread::sleep(start.saturating_duration_since(Instant::now()));
        let expires = start + IDLE;
        if !wait_for_teardown(&work, &previous_session, expires) {
            continue;
        }
        let Some(seek) = work.upgrade().map(|c| c.seek.clone()) else {
            continue;
        };
        let Ok(plan) = render::timeline::compile(&seek.project, &seek.base) else {
            continue;
        };
        let Some(c) = work.upgrade() else { continue };
        if Instant::now() >= expires || seek.cancel.is_cancelled() {
            continue;
        }
        let Ok(handle) =
            playback::start_prepared(plan, c.tools.clone(), seek.frame, c.paused.clone())
        else {
            continue;
        };
        previous_session = Arc::downgrade(&c.paused);
        *c.ready.lock().unwrap() = Some(handle);
        drop(c);
        // Bound device lifetime even if the window is minimized and Studio isn't polled.
        next = rx
            .recv_timeout(expires.saturating_duration_since(Instant::now()))
            .ok();
        if let Some(c) = work.upgrade() {
            c.ready.lock().unwrap().take();
        }
    }
}

#[cfg(test)]
#[path = "tests/prewarm.rs"]
mod tests;
