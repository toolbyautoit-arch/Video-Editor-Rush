//! The stream is created, retained and dropped exclusively on the supervisor.
use crate::media::CancelToken;
use cpal::{
    FromSample, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, RingBuffer};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

pub(super) const RING_FRAMES: usize = 24_000; // exactly 0.5s, stereo 48kHz
#[derive(Default)]
pub(super) struct State {
    pub paused: Arc<AtomicBool>,
    pub video_error: Arc<OnceLock<String>>,
    pub consumed: AtomicU64,
    pub decoded: AtomicU64,
    pub ready: AtomicBool,
    pub failed: AtomicBool,
    pub stop: AtomicBool,
    pub done: AtomicBool,
    pub left: AtomicU32,
    pub right: AtomicU32,
}
pub(super) struct Output {
    _stream: cpal::Stream,
    pub state: Arc<State>,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Release);
    }
}

// The default mixer format is common on WASAPI. If it already matches our
// first choice, avoid enumerating and probing all the other device formats.
fn preferred(config: &cpal::SupportedStreamConfig) -> bool {
    config.channels() == 2
        && config.sample_rate().0 == 48_000
        && config.sample_format() == cpal::SampleFormat::F32
}

fn select_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, String> {
    if let Ok(config) = device.default_output_config()
        && preferred(&config)
    {
        return Ok(config);
    }
    let configs = device
        .supported_output_configs()
        .map_err(|e| format!("audio config query: {e}"))?;
    let supported = configs
        .filter(|c| {
            c.channels() == 2 && c.min_sample_rate().0 <= 48_000 && c.max_sample_rate().0 >= 48_000
        })
        .filter(|c| {
            matches!(
                c.sample_format(),
                cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16
            )
        })
        .min_by_key(|c| match c.sample_format() {
            cpal::SampleFormat::F32 => 0,
            cpal::SampleFormat::I16 => 1,
            _ => 2,
        })
        .ok_or("device has no supported stereo 48000 Hz format; video-only fallback")?
        .with_sample_rate(cpal::SampleRate(48_000));
    Ok(supported)
}

pub(super) fn default_device() -> Result<cpal::Device, String> {
    cpal::default_host()
        .default_output_device()
        .ok_or_else(|| "no audio output device".into())
}

