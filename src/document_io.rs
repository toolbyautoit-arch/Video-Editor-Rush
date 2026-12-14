//! Versioned canonical documents with no-replace publication and local media paths.
pub mod search;
use crate::{project_io, timeline};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, DocumentError>;

#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error(
        "unsupported document schema version {found}; supported versions are 1 through {supported}"
    )]
    UnsupportedVersion { found: u64, supported: u64 },
    #[error("invalid document JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid project: {0}")]
    InvalidProject(#[from] timeline::Error),
    #[error("legacy project: {0}")]
    Legacy(#[source] project_io::ProjectIoError),
    #[error("invalid portable project-relative media path: {path}")]
    InvalidPath { path: PathBuf },
    #[error("media path {path} escapes project directory {base}")]
    PathEscape { path: PathBuf, base: PathBuf },
    #[error("document destination is a media source: {path}")]
    SourceDestination { path: PathBuf },
    #[error("I/O failure at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
impl DocumentError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MissingMedia {
    pub stored_path: PathBuf,
    pub resolved_path: PathBuf,
}

#[derive(Deserialize)]
struct Version {
    schema_version: u64,
}
#[derive(Deserialize)]
struct Envelope {
    project: timeline::Project,
}
#[derive(Serialize)]
struct Saved<'a> {
    schema_version: u64,
    project: &'a timeline::Project,
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

// Interpret both slash styles regardless of the host. Never let an embedded
// Windows prefix/ADS, protocol, or parent component acquire platform semantics.
fn portable(path: &Path) -> Result<PathBuf> {
    let invalid = || DocumentError::InvalidPath { path: path.into() };
    let text = path.to_str().ok_or_else(invalid)?;
    if text.is_empty() || text.starts_with(['/', '\\']) || text.contains([':', '\0']) {
        return Err(invalid());
    }
    let mut normalized = PathBuf::new();
    for part in text.split(['/', '\\']) {
        if part == ".." {
            return Err(invalid());
        }
        if !part.is_empty() && part != "." {
            normalized.push(part);
        }
    }
    if normalized.as_os_str().is_empty() || normalized.is_absolute() {
        return Err(invalid());
    }
    Ok(normalized)
}

// Resolve every existing prefix, not just an existing leaf: a missing file
// under an escaping symlink is still unsafe. Dangling symlinks fail closed.
fn guarded(base: &Path, stored: &Path) -> Result<PathBuf> {
    let relative = portable(stored)?;
    let canonical_base = fs::canonicalize(base).map_err(|e| DocumentError::io(base, e))?;
    let mut prefix = canonical_base.clone();
    for part in relative.components() {
        prefix.push(part);
        match fs::symlink_metadata(&prefix) {
            Ok(_) => {
                let resolved =
                    fs::canonicalize(&prefix).map_err(|e| DocumentError::io(&prefix, e))?;
                if !resolved.starts_with(&canonical_base) {
                    return Err(DocumentError::PathEscape {
                        path: stored.into(),
                        base: base.into(),
                    });
                }
                prefix = resolved;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(DocumentError::io(&prefix, error)),
        }
    }
    Ok(prefix)
}

/// Resolve an existing regular source to canonical, portable relative storage.
/// Typed input is never trimmed or converted from a Windows device namespace.
pub fn replacement_path(base: &Path, candidate: &Path) -> Result<PathBuf> {
    let invalid = || DocumentError::InvalidPath {
        path: candidate.into(),
    };
    let text = candidate.to_str().ok_or_else(invalid)?;
    if text.starts_with("\\\\") || text.starts_with("//") {
        return Err(invalid());
    }
    let canonical_base = fs::canonicalize(base).map_err(|e| DocumentError::io(base, e))?;
    if !fs::metadata(&canonical_base)
        .map_err(|e| DocumentError::io(base, e))?
        .is_dir()
    {
        return Err(invalid());
    }

    #[cfg(windows)]
    let absolute = {
        let bytes = text.as_bytes();
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
    };
    #[cfg(not(windows))]
    let absolute = text.starts_with('/');

    #[cfg(windows)]
    let (root, tail) = if absolute {
        (PathBuf::from(&text[..3]), &text[3..])
    } else {
        (PathBuf::new(), text)
    };
    #[cfg(not(windows))]
    let (root, tail) = if absolute {
        (PathBuf::from("/"), &text[1..])
    } else {
        (PathBuf::new(), text)
    };

    // Ordinary Win32 spelling can silently alias names ending in dots/spaces
    // and DOS devices. Reject those spellings, rather than changing their bytes.
    #[cfg(windows)]
    for part in tail
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let device_number = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
            || device_number
            || matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
            )
        {
            return Err(invalid());
        }
    }
    let relative = portable(Path::new(tail))?;
    let resolved = if absolute {
        // Walk before canonicalizing the leaf: an in-base link that escapes and
        // later re-enters must not hide the unsafe intermediate ancestor.
        let mut prefix = fs::canonicalize(&root).map_err(|e| DocumentError::io(&root, e))?;
        let mut entered = prefix.starts_with(&canonical_base);
        for part in relative.components() {
            prefix.push(part);
            prefix = fs::canonicalize(&prefix).map_err(|e| DocumentError::io(&prefix, e))?;
            let inside = prefix.starts_with(&canonical_base);
            if entered && !inside {
                return Err(DocumentError::PathEscape {
                    path: candidate.into(),
                    base: base.into(),
                });
            }
            entered |= inside;
        }
        prefix
    } else {
        guarded(base, &relative)?
    };
    let stored = resolved
        .strip_prefix(&canonical_base)
        .map_err(|_| DocumentError::PathEscape {
            path: candidate.into(),
            base: base.into(),
        })?;
    let stored = portable(stored)?; // also excludes the base directory itself
    let checked = guarded(base, &stored)?;
    let metadata = fs::metadata(&checked).map_err(|e| DocumentError::io(&checked, e))?;
    if !metadata.is_file() {
        return Err(invalid());
    }
    Ok(stored)
}

/// Observe missing/non-file media using the same prefix guards as document I/O.
pub fn diagnose(project: &timeline::Project, base: &Path) -> Result<Vec<MissingMedia>> {
    let mut missing = Vec::new();
    for asset in project.assets.values() {
        guarded(base, &asset.path)?;
        let resolved_path = base.join(portable(&asset.path)?);
        match fs::metadata(&resolved_path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => missing.push(MissingMedia {
                stored_path: asset.path.clone(),
                resolved_path,
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                missing.push(MissingMedia {
                    stored_path: asset.path.clone(),
                    resolved_path,
                });
            }
            Err(error) => return Err(DocumentError::io(&resolved_path, error)),
        }
    }
    Ok(missing)
}

// Inputs have canonical existing ancestors; missing components still retain
// their spelling. Compare those components using the platform's identity policy,
// without changing the stored path. Windows comparison is deliberately
// conservative even for directories opting into case-sensitive names.
#[cfg(windows)]
fn same_platform_path(left: &Path, right: &Path) -> Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CompareStringOrdinal(
            left: *const u16,
            left_len: i32,
            right: *const u16,
            right_len: i32,
            ignore_case: i32,
        ) -> i32;
    }
    let left_wide: Vec<_> = left.as_os_str().encode_wide().collect();
    let right_wide: Vec<_> = right.as_os_str().encode_wide().collect();
    let invalid_length = || DocumentError::InvalidPath { path: left.into() };
    let left_len = i32::try_from(left_wide.len()).map_err(|_| invalid_length())?;
    let right_len = i32::try_from(right_wide.len()).map_err(|_| invalid_length())?;
    // SAFETY: both pointers refer to initialized UTF-16 buffers valid for the
    // explicitly checked lengths for the duration of this synchronous call.
    match unsafe {
        CompareStringOrdinal(
            left_wide.as_ptr(),
            left_len,
            right_wide.as_ptr(),
            right_len,
            1,
        )
    } {
        0 => Err(DocumentError::io(left, io::Error::last_os_error())),
        result => Ok(result == 2), // CSTR_EQUAL
    }
}

