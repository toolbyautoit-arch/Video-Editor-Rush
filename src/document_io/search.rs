//! Bounded filesystem observations for missing-media search.
//!
//! All lexical ancestors are checked before canonicalization. These checks
//! detect ordinary link/stat changes; they do not provide handle-based immunity
//! to hostile filesystem races.
use std::{
    fs::{self, Metadata},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

const ENTRY_LIMIT: usize = 10_000;
const DIRECTORY_DEPTH_LIMIT: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scan {
    pub files: Vec<PathBuf>,
    pub skipped_links: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub relative: PathBuf,
    pub canonical: PathBuf,
    pub length: u64,
    pub modified: SystemTime,
}

fn invalid(path: &Path) -> String {
    format!("unsafe search path: {}", path.display())
}
fn io(path: &Path, error: std::io::Error) -> String {
    format!("I/O failure at {}: {error}", path.display())
}

// Interpret both separators just like portable document storage, but reject
// Win32 alias/device spellings rather than silently repairing typed bytes.
fn lexical(path: &Path, generated_base: bool) -> Result<PathBuf, String> {
    let text = path.to_str().ok_or_else(|| invalid(path))?;
    #[cfg(windows)]
    let text = if let Some(ordinary) = text.strip_prefix("\\\\?\\") {
        if !generated_base {
            return Err(invalid(path));
        }
        let bytes = ordinary.as_bytes();
        if bytes.len() < 3
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || bytes[2] != b'\\'
        {
            return Err(invalid(path));
        }
        ordinary
    } else {
        text
    };
    #[cfg(not(windows))]
    let _ = generated_base;
    if text.is_empty() || text.starts_with("\\\\") || text.starts_with("//") || text.contains('\0')
    {
        return Err(invalid(path));
    }
    #[cfg(windows)]
    let (mut result, tail) = {
        let bytes = text.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
        {
            (PathBuf::from(&text[..3]), &text[3..])
        } else {
            if text.starts_with(['/', '\\']) {
                return Err(invalid(path));
            }
            (PathBuf::new(), text)
        }
    };
    #[cfg(not(windows))]
    let (mut result, tail) = if let Some(tail) = text.strip_prefix('/') {
        (PathBuf::from("/"), tail)
    } else {
        if text.starts_with('\\') {
            return Err(invalid(path));
        }
        (PathBuf::new(), text)
    };
    for part in tail.split(['/', '\\']) {
        if part == ".." || part.contains(':') {
            return Err(invalid(path));
        }
        if part.is_empty() || part == "." {
            continue;
        }
        #[cfg(windows)]
        {
            let stem = part
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end_matches(' ')
                .to_ascii_uppercase();
            let numbered_device = stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|number| {
                    matches!(
                        number,
                        "1" | "2"
                            | "3"
                            | "4"
                            | "5"
                            | "6"
                            | "7"
                            | "8"
                            | "9"
                            | "\u{b9}"
                            | "\u{b2}"
                            | "\u{b3}"
                    )
                });
            if part.ends_with(['.', ' '])
                || part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
                || numbered_device
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
                )
            {
                return Err(invalid(path));
            }
        }
        result.push(part);
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    Ok(result)
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

// Includes the volume root and every ancestor of base, not just descendants.
fn checked_chain(path: &Path) -> Result<Metadata, String> {
    let mut prefix = PathBuf::new();
    let mut last = None;
    for component in path.components() {
        prefix.push(component.as_os_str());
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        let metadata = fs::symlink_metadata(&prefix).map_err(|e| io(&prefix, e))?;
        if is_link(&metadata) {
            return Err(format!("linked/reparse search path: {}", prefix.display()));
        }
        last = Some(metadata);
    }
    last.ok_or_else(|| invalid(path))
}

fn checked_base(base: &Path) -> Result<PathBuf, String> {
    let base_spelling = lexical(base, true)?;
    let absolute = if base_spelling.is_absolute() {
        base_spelling
    } else {
        let cwd = std::env::current_dir().map_err(|e| io(base, e))?;
        lexical(&cwd, true)?.join(base_spelling)
    };
    if !checked_chain(&absolute)?.is_dir() {
        return Err(invalid(base));
    }
    let canonical = fs::canonicalize(&absolute).map_err(|e| io(&absolute, e))?;
    // Only internally generated canonical drive-prefix adaptation is allowed;
    // prove it retains identity instead of assuming prefix removal is harmless.
    let original = fs::canonicalize(base).map_err(|e| io(base, e))?;
    if original != canonical {
        return Err(invalid(base));
    }
    Ok(canonical)
}

fn resolve(base: &Path, candidate: &Path) -> Result<(PathBuf, Metadata), String> {
    let spelling = lexical(candidate, false)?;
    let absolute = if spelling.is_absolute() {
        spelling
    } else {
        lexical(base, true)?.join(spelling)
    };
    let metadata = checked_chain(&absolute)?;
    let canonical = fs::canonicalize(&absolute).map_err(|e| io(&absolute, e))?;
    if !canonical.starts_with(base) {
        return Err(format!(
            "search path {} escapes base {}",
            candidate.display(),
            base.display()
        ));
    }
    Ok((canonical, metadata))
}

/// Validate an existing ordinary directory equal to or beneath base. The return
/// value is canonical and absolute; relative `.` is an explicit valid root.
pub fn validate_root(base: &Path, root: &Path) -> Result<PathBuf, String> {
    let base = checked_base(base)?;
    let (root, metadata) = resolve(&base, root)?;
    if !metadata.is_dir() {
        return Err(invalid(&root));
    }
    Ok(root)
}

fn stored(base: &Path, canonical: &Path) -> Result<PathBuf, String> {
    let relative = canonical
        .strip_prefix(base)
        .map_err(|_| invalid(canonical))?;
    let portable = super::portable(relative).map_err(|e| e.to_string())?;
    // A filename containing a host-literal backslash must not become a different
    // storage path after portable normalization.
    if portable != relative {
        return Err(invalid(canonical));
    }
    lexical(&portable, false)?;
    Ok(portable)
}

/// Observe an existing regular, no-link file, using canonical portable storage.
/// Required modification-time failures propagate rather than weakening checks.
pub fn observe(base: &Path, candidate: &Path) -> Result<Observation, String> {
    let base = checked_base(base)?;
    let (canonical, metadata) = resolve(&base, candidate)?;
    if !metadata.is_file() {
        return Err(invalid(candidate));
    }
    let relative = stored(&base, &canonical)?;
    let modified = metadata.modified().map_err(|e| io(&canonical, e))?;
    Ok(Observation {
        relative,
        canonical,
        length: metadata.len(),
        modified,
    })
}

fn check_cancel(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("media search cancelled".into())
    } else {
        Ok(())
    }
}

