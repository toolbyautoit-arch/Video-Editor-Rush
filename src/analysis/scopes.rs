//! Bounded scopes of sampled, already-displayed RGBA. No decoding or source I/O.
//! Y is a rounded display-domain Rec.709 approximation, not HDR/IRE or source YUV.
use crate::{media::CancelToken, render::PreviewFrame};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameStamp {
    pub epoch: u64,
    pub image_revision: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ScopeError {
    #[error("invalid scope image dimensions {width}x{height}; expected 1..=4096")]
    InvalidDimensions { width: u32, height: u32 },
    #[error("invalid RGBA layout: expected {expected} bytes, got {actual}")]
    InvalidLayout { expected: usize, actual: usize },
    #[error("scope analysis cancelled")]
    Cancelled,
    #[error("could not start scope worker: {0}")]
    Spawn(std::io::Error),
}

/// Private validated storage: at most 256*144*4 bytes, never a full-frame clone.
#[derive(Debug)]
pub struct RgbaSample {
    original: (u32, u32),
    sampled: (u32, u32),
    rgba: Vec<u8>,
    x_bins: [u8; 256],
}
impl RgbaSample {
    pub fn from_frame(frame: &PreviewFrame) -> Result<Self, ScopeError> {
        let (width, height) = (frame.width, frame.height);
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err(ScopeError::InvalidDimensions { width, height });
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(ScopeError::InvalidDimensions { width, height })?;
        if frame.rgba.len() != expected {
            return Err(ScopeError::InvalidLayout {
                expected,
                actual: frame.rgba.len(),
            });
        }
        let sampled = (width.min(256), height.min(144));
        let mut rgba = Vec::with_capacity((sampled.0 * sampled.1 * 4) as usize);
        let mut x_bins = [0; 256];
        for x in 0..sampled.0 {
            let source_x = coordinate(x, sampled.0, width);
            x_bins[x as usize] = if width == 1 {
                0
            } else {
                (source_x * 127 / (width - 1)) as u8
            };
        }
        for y in 0..sampled.1 {
            let source_y = coordinate(y, sampled.1, height);
            for x in 0..sampled.0 {
                let source_x = coordinate(x, sampled.0, width);
                let offset = ((source_y * width + source_x) * 4) as usize;
                rgba.extend_from_slice(&frame.rgba[offset..offset + 4]);
            }
        }
        Ok(Self {
            original: (width, height),
            sampled,
            rgba,
            x_bins,
        })
    }
    pub fn original_dimensions(&self) -> (u32, u32) {
        self.original
    }
    pub fn sampled_dimensions(&self) -> (u32, u32) {
        self.sampled
    }
    pub fn sampled_pixels(&self) -> u32 {
        self.sampled.0 * self.sampled.1
    }
}
fn coordinate(index: u32, sampled: u32, original: u32) -> u32 {
    if sampled == 1 {
        0
    } else {
        index * (original - 1) / (sampled - 1)
    }
}

#[derive(Debug)]
pub struct ScopeData {
    pub stamp: FrameStamp,
    pub sampled_pixels: u32,
    pub histogram_yrgb: [[u32; 256]; 4],
    /// [channel * 128 * 256 + value * 128 + x_bin], channels Y/R/G/B.
    pub density_yrgb: Vec<u32>,
}

/// Alpha is ignored: these are displayed RGB code values composited by the renderer.
pub fn scopes(
    stamp: FrameStamp,
    sample: &RgbaSample,
    cancel: &CancelToken,
) -> Result<ScopeData, ScopeError> {
    if cancel.is_cancelled() {
        return Err(ScopeError::Cancelled);
    }
    let mut result = ScopeData {
        stamp,
        sampled_pixels: sample.sampled_pixels(),
        histogram_yrgb: [[0; 256]; 4],
        density_yrgb: vec![0; 4 * 128 * 256],
    };
    for pixels in sample.rgba.chunks_exact(sample.sampled.0 as usize * 4) {
        if cancel.is_cancelled() {
            return Err(ScopeError::Cancelled);
        }
        for (x, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (r, g, b) = (pixel[0] as u32, pixel[1] as u32, pixel[2] as u32);
            let y = (2126 * r + 7152 * g + 722 * b + 5000) / 10000;
            for (channel, value) in [y, r, g, b].into_iter().enumerate() {
                result.histogram_yrgb[channel][value as usize] += 1;
                result.density_yrgb
                    [channel * 128 * 256 + value as usize * 128 + sample.x_bins[x] as usize] += 1;
            }
        }
    }
    if cancel.is_cancelled() {
        return Err(ScopeError::Cancelled);
    }
    Ok(result)
}

#[derive(Debug)]
pub struct ScopeFailure {
    pub stamp: FrameStamp,
    pub error: ScopeError,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScopeSubmit {
    Queued,
    Replaced,
    Stale,
    Closed,
}
struct Identity {
    stamp: FrameStamp,
    cancel: CancelToken,
}
struct Request {
    identity: Arc<Identity>,
    sample: RgbaSample,
}
#[derive(Default)]
struct State {
    epoch: Option<u64>,
    latest: Option<Arc<Identity>>,
    pending: Option<Request>,
    completed: Option<Result<ScopeData, ScopeFailure>>,
    closed: bool,
}
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// Fixed one worker, one replaceable pending sample and one replaceable result.
/// Request/invalidate/drop only lock the mailbox; computation never holds that lock.
pub struct ScopeHandle {
    shared: Arc<Shared>,
}
impl ScopeHandle {
    pub fn start() -> Result<Self, ScopeError> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        // Intentionally detached: Drop must never join from egui.
        std::thread::Builder::new()
            .name("display-scopes".into())
            .spawn(move || worker_loop(worker, scopes))
            .map_err(ScopeError::Spawn)?;
        Ok(Self { shared })
    }
    pub fn request(&self, stamp: FrameStamp, sample: RgbaSample) -> ScopeSubmit {
        let mut state = self.shared.lock();
        if state.closed {
            return ScopeSubmit::Closed;
        }
        if state.epoch.is_some_and(|epoch| epoch != stamp.epoch)
            || state
                .latest
                .as_ref()
                .is_some_and(|latest| latest.stamp.image_revision > stamp.image_revision)
        {
            return ScopeSubmit::Stale;
        }
        let replaced = state.pending.is_some();
        if let Some(old) = state.latest.take() {
            old.cancel.cancel();
        }
        let identity = Arc::new(Identity {
            stamp,
            cancel: CancelToken::default(),
        });
        state.epoch = Some(stamp.epoch);
        state.latest = Some(Arc::clone(&identity));
        state.pending = Some(Request { identity, sample });
        state.completed = None;
        self.shared.wake.notify_one();
        if replaced {
            ScopeSubmit::Replaced
        } else {
            ScopeSubmit::Queued
        }
    }
    pub fn poll(&self) -> Option<Result<ScopeData, ScopeFailure>> {
        self.shared.lock().completed.take()
    }
    /// Change document identity, cancel active work, and forget pending/results.
    /// Call with the same epoch to clear scopes on hide/no-image too.
    pub fn invalidate(&self, epoch: u64) {
        let mut state = self.shared.lock();
        if let Some(old) = state.latest.take() {
            old.cancel.cancel();
        }
        state.epoch = Some(epoch);
        state.pending = None;
        state.completed = None;
        self.shared.wake.notify_one();
    }
}
impl Drop for ScopeHandle {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.closed = true;
        if let Some(old) = state.latest.take() {
            old.cancel.cancel();
        }
        state.pending = None;
        state.completed = None;
        self.shared.wake.notify_one();
    }
}
fn worker_loop(
    shared: Arc<Shared>,
    mut reduce: impl FnMut(FrameStamp, &RgbaSample, &CancelToken) -> Result<ScopeData, ScopeError>,
) {
    loop {
        let request = {
            let mut state = shared.lock();
            while state.pending.is_none() && !state.closed {
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
            if state.closed {
                return;
            }
            state.pending.take().expect("pending request under lock")
        };
        let identity = request.identity;
        let reply = reduce(identity.stamp, &request.sample, &identity.cancel).map_err(|error| {
            ScopeFailure {
                stamp: identity.stamp,
                error,
            }
        });
        let mut state = shared.lock();
        if !state.closed
            && state
                .latest
                .as_ref()
                .is_some_and(|latest| Arc::ptr_eq(latest, &identity))
        {
            state.completed = Some(reply);
        }
    }
}
#[cfg(test)]
mod worker_tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    fn sample() -> RgbaSample {
        RgbaSample::from_frame(&PreviewFrame {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        })
        .unwrap()
    }
    fn stamp(revision: u64) -> FrameStamp {
        FrameStamp {
            epoch: 9,
            image_revision: revision,
        }
    }
    #[test]
    fn deterministic_active_cancel_pending_bound_and_stamped_error() {
        let shared = Arc::new(Shared::default());
        let handle = ScopeHandle {
            shared: Arc::clone(&shared),
        };
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_loop(shared, |stamp, _, cancel| {
                started_tx.send(stamp).unwrap();
                if stamp.image_revision == 1 {
                    release_rx.recv().unwrap();
                    assert!(
                        cancel.is_cancelled(),
                        "active request did not receive cancellation"
                    );
                    Err(ScopeError::Cancelled)
                } else {
                    Err(ScopeError::InvalidLayout {
                        expected: 4,
                        actual: 3,
                    })
                }
            })
        });
        handle.request(stamp(1), sample());
        assert_eq!(
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            stamp(1)
        );
        for revision in 2..=50 {
            handle.request(stamp(revision), sample());
        }
        {
            let state = handle.shared.lock();
            assert_eq!(state.pending.as_ref().unwrap().identity.stamp, stamp(50));
            assert!(state.completed.is_none());
        }
        release_tx.send(()).unwrap();
        assert_eq!(
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            stamp(50)
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(reply) = handle.poll() {
                let failure = reply.unwrap_err();
                assert_eq!(failure.stamp, stamp(50));
                assert!(matches!(
                    failure.error,
                    ScopeError::InvalidLayout {
                        expected: 4,
                        actual: 3
                    }
                ));
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        drop(handle);
        worker.join().unwrap();
    }
    #[test]
    fn drop_is_nonblocking_while_reducer_is_handshake_blocked() {
        let shared = Arc::new(Shared::default());
        let handle = ScopeHandle {
            shared: Arc::clone(&shared),
        };
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_loop(shared, |_, _, cancel| {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                assert!(cancel.is_cancelled());
                Err(ScopeError::Cancelled)
            })
        });
        handle.request(stamp(1), sample());
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let begin = Instant::now();
        drop(handle);
        assert!(begin.elapsed() < Duration::from_millis(200));
        release_tx.send(()).unwrap();
        worker.join().unwrap();
    }
}
