use std::path::PathBuf;
use thiserror::Error;

pub use crate::media::{CancelToken, Toolchain};
pub use export::{ExportEvent, ExportHandle, start_export};
pub use plan::{RenderPlan, compile};
pub use preview::{PreviewFrame, preview};

pub mod export;
mod filtergraph;
mod plan;
mod preview;
pub mod timeline;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error(transparent)]
    Media(#[from] crate::media::MediaError),
    #[error(transparent)]
    Domain(#[from] crate::domain::DomainError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid render request: {0}")]
    Invalid(String),
    #[error("render cancelled")]
    Cancelled,
}

pub(crate) fn absolute_file(path: PathBuf) -> Result<PathBuf, RenderError> {
    let metadata = std::fs::metadata(&path)?;
    if !metadata.is_file() {
        return Err(RenderError::Invalid(format!(
            "input is not a regular file: {}",
            path.display()
        )));
    }
    Ok(path.canonicalize()?)
}