struct Walker<'a, F> {
    base: &'a Path,
    cancelled: &'a F,
    entries: usize,
    scan: Scan,
}
impl<F: Fn() -> bool> Walker<'_, F> {
    fn walk(&mut self, directory: &Path, depth: usize) -> Result<(), String> {
        check_cancel(self.cancelled)?;
        // Recheck the directory chain immediately before opening it. The
        // iterator is streamed; no unbounded per-directory collection/sort.
        if !checked_chain(&lexical(directory, true)?)?.is_dir() {
            return Err(invalid(directory));
        }
        let entries = fs::read_dir(directory).map_err(|e| io(directory, e))?;
        for entry in entries {
            check_cancel(self.cancelled)?;
            let entry = entry.map_err(|e| io(directory, e))?;
            self.entries += 1;
            if self.entries > ENTRY_LIMIT {
                return Err("media search exceeds 10000 entries".into());
            }
            let path = entry.path();
            // Even skipped entries must have a representable name. Links are
            // inspected only with lstat, never canonicalized or probed.
            entry.file_name().to_str().ok_or_else(|| invalid(&path))?;
            let metadata = fs::symlink_metadata(&path).map_err(|e| io(&path, e))?;
            if is_link(&metadata) {
                self.scan.skipped_links += 1;
                continue;
            }
            lexical(&path, true)?;
            if metadata.is_dir() {
                if depth == DIRECTORY_DEPTH_LIMIT {
                    return Err("media search exceeds directory depth 32".into());
                }
                self.walk(&path, depth + 1)?;
            } else if metadata.is_file() {
                let canonical = fs::canonicalize(&path).map_err(|e| io(&path, e))?;
                self.scan.files.push(stored(self.base, &canonical)?);
            }
        }
        check_cancel(self.cancelled)
    }
}

/// Complete a bounded recursive scan before returning any candidates. Every
/// encountered child counts, including links and ordinary nonregular entries;
/// directory depth is root=0 and files within directory depth 32 are allowed.
pub fn scan(base: &Path, root: &Path, cancelled: impl Fn() -> bool) -> Result<Scan, String> {
    let result = (|| {
        check_cancel(&cancelled)?;
        let canonical_base = checked_base(base)?;
        let canonical_root = validate_root(base, root)?;
        let mut walker = Walker {
            base: &canonical_base,
            cancelled: &cancelled,
            entries: 0,
            scan: Scan {
                files: Vec::new(),
                skipped_links: 0,
            },
        };
        walker.walk(&canonical_root, 0)?;
        walker.scan.files.sort();
        if validate_root(base, root)? != canonical_root {
            return Err("media search root changed".into());
        }
        check_cancel(&cancelled)?;
        Ok(walker.scan)
    })();
    // An observed cancellation also wins over an I/O/validation error.
    check_cancel(&cancelled)?;
    result
}
