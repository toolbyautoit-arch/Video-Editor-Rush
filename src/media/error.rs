use std::{io, path::PathBuf, process::ExitStatus};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("invalid media input {path}: {reason}")]
    InvalidInput { path: PathBuf, reason: String },
    #[error("tool unavailable: {tool}")]
    ToolUnavailable { tool: String },
    #[error("cannot start {executable}: {source}")]
    Spawn {
        executable: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("process I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("{executable} exited with {status}: {stderr}")]
    ProcessFailed {
        executable: PathBuf,
        status: ExitStatus,
        stderr: String,
    },
    #[error("media job cancelled")]
    Cancelled,
    #[error("invalid ffprobe JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("invalid media metadata: {0}")]
    InvalidMetadata(String),
}
