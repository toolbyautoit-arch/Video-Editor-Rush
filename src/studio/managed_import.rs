//! Worker-only managed admission. The reply owns an uncommitted copy until the
//! controller accepts it; dropping a reply schedules cleanup off the UI thread.
use super::*;
use std::{
    fs,
    io::{Read, Write},
    sync::mpsc::Sender,
};

pub(super) struct Imported {
    pub asset: Asset,
    pub copy: Option<OwnedCopy>,
}
pub(super) struct OwnedCopy {
    directory: PathBuf,
    cleanup: Option<Sender<PathBuf>>,
}
impl OwnedCopy {
    pub fn retain(mut self) {
        self.cleanup = None;
    }
}
impl Drop for OwnedCopy {
    fn drop(&mut self) {
        if let Some(sender) = &self.cleanup {
            let _ = sender.send(self.directory.clone());
        }
    }
}
pub(super) fn cleanup_worker() -> Sender<PathBuf> {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    thread::Builder::new()
        .name("studio-import-cleanup".into())
        .spawn(move || {
            for directory in rx {
                // Never recursively follow an untrusted/replaced directory.
                if plain(&directory).is_ok()
                    && let Ok(entries) = fs::read_dir(&directory)
                {
                    for entry in entries.flatten() {
                        if plain(&entry.path()).is_ok() {
                            let _ = fs::remove_file(entry.path());
                        }
                    }
                    let _ = fs::remove_dir(&directory);
                }
            }
        })
        .expect("start managed import cleanup");
    tx
}
fn plain(path: &Path) -> Outcome<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("reparse points are not supported for managed imports".into());
        }
    }
    if meta.file_type().is_symlink() {
        return Err("symlinks are not supported for managed imports".into());
    }
    Ok(meta)
}
fn plain_chain(path: &Path) -> Outcome<()> {
    // Windows verbatim drive paths iterate as Prefix + RootDir + components.
    // A bare `\\?\\D:`/`D:` prefix is not a usable filesystem path: start
    // symlink/reparse validation at the first concrete rooted component.
    let mut prefix = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                prefix.push(part.as_os_str());
            }
            _ => {
                prefix.push(part.as_os_str());
                plain(&prefix)?;
            }
        }
    }
    Ok(())
}
fn local_input(path: &Path, base: &Path) -> Outcome<PathBuf> {
    #[cfg(windows)]
    let text = path.as_os_str().to_string_lossy().into_owned();
    #[cfg(not(windows))]
    let text = path
        .to_str()
        .ok_or("media path must be Unicode")?
        .to_string();
    if text.starts_with(['\\']) || text.starts_with("//") || text.is_empty() {
        return Err("only ordinary local filesystem paths are supported".into());
    }
    let tail = if text.as_bytes().get(1) == Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic()
    {
        if !path.is_absolute() {
            return Err("drive-relative paths are not supported".into());
        }
        &text[2..]
    } else {
        &text
    };
    if tail.contains([':', '\0']) || tail.split(['/', '\\']).any(|c| c == "..") {
        return Err("protocols, alternate streams and parent traversal are not supported".into());
    }
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    // Validate spelling before canonicalization can normalize an unsafe namespace.
    #[cfg(windows)]
    let path = PathBuf::from(path.as_os_str().to_string_lossy().replace('/', "\\"));
    let path = super::relink::checked_probe_path(&path)?;
    plain_chain(&path)?;
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    super::relink::checked_probe_path(&canonical)?;
    if !plain(&canonical)?.is_file() {
        return Err("media must be a regular file".into());
    }
    Ok(canonical)
}
pub(super) fn run(
    path: &Path,
    base: &Path,
    tools: &Toolchain,
    cancel: &CancelToken,
    obsolete: impl Fn() -> bool,
    cleanup: &Sender<PathBuf>,
) -> Outcome<Imported> {
    let check = || {
        if cancel.is_cancelled() || obsolete() {
            Err("import cancelled or obsolete".to_string())
        } else {
            Ok(())
        }
    };
    check()?;
    let requested_base = base;
    let base = base
        .canonicalize()
        .map_err(|e| format!("project base {}: {e}", requested_base.display()))?;
    let source =
        local_input(path, &base).map_err(|e| format!("source path {}: {e}", path.display()))?;
    let (probe, relative, copy) = if let Ok(relative) = source.strip_prefix(&base) {
        (source.clone(), relative.to_path_buf(), None)
    } else {
        check()?;
        let directory = base.join(".shotcut-media");
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
        plain_chain(&directory)?;
        if !plain(&directory)?.is_dir()
            || directory.canonicalize().map_err(|e| e.to_string())? != directory
        {
            return Err("unsafe managed media directory".into());
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let owned = loop {
            let owned = directory.join(format!(
                "import-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&owned) {
                Ok(()) => break owned,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        };
        let guard = OwnedCopy {
            directory: owned.clone(),
            cleanup: Some(cleanup.clone()),
        };
        plain_chain(&owned)?;
        let destination = owned.join(source.file_name().ok_or("media must name a file")?);
        let mut input = fs::File::open(&source).map_err(|e| e.to_string())?;
        let before = input.metadata().map_err(|e| e.to_string())?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|e| e.to_string())?;
        let mut buffer = vec![0u8; 256 * 1024];
        loop {
            check()?;
            let n = input.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        }
        output.sync_all().map_err(|e| e.to_string())?;
        let after = input.metadata().map_err(|e| e.to_string())?;
        if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
            return Err("source changed while importing".into());
        }
        drop(output);
        plain_chain(&destination)?;
        // A canonical Windows path may use the `\\?\\` namespace that the
        // portable document validator correctly rejects as a UNC/device path.
        // The destination was constructed beneath the canonical base above;
        // derive its rooted, canonical-base-relative spelling first, then feed
        // that relative path through the usual portable/symlink-safe validator.
        let copied_relative = destination
            .strip_prefix(&base)
            .map_err(|_| "managed import destination escaped project base")?;
        let relative =
            document_io::replacement_path(&base, copied_relative).map_err(|e| e.to_string())?;
        (destination, relative, Some(guard))
    };
    check()?;
    let mut asset = media::probe_asset(&super::relink::checked_probe_path(&probe)?, tools, cancel)
        .map_err(|e| e.to_string())?;
    check()?;
    asset.path = relative;
    Ok(Imported { asset, copy })
}
