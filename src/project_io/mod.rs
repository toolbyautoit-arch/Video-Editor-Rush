//! Versioned project files. Stored asset paths stay relative and are never substituted.
mod atomic;
mod paths;
mod schema;

use crate::domain::{AssetId, DomainError, Project, validate};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, ProjectIoError>;

#[derive(Debug, thiserror::Error)]
pub enum ProjectIoError {
    #[error("unsupported project schema version {found}; supported version is {supported}")]
    UnsupportedVersion { found: u64, supported: u64 },
    #[error("invalid project JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid project: {0}")]
    InvalidProject(#[from] DomainError),
    #[error("I/O failure at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl ProjectIoError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MissingMedia {
    pub asset_id: AssetId,
    pub stored_path: PathBuf,
    pub resolved_path: PathBuf,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MissingMediaDiagnostics {
    pub missing: Vec<MissingMedia>,
}

/// Load and validate a project; absent media is reported without changing the project.
/// Access errors other than missing files remain I/O errors, not missing-media reports.
pub fn load(path: &Path) -> Result<(Project, MissingMediaDiagnostics)> {
    let bytes = fs::read(path).map_err(|error| ProjectIoError::io(path, error))?;
    let project = schema::decode(&bytes)?;
    validate(&project)?;
    let diagnostics = paths::diagnose(path, &project)?;
    Ok((project, diagnostics))
}

/// Save to a new destination only. No existing file, directory, or racing writer
/// is replaced. The project must already contain domain-valid relative paths.
pub fn save_new(path: &Path, project: &Project) -> Result<()> {
    validate(project)?;
    let bytes = schema::encode(project)?;
    atomic::write_new(path, &bytes)
}

/// Share the tested no-replace publication with newer document envelopes.
// Legacy integration tests also compile this module without document_io.
#[allow(dead_code)]
pub(crate) fn write_bytes_new(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic::write_new(path, bytes)
}
