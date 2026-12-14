//! Bounded source/pre-effects stereo waveform analysis, independent of document history.
mod process;
pub mod scopes;
mod waveform;
pub mod worker;
pub use waveform::{
    AudioSource, PcmEnvelope, Peak, SourceKey, Waveform, extract_waveform, reduce_pcm, waveform_job,
};
pub use worker::{Submit, WaveformHandle, WaveformReply, WaveformTicket};

#[derive(Debug, thiserror::Error)]
pub enum AnalysisError {
    #[error("media analysis failed: {0}")]
    Media(#[from] crate::media::MediaError),
    #[error("analysis I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid analysis input: {0}")]
    Invalid(String),
    #[error("analysis resource limit: {0}")]
    Limit(&'static str),
    #[error("analysis cancelled")]
    Cancelled,
    #[error("analysis timed out")]
    TimedOut,
}
