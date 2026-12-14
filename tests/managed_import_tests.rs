//! Real-tool regression coverage for managed external imports. All fixtures stay under target.
use shotcut::{
    document_io,
    media::{self, CancelToken, JobSpec, Toolchain},
    studio::Studio,
    timeline::Project,
};
use std::{
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WAIT: Duration = Duration::from_secs(20);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&root).expect("create target fixture parent");
        let path = root.join(format!(
            "managed-import-tests-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create unique managed import fixture");
        fs::create_dir(path.join("project")).unwrap();
        fs::create_dir(path.join("external")).unwrap();
        Self(path)
    }
    fn base(&self) -> PathBuf {
        self.0.join("project")
    }
    fn source(&self) -> PathBuf {
        self.0.join("external/source 東京 with spaces.wav")
    }
    fn generate(&self, tools: &Toolchain) -> SourceSnapshot {
        let mut args: Vec<OsString> = [
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=0.12",
            "-c:a",
            "pcm_s16le",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        args.push(self.source().into_os_string());
        media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            },
            &CancelToken::default(),
        )
        .expect("generate small real WAV with FFmpeg");
        SourceSnapshot::new(&self.source())
    }
    fn owned(&self) -> Vec<PathBuf> {
        let root = self.base().join(".shotcut-media");
        match fs::read_dir(&root) {
            Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(error) => panic!("read {}: {error}", root.display()),
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Studio is declared later and drops first; allow cancelled workers to release handles.
        for _ in 0..200 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        if std::thread::panicking() {
            eprintln!("fixture cleanup failed: {}", self.0.display());
        } else {
            panic!("fixture cleanup failed: {}", self.0.display());
        }
    }
}

struct SourceSnapshot {
    bytes: Vec<u8>,
    modified: SystemTime,
}
impl SourceSnapshot {
    fn new(path: &Path) -> Self {
        Self {
            bytes: fs::read(path).unwrap(),
            modified: fs::metadata(path).unwrap().modified().unwrap(),
        }
    }
    fn assert_unchanged(&self, path: &Path) {
        assert_eq!(fs::read(path).unwrap(), self.bytes, "source bytes changed");
        assert_eq!(
            fs::metadata(path).unwrap().modified().unwrap(),
            self.modified,
            "source modification time changed"
        );
    }
}