#[cfg(not(windows))]
fn same_platform_path(left: &Path, right: &Path) -> Result<bool> {
    Ok(left == right)
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn canonical_ancestor_and_multiple_missing_components_compare_case_insensitively() {
        let base = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let left = base.join("MissingDirectory/NestedMissing/Missing.JSON");
        let right = base.join("missingdirectory/nestedmissing/missing.json");
        assert!(super::same_platform_path(&left, &right).unwrap());
        assert!(
            !super::same_platform_path(&left, &base.join("other/nestedmissing/missing.json"))
                .unwrap()
        );
    }
}

/// Decode the version before interpreting the project payload. Legacy documents
/// use the established loader and deterministic migration; loading never writes.
pub fn load(path: &Path) -> Result<(timeline::Project, Vec<MissingMedia>)> {
    let bytes = fs::read(path).map_err(|e| DocumentError::io(path, e))?;
    let version: Version = serde_json::from_slice(&bytes)?;
    let project = match version.schema_version {
        1 => {
            let (legacy, _) = project_io::load(path).map_err(DocumentError::Legacy)?;
            timeline::Project::from_legacy(&legacy)?
        }
        2 | 3 => serde_json::from_slice::<Envelope>(&bytes)?.project,
        found => {
            return Err(DocumentError::UnsupportedVersion {
                found,
                supported: 3,
            });
        }
    };
    timeline::validate(&project)?;
    let missing = diagnose(&project, parent(path))?;
    Ok((project, missing))
}

