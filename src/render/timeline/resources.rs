//! Owned, immutable workspace-only FFmpeg resources. No user-controlled basenames.
use crate::render::RenderError;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
static NEXT: AtomicU64 = AtomicU64::new(0);
#[derive(Debug)]
pub(super) struct RenderResources {
    directory: PathBuf,
    next: AtomicU64,
    registry: Mutex<Registry>,
}
#[derive(Debug, Default)]
struct Registry {
    files: Vec<PathBuf>,
    streams: BTreeMap<(i64, bool, bool), PathBuf>,
    stream_bytes: usize,
}
impl RenderResources {
    pub fn new(base: &Path) -> Result<Self, RenderError> {
        let parent = base.join(".shotcut-rust-render");
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let metadata = fs::symlink_metadata(&parent)?;
        if metadata.file_type().is_symlink()
            || !metadata.is_dir()
            || parent.canonicalize()?.parent() != Some(base)
        {
            return Err(RenderError::Invalid(
                "unsafe render resource directory".into(),
            ));
        }
        for _ in 0..100 {
            let directory = parent.join(format!(
                "plan-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&directory) {
                Ok(()) => {
                    return Ok(Self {
                        directory,
                        next: AtomicU64::new(0),
                        registry: Mutex::new(Registry::default()),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(RenderError::Invalid(
            "cannot reserve private render directory".into(),
        ))
    }
    pub fn write(&self, kind: &str, text: &str) -> Result<PathBuf, RenderError> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| RenderError::Invalid("resource registry lock poisoned".into()))?;
        self.write_owned(&mut registry, kind, text)
    }
    pub fn stream_graph(&self, key: (i64, bool, bool), text: &str) -> Result<PathBuf, RenderError> {
        // One lock covers lookup, both reservations, disk write and publication.
        // No eviction: outstanding raw JobSpecs cannot carry their own lifetime guard.
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| RenderError::Invalid("resource registry lock poisoned".into()))?;
        if let Some(path) = registry.streams.get(&key) {
            return Ok(path.clone());
        }
        let bytes = registry
            .stream_bytes
            .checked_add(text.len())
            .ok_or_else(|| {
                RenderError::Invalid("stream graph size overflow; compile a fresh plan".into())
            })?;
        if registry.streams.len() >= 64 || bytes > 16 * 1024 * 1024 {
            return Err(RenderError::Invalid("render plan stream graph limit reached (64 variants / 16 MiB); compile a fresh plan for more seek positions".into()));
        }
        let path = self.write_owned(&mut registry, "stream-graph", text)?;
        registry.stream_bytes = bytes;
        registry.streams.insert(key, path.clone());
        Ok(path)
    }
    fn write_owned(
        &self,
        registry: &mut Registry,
        kind: &str,
        text: &str,
    ) -> Result<PathBuf, RenderError> {
        let path = self.directory.join(format!(
            "{kind}-{:06}.txt",
            self.next.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let result = (|| -> Result<(), std::io::Error> {
            file.write_all(text.as_bytes())?;
            file.flush()?;
            file.sync_all()?;
            let mut permissions = file.metadata()?.permissions();
            permissions.set_readonly(true);
            file.set_permissions(permissions)
        })();
        drop(file);
        if let Err(error) = result {
            // Only our successful create_new is eligible for rollback. Keep failed
            // removal owned for Drop, but never publish or charge a failed variant.
            if !remove_owned(&path) {
                registry.files.push(path);
            }
            return Err(error.into());
        }
        registry.files.push(path.clone());
        Ok(path)
    }
}
fn remove_owned(path: &Path) -> bool {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.is_file()
        && !meta.file_type().is_symlink()
    {
        #[cfg(windows)]
        {
            let mut permissions = meta.permissions();
            // Windows read-only attribute removal, never Unix permission widening.
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = fs::set_permissions(path, permissions);
        }
        return fs::remove_file(path).is_ok();
    }
    false
}
impl Drop for RenderResources {
    fn drop(&mut self) {
        let registry = self
            .registry
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for path in &registry.files {
            remove_owned(path);
        }
        let _ = fs::remove_dir(&self.directory);
    }
}
/// Escape option parsing, then filtergraph parsing. Not shell quoting.
pub(super) fn filter_option_literal(path: &Path) -> Result<String, RenderError> {
    let value = path
        .to_str()
        .ok_or_else(|| RenderError::Invalid("render path must be Unicode".into()))?
        .replace('\\', "/");
    if value.chars().any(|c| c == '\0' || c == '\n' || c == '\r') {
        return Err(RenderError::Invalid("invalid render resource path".into()));
    }
    let mut option = String::new();
    for c in value.chars() {
        if matches!(c, '\\' | '\'' | ':') {
            option.push('\\');
        }
        option.push(c);
    }
    let mut graph = String::new();
    for c in option.chars() {
        if matches!(c, '\\' | '\'' | ',' | ';' | '[' | ']') || c.is_whitespace() {
            graph.push('\\');
        }
        graph.push(c);
    }
    Ok(graph)
}