pub(super) fn open(
    device: cpal::Device,
    cancel: CancelToken,
    paused: Arc<AtomicBool>,
    video_error: Arc<OnceLock<String>>,
) -> Result<(Output, rtrb::Producer<[f32; 2]>), String> {
    let supported = select_config(&device)?;
    if cancel.is_cancelled() {
        return Err("playback cancelled".into());
    }
    let format = supported.sample_format();
    let config = supported.config();
    let (producer, consumer) = RingBuffer::new(RING_FRAMES);
    let state = Arc::new(State {
        paused,
        video_error,
        ..State::default()
    });
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, consumer, state.clone(), cancel),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, consumer, state.clone(), cancel),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, consumer, state.clone(), cancel),
        _ => unreachable!(),
    }
    .map_err(|e| format!("audio stream create: {e}; video-only fallback"))?;
    stream
        .play()
        .map_err(|e| format!("audio stream start: {e}; video-only fallback"))?;
    Ok((
        Output {
            _stream: stream,
            state,
        },
        producer,
    ))
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut ring: Consumer<[f32; 2]>,
    state: Arc<State>,
    cancel: CancelToken,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let errors = state.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], _| render(data, &mut ring, &state, &cancel),
        move |_| {
            errors.failed.store(true, Ordering::Release);
        },
        None,
    )
}
fn render<T: SizedSample + FromSample<f32>>(
    data: &mut [T],
    ring: &mut Consumer<[f32; 2]>,
    state: &State,
    cancel: &CancelToken,
) {
    let active = state.ready.load(Ordering::Acquire)
        && !state.stop.load(Ordering::Acquire)
        && !state.paused.load(Ordering::Acquire)
        && !state.failed.load(Ordering::Acquire)
        && state.video_error.get().is_none()
        && !cancel.is_cancelled();
    let mut consumed = 0u64;
    let (mut left, mut right) = (0.0f32, 0.0f32);
    for frame in data.chunks_mut(2) {
        let pcm = if active {
            match ring.pop() {
                Ok(pcm) => {
                    consumed += 1;
                    pcm
                }
                Err(_) => [0.0; 2],
            }
        } else {
            [0.0; 2]
        };
        left = left.max(pcm[0].abs());
        right = right.max(pcm[1].abs());
        frame[0] = T::from_sample(pcm[0].clamp(-1.0, 1.0));
        if frame.len() == 2 {
            frame[1] = T::from_sample(pcm[1].clamp(-1.0, 1.0));
        }
    }
    state.consumed.fetch_add(consumed, Ordering::Release);
    state.left.store(left.to_bits(), Ordering::Relaxed);
    state.right.store(right.to_bits(), Ordering::Relaxed);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_path_requires_the_preferred_mixer_format() {
        use cpal::SampleFormat::{F32, I16};
        let config = |channels, rate, format| {
            cpal::SupportedStreamConfig::new(
                channels,
                cpal::SampleRate(rate),
                cpal::SupportedBufferSize::Unknown,
                format,
            )
        };
        assert!(preferred(&config(2, 48_000, F32)));
        assert!(!preferred(&config(1, 48_000, F32)));
        assert!(!preferred(&config(6, 48_000, F32)));
        assert!(!preferred(&config(2, 44_100, F32)));
        assert!(!preferred(&config(2, 48_000, I16)));
    }

    #[test]
    fn primed_pcm_cannot_advance_the_clock_before_start_or_after_cancel() {
        let (mut producer, mut ring) = RingBuffer::new(2);
        producer.push([0.25, -0.5]).unwrap();
        producer.push([0.5, -0.25]).unwrap();
        let state = State::default();
        let cancel = CancelToken::default();
        let mut data = [1.0f32; 2];
        render(&mut data, &mut ring, &state, &cancel);
        assert_eq!(data, [0.0; 2]);
        assert_eq!(state.consumed.load(Ordering::Acquire), 0);
        state.ready.store(true, Ordering::Release);
        render(&mut data, &mut ring, &state, &cancel);
        assert_eq!(data, [0.25, -0.5]);
        cancel.cancel();
        render(&mut data, &mut ring, &state, &cancel);
        assert_eq!(data, [0.0; 2]);
        assert_eq!(state.consumed.load(Ordering::Acquire), 1);
        assert_eq!(ring.pop().unwrap(), [0.5, -0.25]);
    }

    #[test]
    fn failed_decoder_cannot_release_buffered_pcm_on_resume() {
        for video in [true, false] {
            let (mut producer, mut ring) = RingBuffer::new(1);
            producer.push([0.25, -0.5]).unwrap();
            let state = State::default();
            state.ready.store(true, Ordering::Release);
            state.paused.store(true, Ordering::Release);
            if video {
                state.video_error.set("decode".into()).unwrap();
            } else {
                state.failed.store(true, Ordering::Release);
            }
            state.paused.store(false, Ordering::Release);
            let mut data = [1.0f32; 2];
            render(&mut data, &mut ring, &state, &CancelToken::default());
            assert_eq!(data, [0.0; 2]);
            assert_eq!(state.consumed.load(Ordering::Acquire), 0);
            assert_eq!(ring.pop().unwrap(), [0.25, -0.5]);
        }
    }

    #[test]
    fn pause_silences_without_consuming_queued_pcm() {
        let (mut producer, mut ring) = RingBuffer::new(1);
        producer.push([0.25, -0.5]).unwrap();
        let state = State::default();
        state.ready.store(true, Ordering::Release);
        state.paused.store(true, Ordering::Release);
        let cancel = CancelToken::default();
        let mut data = [1.0f32; 2];
        render(&mut data, &mut ring, &state, &cancel);
        assert_eq!(data, [0.0; 2]);
        assert_eq!(state.consumed.load(Ordering::Acquire), 0);
        assert!(producer.push([0.0; 2]).is_err());
        state.paused.store(false, Ordering::Release);
        render(&mut data, &mut ring, &state, &cancel);
        assert_eq!(data, [0.25, -0.5]);
        assert_eq!(state.consumed.load(Ordering::Acquire), 1);
    }
}
