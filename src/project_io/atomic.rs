use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::{ProjectIoError, Result, paths};

static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        // Best effort also covers an unwind. Normal success attempts cleanup
        // once, then ignores its failure after publication.
        let _ = fs::remove_file(&self.0);
    }
}

fn create_stage(destination: &Path) -> Result<(Stage, File)> {
    let parent = paths::parent(destination);
    let working_dir =
        std::env::current_dir().map_err(|error| ProjectIoError::io(destination, error))?;
    let absolute_parent = if parent.is_absolute() {
        parent.to_path_buf()
    } else {
        working_dir.join(parent)
    };
    let absolute_destination = if destination.is_absolute() {
        destination.to_path_buf()
    } else {
        working_dir.join(destination)
    };
    loop {
        let sequence = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
        let path =
            absolute_parent.join(format!(".shotcut-{}-{sequence}.stage", std::process::id()));
        if path == absolute_destination {
            // A caller may intentionally choose a path matching our naming convention.
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((Stage(path), file)),
            // Never touch another writer's staging file, including stale files
            // left by an earlier process that happened to use the same PID.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(ProjectIoError::io(&path, error)),
        }
    }
}

pub(super) fn write_new(destination: &Path, bytes: &[u8]) -> Result<()> {
    write_new_with_cleanup(destination, bytes, |path| fs::remove_file(path))
}

fn write_new_with_cleanup(
    destination: &Path,
    bytes: &[u8],
    cleanup: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<()> {
    let (stage, mut file) = create_stage(destination)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    // Close the handle before attempting publication/cleanup on Windows.
    drop(file);
    written.map_err(|error| ProjectIoError::io(&stage.0, error))?;

    // hard_link is an atomic no-replace publication, including competing saves.
    // rename is intentionally forbidden: on some platforms it replaces files.
    // Unsupported filesystems return an error; there is no unsafe fallback.
    fs::hard_link(&stage.0, destination).map_err(|error| ProjectIoError::io(destination, error))?;
    let _ = cleanup(&stage.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            static NEXT_TEST: AtomicU64 = AtomicU64::new(0);
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(".agentteam/project-io-tests")
                .join(format!(
                    "atomic-{name}-{}-{}",
                    std::process::id(),
                    NEXT_TEST.fetch_add(1, Ordering::Relaxed)
                ));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn published_destination_succeeds_after_cleanup_failure() {
        let root = Scratch::new("unlink-failure");
        let destination = root.0.join("published.json");
        let media = root.0.join("existing-media.bin");
        fs::write(&media, b"untouched media\0").unwrap();
        let payload = b"complete published bytes\0";
        let mut cleanup_calls = 0;
        let mut stage_path = None;
        let result = write_new_with_cleanup(&destination, payload, |stage| {
            cleanup_calls += 1;
            assert_ne!(stage, destination);
            assert_ne!(stage, media);
            assert_eq!(fs::read(&destination).unwrap(), payload);
            assert_eq!(fs::read(stage).unwrap(), payload);
            stage_path = Some(stage.to_path_buf());
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "injected stage unlink failure after publication",
            ))
        });
        assert_eq!(cleanup_calls, 1);
        assert!(!stage_path.unwrap().exists(), "Drop retries stage cleanup");
        assert_eq!(fs::read(&destination).unwrap(), payload);
        assert_eq!(fs::read(&media).unwrap(), b"untouched media\0");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
        assert!(
            result.is_ok(),
            "published destination must succeed: {result:?}"
        );
    }

    #[test]
    fn successful_publication_calls_cleanup_once_on_stage_only() {
        let root = Scratch::new("cleanup-success");
        let destination = root.0.join("published.json");
        let mut cleanup_calls = 0;
        write_new_with_cleanup(&destination, b"complete", |stage| {
            cleanup_calls += 1;
            assert_ne!(stage, destination);
            assert_eq!(fs::read(&destination).unwrap(), b"complete");
            fs::remove_file(stage)
        })
        .unwrap();
        assert_eq!(cleanup_calls, 1);
        assert_eq!(fs::read(&destination).unwrap(), b"complete");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn existing_destination_errors_without_postpublication_cleanup() {
        let root = Scratch::new("no-replace");
        let destination = root.0.join("existing.json");
        fs::write(&destination, b"existing sentinel\0").unwrap();
        let result = write_new_with_cleanup(&destination, b"replacement", |_| {
            panic!("failed hard-link must not call postpublication cleanup")
        });
        assert!(matches!(
            result,
            Err(ProjectIoError::Io { source, .. })
                if source.kind() == io::ErrorKind::AlreadyExists
        ));
        assert_eq!(fs::read(&destination).unwrap(), b"existing sentinel\0");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn competing_writers_publish_exactly_one_complete_payload() {
        let root = Scratch::new("competing-writers");
        let destination = root.0.join("winner.json");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let payloads = [vec![b'A'; 8192], vec![b'B'; 16384]];
        let handles: Vec<_> = payloads
            .iter()
            .cloned()
            .map(|payload| {
                let destination = destination.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    write_new(&destination, &payload)
                })
            })
            .collect();
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        for result in results.into_iter().filter(Result::is_err) {
            assert!(matches!(
                result,
                Err(ProjectIoError::Io { source, .. })
                    if source.kind() == io::ErrorKind::AlreadyExists
            ));
        }
        let published = fs::read(&destination).unwrap();
        assert!(payloads.contains(&published));
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn staging_candidate_cannot_be_the_destination_itself() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam/project-io-tests")
            .join(format!("staging-collision-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let sequence = super::NEXT_STAGE.load(std::sync::atomic::Ordering::Relaxed);
        let destination = root.join(format!(".shotcut-{}-{sequence}.stage", std::process::id()));
        let result = super::write_new(&destination, b"complete");
        let contents = std::fs::read(&destination);
        let entries = std::fs::read_dir(&root).unwrap().count();
        std::fs::remove_dir_all(root).unwrap();
        result.unwrap();
        assert_eq!(contents.unwrap(), b"complete");
        assert_eq!(entries, 1);
    }
}
