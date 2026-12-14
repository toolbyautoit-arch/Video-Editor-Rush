//! Local bounded subtitle I/O. All functions are called only on Studio's I/O worker.
use super::*;
use std::{
    fs::{self, File},
    io::Read,
};
const LIMIT: u64 = 4 * 1024 * 1024;

fn local(path: &Path) -> Outcome<()> {
    let text = path.to_str().ok_or("subtitle path must be Unicode")?;
    if text.is_empty() || text.contains('\0') || text.starts_with(['\\', '/']) && cfg!(windows) {
        return Err("subtitle path must be a local disk path".into());
    }
    let rest = if text.as_bytes().get(1) == Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic()
    {
        if !text
            .as_bytes()
            .get(2)
            .is_some_and(|c| *c == b'/' || *c == b'\\')
        {
            return Err("drive-relative subtitle paths are not supported".into());
        }
        &text[2..]
    } else {
        text
    };
    #[cfg(windows)]
    for part in rest
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
    {
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if part.ends_with(['.', ' '])
            || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            return Err("ambiguous or reserved Windows subtitle path".into());
        }
    }
    if rest.contains(':') {
        return Err("subtitle protocols and alternate streams are forbidden".into());
    }
    Ok(())
}
fn clean_local(path: &Path) -> Outcome<()> {
    #[cfg(windows)]
    if let Some(text) = path.to_str().and_then(|t| t.strip_prefix(r"\\?\")) {
        return local(Path::new(text));
    }
    local(path)
}
fn input(path: &Path, base: &Path) -> Outcome<PathBuf> {
    local(path)?;
    let p = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    let p = p.canonicalize().map_err(|e| e.to_string())?;
    clean_local(&p)?;
    Ok(p)
}
pub(super) fn read(
    path: &Path,
    base: &Path,
    format: subtitle_io::SubtitleFormat,
    rate: Rate,
    prefix: &str,
) -> Outcome<(Vec<timeline::SubtitleCue>, Vec<String>)> {
    let path = input(path, base)?;
    if !fs::metadata(&path).map_err(|e| e.to_string())?.is_file() {
        return Err("subtitles must be a regular file".into());
    }
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("subtitles must be a regular file".into());
    }
    if meta.len() > LIMIT {
        return Err("subtitle file exceeds 4 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("subtitle file exceeds 4 MiB".into());
    }
    std::str::from_utf8(&bytes).map_err(|_| "subtitle file must be UTF-8")?;
    let parsed = subtitle_io::parse(&bytes, format).map_err(|e| e.to_string())?;
    subtitle_io::to_timeline_with_warnings(&parsed, rate, prefix).map_err(|e| e.to_string())
}
#[cfg(windows)]
fn same(left: &Path, right: &Path) -> Outcome<bool> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CompareStringOrdinal(a: *const u16, al: i32, b: *const u16, bl: i32, ignore: i32)
        -> i32;
    }
    let a: Vec<_> = left.as_os_str().encode_wide().collect();
    let b: Vec<_> = right.as_os_str().encode_wide().collect();
    let al = i32::try_from(a.len()).map_err(|_| "path too long")?;
    let bl = i32::try_from(b.len()).map_err(|_| "path too long")?;
    // SAFETY: both buffers contain initialized UTF-16 and outlive this synchronous call.
    match unsafe { CompareStringOrdinal(a.as_ptr(), al, b.as_ptr(), bl, 1) } {
        0 => Err(std::io::Error::last_os_error().to_string()),
        n => Ok(n == 2),
    }
}
#[cfg(not(windows))]
fn same(left: &Path, right: &Path) -> Outcome<bool> {
    Ok(left == right)
}
fn resolved_missing(path: &Path) -> Outcome<PathBuf> {
    let mut tail = Vec::new();
    let mut prefix = path.to_path_buf();
    loop {
        match fs::symlink_metadata(&prefix) {
            Ok(_) => {
                let mut result = prefix.canonicalize().map_err(|e| e.to_string())?;
                for part in tail.iter().rev() {
                    result.push(part);
                }
                return Ok(result);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                tail.push(prefix.file_name().ok_or("invalid path")?.to_os_string());
                if !prefix.pop() {
                    return Err("invalid path".into());
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}
pub(super) fn write(
    path: &Path,
    base: &Path,
    project: &Project,
    document: Option<&Path>,
    track: &timeline::SubtitleTrack,
    format: subtitle_io::SubtitleFormat,
    obsolete: impl Fn() -> bool,
) -> Outcome<PathBuf> {
    let bytes = subtitle_io::encode(track, project.profile.frame_rate, format)
        .map_err(|e| e.to_string())?;
    write_bytes(path, base, project, document, &bytes, obsolete)
}

pub(super) fn write_bytes(
    path: &Path,
    base: &Path,
    project: &Project,
    document: Option<&Path>,
    bytes: &[u8],
    obsolete: impl Fn() -> bool,
) -> Outcome<PathBuf> {
    local(path)?;
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    let parent = path
        .parent()
        .ok_or("destination must name a file")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    clean_local(&parent)?;
    let destination = parent.join(path.file_name().ok_or("destination must name a file")?);
    // Reuse document boundary validation, including missing descendants and escaping/dangling symlinks.
    let protected = document_io::rebase(project, base, base).map_err(|e| e.to_string())?;
    let canonical_base = base.canonicalize().map_err(|e| e.to_string())?;
    let mut sources: Vec<PathBuf> = protected
        .assets
        .values()
        .map(|a| canonical_base.join(&a.path))
        .collect();
    if let Some(document) = document {
        let document = if document.is_absolute() {
            document.to_path_buf()
        } else {
            base.join(document)
        };
        sources.push(resolved_missing(&document)?);
    }
    for source in &sources {
        clean_local(source)?;
        if same(source, &destination)? {
            return Err("subtitle destination is the document or a media source".into());
        }
    }
    if bytes.len() as u64 > LIMIT {
        return Err("subtitle output exceeds 4 MiB".into());
    }
    if obsolete() {
        return Err("subtitle export is obsolete".into());
    }
    publish(&destination, bytes, &sources, obsolete)?;
    Ok(destination)
}

// A private directory avoids accidentally using a missing media source as an
// atomic helper's staging filename. Both the directory and all its descendants
// are checked against every protected path before create-new allocation.
fn publish(
    destination: &Path,
    bytes: &[u8],
    sources: &[PathBuf],
    obsolete: impl Fn() -> bool,
) -> Outcome<()> {
    use std::io::Write;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Stage(PathBuf);
    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("sidecar"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let parent = destination.parent().ok_or("invalid destination")?;
    let stage = loop {
        let candidate = parent.join(format!(
            ".shotcut-subtitle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if same(&candidate, destination)? {
            continue;
        }
        let mut conflict = false;
        for source in sources {
            for ancestor in source.ancestors() {
                if same(&candidate, ancestor)? {
                    conflict = true;
                    break;
                }
            }
            if conflict {
                break;
            }
        }
        if conflict {
            continue;
        }
        match fs::create_dir(&candidate) {
            Ok(()) => break Stage(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    let path = stage.0.join("sidecar");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    // Best-effort cancellation only: revision/generation can change after this
    // check. Coherent captured-snapshot publication is allowed in that race;
    // fs::hard_link still atomically refuses every existing destination.
    if obsolete() {
        return Err("subtitle export is obsolete".into());
    }
    fs::hard_link(&path, destination).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_sidecar_export_cleans_stage_without_publication() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam")
            .join(format!("studio-stale-sidecar-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let destination = root.join("out.srt");
        let mut project = Project::default();
        let track = timeline::SubtitleTrack {
            id: "subtitles".into(),
            name: "Subtitles".into(),
            hidden: false,
            locked: false,
            cues: vec![timeline::SubtitleCue {
                id: "cue".into(),
                start: Frame(0),
                end: Frame(30),
                text: "hello".into(),
                style: Default::default(),
            }],
        };
        project.subtitle_tracks.push(track.clone());
        let calls = AtomicU64::new(0);
        let result = write(
            &destination,
            &root,
            &project,
            None,
            &track,
            subtitle_io::SubtitleFormat::Srt,
            || calls.fetch_add(1, Ordering::Relaxed) > 0,
        );
        assert!(result.unwrap_err().contains("obsolete"));
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir(root).unwrap();
    }
}
