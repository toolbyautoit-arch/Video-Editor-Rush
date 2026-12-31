//! Pure playback timing and a single-slot, nonblocking-consumer mailbox.
use std::{sync::Mutex, time::Duration};

#[derive(Clone, Copy, Debug)]
pub struct PlaybackClock {
    start: i64,
    fps_num: u32,
    fps_den: u32,
    end: i64,
}

impl PlaybackClock {
    pub fn new(start: i64, fps_num: u32, fps_den: u32, end: i64) -> Result<Self, String> {
        if start < 0 || start >= end || fps_num == 0 || fps_den == 0 {
            return Err("invalid playback range or frame rate".into());
        }
        Ok(Self {
            start,
            fps_num,
            fps_den,
            end,
        })
    }

    /// Consumed *source* stereo sample frames are authoritative when audio is active.
    /// Silence inserted on underrun must not be included in this counter. Device
    /// buffering latency is not subtracted: this clock denotes callback submission,
    /// not a hardware DAC timestamp (a small backend-dependent lead is possible).
    pub fn position(&self, elapsed: Duration, consumed: Option<u64>) -> i64 {
        let (ticks, scale) = match consumed {
            Some(samples) => (u128::from(samples), 48_000),
            None => (elapsed.as_nanos(), 1_000_000_000),
        };
        let delta = ticks * u128::from(self.fps_num) / (scale * u128::from(self.fps_den));
        let delta = delta.min(i64::MAX as u128) as i64;
        self.start.saturating_add(delta).min(self.end)
    }
}

pub fn frame_bytes(width: u32, height: u32) -> Result<usize, String> {
    if !(16..=4096).contains(&width) || !(16..=4096).contains(&height) {
        return Err("playback dimensions must be in 16..4096".into());
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "playback RGBA size overflow".into())
}

pub fn due_frame(index: i64, position: i64) -> bool {
    index <= position
}

pub struct Latest<T>(Mutex<Option<T>>);
impl<T> Latest<T> {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }
    pub fn publish(&self, value: T) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(value);
        }
    }
    pub fn publish_with(&self, value: T, merge: impl FnOnce(T, T) -> T) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(match slot.take() {
                Some(old) => merge(old, value),
                None => value,
            });
        }
    }
    /// Read metadata without removing a pending value or waiting on a writer.
    pub fn peek<U>(&self, read: impl FnOnce(&T) -> U) -> Option<U> {
        self.0.try_lock().ok()?.as_ref().map(read)
    }
    /// A UI poll never waits for the producer. Values are moved, not deep-copied.
    pub fn take(&self) -> Option<T> {
        self.0.try_lock().ok()?.take()
    }
}

#[cfg(test)]
mod tests {
    use super::Latest;
    #[test]
    fn contended_poll_never_waits() {
        let mailbox = Latest::<u8>::new();
        let _lock = mailbox.0.lock().unwrap();
        assert_eq!(mailbox.take(), None);
        assert_eq!(mailbox.peek(|value| *value), None);
    }
}
