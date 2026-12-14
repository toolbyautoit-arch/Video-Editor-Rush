use shotcut::{
    document_io::{self, DocumentError, MissingMedia},
    timeline::*,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/relink-document-tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn project(paths: &[&str]) -> Project {
    let mut p = Project::default();
    for (index, path) in paths.iter().enumerate() {
        p.assets.insert(
            AssetId::new(format!("asset-{index}")).unwrap(),
            Asset {
                path: path.into(),
                duration: Frame(240),
                duration_rate: Rate::new(24, 1).unwrap(),
                video: Some(VideoInfo {
                    stream_index: 0,
                    width: 1280,
                    height: 720,
                    frame_rate: Rate::new(24, 1).unwrap(),
                    time_base: Rate::new(1, 24).unwrap(),
                    start_pts: 0,
                }),
                audio: None,
                still_image: false,
            },
        );
    }
    p
}
fn raw(path: &Path, p: &Project) {
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version": 2, "project": p})).unwrap(),
    )
    .unwrap();
}

#[test]
fn replacement_path_accepts_inside_relative_and_absolute() {
    let s = Scratch::new();
    fs::create_dir(s.path("media")).unwrap();
    let stored = PathBuf::from("media/雪 source\u{a0}.mp4");
    fs::write(s.0.join(&stored), b"source").unwrap();
    for candidate in [
        stored.clone(),
        PathBuf::from("./media\\雪 source\u{a0}.mp4"),
        s.0.join(&stored),
    ] {
        assert_eq!(
            document_io::replacement_path(&s.0, &candidate).unwrap(),
            stored
        );
    }
    assert_eq!(fs::read(s.0.join(&stored)).unwrap(), b"source");
}

#[test]
fn replacement_path_rejects_unsafe_and_nonfiles() {
    let s = Scratch::new();
    let base = s.path("base");
    fs::create_dir(&base).unwrap();
    fs::create_dir(s.path("base-lookalike")).unwrap();
    fs::write(s.path("outside.mp4"), b"sentinel").unwrap();
    fs::write(s.path("base-lookalike/source.mp4"), b"lookalike").unwrap();
    fs::write(base.join("source.mp4"), b"source").unwrap();
    for bad in [
        "",
        ".",
        "missing.mp4",
        "../outside.mp4",
        "..\\outside.mp4",
        "media/../source.mp4",
        "media\\..\\source.mp4",
        "https://host/file",
        "file:///source.mp4",
        "source.mp4:stream",
        "C:source.mp4",
        "\\\\host\\share\\file",
        "//host/share/file",
        "\\\\?\\C:\\file",
        "\\\\.\\NUL",
        "source\0.mp4",
    ] {
        assert!(
            document_io::replacement_path(&base, Path::new(bad)).is_err(),
            "accepted {bad:?}"
        );
    }
    for bad in [
        &base,
        &s.path("outside.mp4"),
        &s.path("base-lookalike/source.mp4"),
        &base.join("../outside.mp4"),
        &base.join("..\\outside.mp4"),
    ] {
        assert!(
            document_io::replacement_path(&base, bad).is_err(),
            "accepted {bad:?}"
        );
    }
    assert_eq!(fs::read(s.path("outside.mp4")).unwrap(), b"sentinel");
    assert_eq!(fs::read(base.join("source.mp4")).unwrap(), b"source");
}

#[cfg(windows)]
#[test]
fn replacement_path_never_rewrites_sensitive_windows_input() {
    let s = Scratch::new();
    fs::write(s.path("source.mp4"), b"ordinary").unwrap();
    fs::write(s.path(" leading\u{a0}.mp4"), b"exact").unwrap();
    assert_eq!(
        document_io::replacement_path(&s.0, Path::new(" leading\u{a0}.mp4")).unwrap(),
        PathBuf::from(" leading\u{a0}.mp4")
    );
    for bad in ["source.mp4 ", "source.mp4.", "NUL", "con.txt", "COM1.mp4"] {
        assert!(
            document_io::replacement_path(&s.0, Path::new(bad)).is_err(),
            "rewrote {bad:?}"
        );
        assert!(
            document_io::replacement_path(&s.0, &s.0.join(bad)).is_err(),
            "rewrote absolute {bad:?}"
        );
    }
}

fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    let result = std::os::windows::fs::symlink_dir(target, link);
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, link);
    match result {
        Ok(()) => true,
        #[cfg(windows)]
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(1314) => {
            eprintln!(
                "SYMLINK CAPABILITY UNAVAILABLE: {e}; escaping/dangling/in-base link assertions NOT EXECUTED"
            );
            false
        }
        Err(e) => panic!("symlink fixture: {e}"),
    }
}

