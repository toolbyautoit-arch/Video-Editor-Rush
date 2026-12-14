use crate::{
    studio::Studio,
    timeline::{self, Edit},
};
use std::path::PathBuf;

// Run the production serial worker and native media::run path. A marker
// handshake proves the old child is active before document replacement.
struct ProbeFixture(PathBuf);
impl ProbeFixture {
    fn new() -> Self {
        use std::{
            process::Command,
            sync::atomic::{AtomicU64, Ordering},
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "studio-probe-cancel-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&root).unwrap();
        let result = Self(root);
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/studio/tests/probe_fixture.rs");
        let output = Command::new("rustc")
            .arg("--edition=2024")
            .arg(&source)
            .arg("-o")
            .arg(result.executable())
            .output()
            .expect("compile native probe fixture");
        assert!(
            output.status.success(),
            "probe fixture compilation: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        for name in ["blocked.wav", "queued-old.wav", "fast.wav"] {
            std::fs::write(result.path(name), b"regular probe input").unwrap();
        }
        result
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn executable(&self) -> PathBuf {
        self.path(if cfg!(windows) { "probe.exe" } else { "probe" })
    }
    fn studio(&self) -> Studio {
        Studio::new(
            Some(crate::media::Toolchain {
                ffmpeg: self.executable(),
                ffprobe: self.executable(),
            }),
            self.0.clone(),
        )
    }
    fn wait_started(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !self.path("blocked.started").is_file() {
            assert!(
                std::time::Instant::now() < deadline,
                "worker never launched native probe"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn drive(&self, studio: &mut Studio, purpose: &str, ready: impl Fn(&Studio) -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            studio.poll();
            if ready(studio) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{purpose}: old-document probe starved the serial I/O worker; status: {}",
                studio.status
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
impl Drop for ProbeFixture {
    fn drop(&mut self) {
        let _ = std::fs::write(self.path("blocked.release"), b"cleanup");
        for _ in 0..100 {
            match std::fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        eprintln!("could not clean native probe fixture {}", self.0.display());
    }
}

#[test]
fn new_project_cancels_active_probe_and_unblocks_new_generation_save_and_import() {
    let fixture = ProbeFixture::new();
    let mut s = fixture.studio();
    s.import("blocked.wav".into());
    fixture.wait_started();
    s.import("queued-old.wav".into());
    s.new_project();
    s.save(fixture.path("new.json"));
    assert!(s.saving);
    fixture.drive(&mut s, "save after New", |s| !s.saving);
    assert!(s.document_path.is_some(), "{}", s.status);
    assert!(fixture.path("new.json").is_file());
    assert!(
        !fixture.path("blocked.release").exists(),
        "test must not release the active child"
    );
    assert!(
        !fixture.path("queued-old.started").exists(),
        "queued old-generation probe must not run"
    );
    s.import("fast.wav".into());
    fixture.drive(&mut s, "import after New", |s| s.project.assets.len() == 1);
    assert_eq!(
        s.project.assets.values().next().unwrap().path,
        PathBuf::from("fast.wav")
    );
    assert!(s.dirty && s.can_undo());
}

#[test]
fn open_cancels_active_probe_and_unblocks_new_generation_open_and_import() {
    let fixture = ProbeFixture::new();
    let opened = timeline::apply(
        &timeline::Project::default(),
        Edit::SetNotes {
            notes: "opened document".into(),
        },
    )
    .unwrap();
    crate::document_io::save_new(&fixture.path("opened.json"), &opened).unwrap();
    let mut s = fixture.studio();
    s.import("blocked.wav".into());
    fixture.wait_started();
    s.import("queued-old.wav".into());
    s.open(fixture.path("opened.json"));
    fixture.drive(&mut s, "open after old import", |s| {
        s.document_path.is_some()
    });
    assert_eq!(s.project, opened);
    assert!(!s.dirty && !s.can_undo());
    assert!(!fixture.path("blocked.release").exists());
    assert!(!fixture.path("queued-old.started").exists());
    s.import("fast.wav".into());
    fixture.drive(&mut s, "import after Open", |s| s.project.assets.len() == 1);
    assert_eq!(
        s.project.assets.values().next().unwrap().path,
        PathBuf::from("fast.wav")
    );
}

#[test]
fn ordinary_edits_and_rejected_save_preserve_inflight_import() {
    let fixture = ProbeFixture::new();
    let mut s = fixture.studio();
    s.import("blocked.wav".into());
    fixture.wait_started();
    s.edit(Edit::SetNotes {
        notes: "edit while probing".into(),
    });
    s.undo();
    s.redo();
    s.save(fixture.path("rejected.json"));
    assert!(!s.saving);
    assert!(s.status.contains("imports are pending"));
    std::fs::write(fixture.path("blocked.release"), b"finish import").unwrap();
    fixture.drive(&mut s, "ordinary edit must preserve import", |s| {
        s.project.assets.len() == 1
    });
    assert_eq!(s.project.notes, "edit while probing");
    assert_eq!(
        s.project.assets.values().next().unwrap().path,
        PathBuf::from("blocked.wav")
    );
    assert!(!fixture.path("rejected.json").exists());
}