/// Publish a fresh document atomically. Never replace existing files,
/// directories, or a missing media source named by the project itself.
pub fn save_new(path: &Path, project: &timeline::Project) -> Result<()> {
    timeline::validate(project)?;
    let base = parent(path);
    diagnose(project, base)?;
    let canonical_base = fs::canonicalize(base).map_err(|e| DocumentError::io(base, e))?;
    let destination = canonical_base.join(
        path.file_name()
            .ok_or_else(|| DocumentError::InvalidPath { path: path.into() })?,
    );
    for asset in project.assets.values() {
        if same_platform_path(&guarded(base, &asset.path)?, &destination)? {
            return Err(DocumentError::SourceDestination { path: path.into() });
        }
    }
    // Schema 2 readers ignore audio_muted and would mix detached audio twice.
    let has_muted_audio = project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .any(|clip| clip.effects.audio_muted);
    let bytes = serde_json::to_vec_pretty(&Saved {
        schema_version: if has_muted_audio { 3 } else { 2 },
        project,
    })?;
    project_io::write_bytes_new(path, &bytes).map_err(|error| match error {
        project_io::ProjectIoError::Io { path, source } => DocumentError::Io { path, source },
        other => DocumentError::Legacy(other),
    })
}

/// Re-express media beneath a new base only when each original resolved path
/// remains its descendant. Missing descendants stay missing, never substituted.
/// Both bases must already exist. The input project is never mutated.
pub fn rebase(
    project: &timeline::Project,
    base: &Path,
    new_base: &Path,
) -> Result<timeline::Project> {
    timeline::validate(project)?;
    let canonical_new = fs::canonicalize(new_base).map_err(|e| DocumentError::io(new_base, e))?;
    let mut result = project.clone();
    for asset in result.assets.values_mut() {
        let resolved = guarded(base, &asset.path)?;
        let relative =
            resolved
                .strip_prefix(&canonical_new)
                .map_err(|_| DocumentError::PathEscape {
                    path: asset.path.clone(),
                    base: new_base.into(),
                })?;
        let relative = portable(relative)?;
        guarded(new_base, &relative)?;
        asset.path = relative;
    }
    timeline::validate(&result)?;
    Ok(result)
}