#[test]
fn replacement_path_checks_each_symlink_prefix() {
    let s = Scratch::new();
    let base = s.path("base");
    fs::create_dir(&base).unwrap();
    fs::create_dir(base.join("inside")).unwrap();
    fs::create_dir(s.path("outside")).unwrap();
    fs::write(base.join("inside/source.mp4"), b"inside").unwrap();
    fs::write(s.path("outside/source.mp4"), b"sentinel").unwrap();
    if !link_dir(&s.path("outside"), &base.join("escape")) {
        return;
    }
    assert!(link_dir(&base.join("inside"), &base.join("safe")));
    assert!(link_dir(&s.path("absent"), &base.join("dangling")));
    assert!(link_dir(&base.join("inside"), &s.path("outside/back")));
    assert_eq!(
        document_io::replacement_path(&base, Path::new("safe/source.mp4")).unwrap(),
        PathBuf::from("inside/source.mp4")
    );
    for bad in [
        "escape/source.mp4",
        "escape/missing.mp4",
        "escape/back/source.mp4",
        "dangling/missing.mp4",
    ] {
        assert!(
            document_io::replacement_path(&base, Path::new(bad)).is_err(),
            "accepted {bad}"
        );
        assert!(
            document_io::replacement_path(&base, &base.join(bad)).is_err(),
            "accepted absolute {bad}"
        );
        assert!(
            document_io::diagnose(&project(&[bad]), &base).is_err(),
            "diagnose accepted {bad}"
        );
    }
    eprintln!(
        "SYMLINK CAPABILITY AVAILABLE: escaping, missing-descendant, re-entry, dangling and in-base assertions executed"
    );
    assert_eq!(fs::read(s.path("outside/source.mp4")).unwrap(), b"sentinel");
}

#[test]
fn diagnose_preserves_duplicate_paths_and_guarded_errors() {
    let s = Scratch::new();
    fs::create_dir(s.path("directory")).unwrap();
    fs::write(s.path("present.mp4"), b"present").unwrap();
    let p = project(&[
        "media\\missing.mp4",
        "media\\missing.mp4",
        "directory",
        "present.mp4",
    ]);
    let before = p.clone();
    let duplicate = MissingMedia {
        stored_path: "media\\missing.mp4".into(),
        resolved_path: s.path("media/missing.mp4"),
    };
    assert_eq!(
        document_io::diagnose(&p, &s.0).unwrap(),
        vec![
            duplicate.clone(),
            duplicate,
            MissingMedia {
                stored_path: "directory".into(),
                resolved_path: s.path("directory")
            }
        ]
    );
    assert_eq!(p, before);
    for bad in [
        "../missing",
        "..\\missing",
        "https://host/file",
        "media/file:ads",
    ] {
        assert!(matches!(
            document_io::diagnose(&project(&[bad]), &s.0),
            Err(DocumentError::InvalidPath { .. })
        ));
    }
    assert!(document_io::diagnose(&p, &s.path("absent-base")).is_err());
}

#[test]
fn existing_load_rebase_save_protections_hold() {
    let s = Scratch::new();
    let base = s.path("base");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("source.mp4"), b"source sentinel").unwrap();
    let p = project(&["source.mp4", "missing.mp4", "missing.mp4"]);
    let original = base.join("original.json");
    document_io::save_new(&original, &p).unwrap();
    let bytes = fs::read(&original).unwrap();
    assert_eq!(
        document_io::load(&original).unwrap(),
        (p.clone(), document_io::diagnose(&p, &base).unwrap())
    );
    assert!(document_io::save_new(&original, &p).is_err());
    assert!(document_io::save_new(&base.join("source.mp4"), &p).is_err());
    assert!(matches!(
        document_io::save_new(&base.join("missing.mp4"), &p),
        Err(DocumentError::SourceDestination { .. })
    ));
    assert!(!base.join("missing.mp4").exists());
    let rebased = document_io::rebase(&p, &base, &s.0).unwrap();
    assert_eq!(
        rebased
            .assets
            .values()
            .map(|a| a.path.clone())
            .collect::<Vec<_>>(),
        vec![
            PathBuf::from("base/source.mp4"),
            PathBuf::from("base/missing.mp4"),
            PathBuf::from("base/missing.mp4")
        ]
    );
    let saved = s.path("new.json");
    document_io::save_new(&saved, &rebased).unwrap();
    assert_eq!(document_io::load(&saved).unwrap().0, rebased);
    fs::create_dir(s.path("sibling")).unwrap();
    assert!(document_io::rebase(&p, &base, &s.path("sibling")).is_err());
    let invalid = project(&["..\\outside"]);
    raw(&base.join("bad.json"), &invalid);
    assert!(document_io::load(&base.join("bad.json")).is_err());
    assert!(document_io::save_new(&base.join("never.json"), &invalid).is_err());
    assert!(!base.join("never.json").exists());
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert_eq!(
        fs::read(base.join("source.mp4")).unwrap(),
        b"source sentinel"
    );
}