fn poll_until(studio: &mut Studio, description: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timeout {description}: {}",
            studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn import(studio: &mut Studio, source: PathBuf) {
    assert!(studio.import_external(source), "{}", studio.status);
    poll_until(studio, "import terminal", |s| {
        !s.project.assets.is_empty() || s.status.starts_with("Error")
    });
    assert_eq!(studio.project.assets.len(), 1, "{}", studio.status);
    assert_eq!(studio.status, "Imported media");
}
fn save_barrier(studio: &mut Studio, path: PathBuf) {
    studio.save(path.clone());
    assert!(studio.saving, "save was not queued: {}", studio.status);
    poll_until(studio, "save barrier", |s| !s.saving);
    assert!(path.is_file(), "save barrier failed: {}", studio.status);
}
fn wait_for_cleanup(fixture: &Fixture, studio: &mut Studio) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        if fixture.owned().is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "owned imports leaked: {:?}",
            fixture.owned()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn external_copy_is_relative_serializable_and_source_is_unchanged() {
    let tools = Toolchain::discover().expect("real FFmpeg and ffprobe are required");
    let fixture = Fixture::new();
    let original = fixture.generate(&tools);
    let mut studio = Studio::new(Some(tools), fixture.base());
    import(&mut studio, fixture.source());

    let asset = studio.project.assets.values().next().unwrap();
    assert!(!asset.path.is_absolute());
    assert!(
        asset
            .path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    );
    assert!(asset.path.starts_with(".shotcut-media"));
    assert_eq!(asset.path.file_name(), fixture.source().file_name());
    assert!(
        asset.audio.is_some(),
        "real ffprobe must identify the WAV audio"
    );
    assert!(asset.video.is_none());
    assert_eq!(
        fs::read(fixture.base().join(&asset.path)).unwrap(),
        original.bytes
    );
    assert_eq!(fixture.owned().len(), 1);
    let admitted = studio.project.clone();
    let saved = fixture.base().join("project.json");
    save_barrier(&mut studio, saved.clone());
    let (loaded, missing) = document_io::load(&saved).expect("load saved relative managed asset");
    assert_eq!(loaded, admitted);
    assert!(missing.is_empty());
    original.assert_unchanged(&fixture.source());
}

#[test]
fn undo_redo_retains_owned_copy_and_exact_asset_identity() {
    let tools = Toolchain::discover().expect("real FFmpeg and ffprobe are required");
    let fixture = Fixture::new();
    let original = fixture.generate(&tools);
    let mut studio = Studio::new(Some(tools), fixture.base());
    let empty = studio.project.clone();
    import(&mut studio, fixture.source());
    let admitted = studio.project.clone();
    let (id, asset) = admitted.assets.iter().next().unwrap();
    let copied = fixture.base().join(&asset.path);
    assert!(studio.can_undo());
    studio.undo();
    assert_eq!(studio.project, empty);
    assert!(studio.can_redo());
    save_barrier(&mut studio, fixture.base().join("undone.json"));
    assert_eq!(
        fs::read(&copied).unwrap(),
        original.bytes,
        "Undo must not delete redo media"
    );
    studio.redo();
    assert_eq!(
        studio.project, admitted,
        "Redo must restore the original ID and metadata"
    );
    assert_eq!(studio.project.assets.get(id), Some(asset));
    assert_eq!(fs::read(copied).unwrap(), original.bytes);
    assert_eq!(fixture.owned().len(), 1, "Redo must not recopy the source");
    original.assert_unchanged(&fixture.source());
}

#[test]
fn invalid_external_file_cleans_owned_files_after_probe_failure() {
    let tools = Toolchain::discover().expect("real FFmpeg and ffprobe are required");
    let fixture = Fixture::new();
    fs::write(
        fixture.source(),
        b"not a WAV or any other supported media\n",
    )
    .unwrap();
    let original = SourceSnapshot::new(&fixture.source());
    let mut studio = Studio::new(Some(tools), fixture.base());
    assert!(studio.import_external(fixture.source()));
    poll_until(&mut studio, "invalid probe terminal", |s| {
        s.status.starts_with("Error importing:")
    });
    assert!(
        studio.status.contains("exited with"),
        "must fail in real ffprobe: {}",
        studio.status
    );
    assert!(
        studio.status.contains(".shotcut-media"),
        "ffprobe must see the owned copy: {}",
        studio.status
    );
    assert!(
        fixture.base().join(".shotcut-media").is_dir(),
        "copy allocation must have run"
    );
    wait_for_cleanup(&fixture, &mut studio);
    assert!(
        fixture.owned().is_empty(),
        "owned directories and files must be removed"
    );
    assert_eq!(studio.project, Project::default());
    assert!(!studio.can_undo());
    assert!(!studio.dirty);
    original.assert_unchanged(&fixture.source());
}

#[test]
fn new_project_invalidates_an_observed_copy_before_any_import_reply_is_polled() {
    let tools = Toolchain::discover().expect("real FFmpeg and ffprobe are required");
    let fixture = Fixture::new();
    let original = fixture.generate(&tools);
    let mut studio = Studio::new(Some(tools), fixture.base());
    assert!(studio.import_external(fixture.source()));

    // Filesystem handshake: the actual owned destination must contain every byte.
    // Deliberately do NOT poll Studio: even an already-completed reply remains unaccepted.
    let deadline = Instant::now() + WAIT;
    loop {
        let copied = fixture.owned().iter().any(|directory| {
            fs::read(directory.join(fixture.source().file_name().unwrap()))
                .is_ok_and(|bytes| bytes == original.bytes)
        });
        if copied {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "worker never produced the managed copy"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(studio.project.assets.is_empty());
    studio.new_project();
    assert_eq!(studio.status, "New project");
    let fresh = studio.project.clone();

    // Single I/O worker and FIFO replies: this save cannot finish until the old
    // import has terminated and its reply has been passed through Studio::poll.
    let saved = fixture.base().join("fresh.json");
    save_barrier(&mut studio, saved.clone());
    wait_for_cleanup(&fixture, &mut studio);
    assert_eq!(
        studio.project, fresh,
        "late copied asset entered the fresh document"
    );
    assert_eq!(document_io::load(&saved).unwrap().0, fresh);
    assert!(studio.project.assets.is_empty());
    assert!(!studio.can_undo());
    assert!(!studio.can_redo());
    assert!(!studio.dirty);
    assert!(fixture.owned().is_empty());
    original.assert_unchanged(&fixture.source());
}
