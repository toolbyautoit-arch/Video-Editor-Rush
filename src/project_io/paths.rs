use crate::domain::Project;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::{MissingMedia, MissingMediaDiagnostics, ProjectIoError, Result};

pub(super) fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

// Domain validation runs first. Accept either separator convention, but retain
// the original PathBuf in Project and diagnostics; do not canonicalize/rewrite it.
fn resolve(parent: &Path, stored: &Path) -> PathBuf {
    let mut resolved = parent.to_path_buf();
    if let Some(text) = stored.to_str() {
        for part in text
            .split(['/', '\\'])
            .filter(|part| !part.is_empty() && *part != ".")
        {
            resolved.push(part);
        }
    } else {
        resolved.push(stored);
    }
    resolved
}

pub(super) fn diagnose(path: &Path, project: &Project) -> Result<MissingMediaDiagnostics> {
    let mut diagnostics = MissingMediaDiagnostics::default();
    for (asset_id, asset) in &project.assets {
        let resolved_path = resolve(parent(path), &asset.path);
        match fs::metadata(&resolved_path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => diagnostics.missing.push(MissingMedia {
                asset_id: asset_id.clone(),
                stored_path: asset.path.clone(),
                resolved_path,
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                diagnostics.missing.push(MissingMedia {
                    asset_id: asset_id.clone(),
                    stored_path: asset.path.clone(),
                    resolved_path,
                });
            }
            Err(error) => return Err(ProjectIoError::io(&resolved_path, error)),
        }
    }
    Ok(diagnostics)
}
