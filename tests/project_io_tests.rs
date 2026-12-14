use shotcut::domain;

#[path = "../src/project_io/mod.rs"]
mod project_io;

use project_io::{ProjectIoError, load, save_new};
use shotcut::domain::{
    AssetId, Clip, DomainError, Frame, MediaAsset, MediaInfo, Project, Rate, VideoInfo,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam/project-io-tests");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn entries(&self) -> usize {
        fs::read_dir(&self.0).unwrap().count()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> Project {
    let mut project = Project::default();
    let id = AssetId::new("asset-東京").unwrap();
    project.assets.insert(
        id.clone(),
        MediaAsset {
            path: PathBuf::from("media/été 東京.mp4"),
            info: MediaInfo {
                duration: Frame(300),
                video: VideoInfo {
                    stream_index: 0,
                    width: 1920,
                    height: 1080,
                    frame_rate: Rate::new(30, 1).unwrap(),
                    time_base: Rate::new(1, 90_000).unwrap(),
                    start_pts: 4500,
                },
                audio: None,
            },
        },
    );
    project.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(10),
        out_frame: Frame(120),
    });
    project
}
fn write_json(path: &Path, version: u64, project: &Project) {
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version": version, "project": project}))
            .unwrap(),
    )
    .unwrap();
}

#[test]
fn round_trip_unicode_preserves_ids_timeline_and_stored_relative_paths() {
    let scratch = Scratch::new();
    fs::create_dir(scratch.path("media")).unwrap();
    fs::write(scratch.path("media/été 東京.mp4"), b"media").unwrap();
    let path = scratch.path("projet 東京.json");
    let expected = project();
    save_new(&path, &expected).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 1);
    let (actual, diagnostics) = load(&path).unwrap();
    assert_eq!(actual, expected);
    assert!(diagnostics.missing.is_empty());
    assert_eq!(scratch.entries(), 2, "no staging file remains");
}

#[test]
fn unsupported_versions_are_rejected_before_project_decoding() {
    let scratch = Scratch::new();
    for version in [0, 2, u64::MAX] {
        let path = scratch.path("future.json");
        fs::write(
            &path,
            format!("{{\"schema_version\":{version},\"project\":null}}"),
        )
        .unwrap();
        assert!(
            matches!(load(&path), Err(ProjectIoError::UnsupportedVersion { found, supported: 1 }) if found == version)
        );
    }
}

#[test]
fn malformed_or_unversioned_json_is_a_typed_error() {
    let scratch = Scratch::new();
    for bytes in ["not json", "{}", "{\"schema_version\":1,\"project\":null}"] {
        let path = scratch.path("bad.json");
        fs::write(&path, bytes).unwrap();
        assert!(matches!(load(&path), Err(ProjectIoError::Json(_))));
    }
}

#[test]
fn moved_project_reports_missing_media_relative_to_new_parent_without_substitution() {
    let scratch = Scratch::new();
    fs::create_dir(scratch.path("media")).unwrap();
    fs::write(
        scratch.path("media/été 東京.mp4"),
        b"present at old location",
    )
    .unwrap();
    let original = project();
    save_new(&scratch.path("original.json"), &original).unwrap();
    let moved = scratch.path("moved");
    fs::create_dir(&moved).unwrap();
    let path = moved.join("project.json");
    fs::rename(scratch.path("original.json"), &path).unwrap();
    let (actual, diagnostics) = load(&path).unwrap();
    assert_eq!(actual, original);
    assert_eq!(diagnostics.missing.len(), 1);
    let missing = &diagnostics.missing[0];
    assert_eq!(missing.asset_id, AssetId::new("asset-東京").unwrap());
    assert_eq!(missing.stored_path, PathBuf::from("media/été 東京.mp4"));
    assert_eq!(missing.resolved_path, moved.join("media/été 東京.mp4"));
}

#[test]
fn backslash_paths_resolve_without_mutating_the_saved_form() {
    let scratch = Scratch::new();
    fs::create_dir(scratch.path("media")).unwrap();
    fs::write(scratch.path("media/été 東京.mp4"), b"media").unwrap();
    let mut expected = project();
    expected.assets.values_mut().next().unwrap().path = PathBuf::from("media\\été 東京.mp4");
    let path = scratch.path("project.json");
    save_new(&path, &expected).unwrap();
    let (actual, diagnostics) = load(&path).unwrap();
    assert_eq!(actual, expected);
    assert!(diagnostics.missing.is_empty());
}

#[test]
fn invalid_clip_is_rejected_on_load_and_before_save_creates_files() {
    let scratch = Scratch::new();
    let mut invalid = project();
    invalid.track.clips[0].out_frame = invalid.track.clips[0].in_frame;
    let path = scratch.path("invalid.json");
    assert!(matches!(
        save_new(&path, &invalid),
        Err(ProjectIoError::InvalidProject(
            DomainError::InvalidClipRange { .. }
        ))
    ));
    assert_eq!(scratch.entries(), 0);
    write_json(&path, 1, &invalid);
    assert!(matches!(
        load(&path),
        Err(ProjectIoError::InvalidProject(
            DomainError::InvalidClipRange { .. }
        ))
    ));
}

#[test]
fn traversal_and_absolute_stored_paths_are_rejected_by_domain_validation() {
    let scratch = Scratch::new();
    for bad in [
        "../outside.mp4",
        "media/../../outside.mp4",
        "media\\..\\outside.mp4",
        "C:\\outside.mp4",
        "\\\\server\\share\\x.mp4",
        "/outside.mp4",
    ] {
        let mut invalid = project();
        invalid.assets.values_mut().next().unwrap().path = PathBuf::from(bad);
        let path = scratch.path("invalid.json");
        write_json(&path, 1, &invalid);
        assert!(
            matches!(
                load(&path),
                Err(ProjectIoError::InvalidProject(
                    DomainError::InvalidAssetPath { .. }
                ))
            ),
            "{bad}"
        );
        assert!(
            matches!(
                save_new(&scratch.path("new.json"), &invalid),
                Err(ProjectIoError::InvalidProject(
                    DomainError::InvalidAssetPath { .. }
                ))
            ),
            "{bad}"
        );
    }
}

#[test]
fn existing_destination_remains_byte_for_byte_unchanged_and_staging_is_cleaned() {
    let scratch = Scratch::new();
    let path = scratch.path("existing.json");
    fs::write(&path, b"do not overwrite\0").unwrap();
    let error = save_new(&path, &project()).unwrap_err();
    assert!(
        matches!(error, ProjectIoError::Io { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists)
    );
    assert_eq!(fs::read(path).unwrap(), b"do not overwrite\0");
    assert_eq!(scratch.entries(), 1);
}

#[test]
fn failed_publication_to_directory_cleans_staging() {
    let scratch = Scratch::new();
    let path = scratch.path("destination");
    fs::create_dir(&path).unwrap();
    assert!(save_new(&path, &project()).is_err());
    assert!(path.is_dir());
    assert_eq!(scratch.entries(), 1);
}

#[test]
fn missing_parent_returns_io_error_without_creating_directories() {
    let scratch = Scratch::new();
    assert!(matches!(
        save_new(&scratch.path("absent/project.json"), &project()),
        Err(ProjectIoError::Io { .. })
    ));
    assert_eq!(scratch.entries(), 0);
    assert!(matches!(
        load(&scratch.path("absent.json")),
        Err(ProjectIoError::Io { .. })
    ));
}

#[test]
fn concurrent_save_new_has_exactly_one_winner_and_no_staging_remnants() {
    let scratch = Scratch::new();
    let path = scratch.path("race.json");
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                save_new(&path, &project())
            })
        })
        .collect();
    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    for result in results.into_iter().filter(Result::is_err) {
        assert!(
            matches!(result, Err(ProjectIoError::Io { source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists)
        );
    }
    assert_eq!(load(&path).unwrap().0, project());
    assert_eq!(scratch.entries(), 1);
}
#[test]
fn load_refuses_embedded_windows_prefixes_before_missing_media_diagnostics() {
    let scratch = Scratch::new();
    for bad in [
        "media/C:outside.mp4",
        "media\\C:outside.mp4",
        "media/nested/D:outside.mp4",
        "media\\nested\\D:outside.mp4",
        "media/clip.mp4:stream",
    ] {
        let mut p = project();
        p.assets.values_mut().next().unwrap().path = bad.into();
        let file = scratch.path("embedded-prefix.json");
        write_json(&file, 1, &p);
        match load(&file) {
            Err(ProjectIoError::InvalidProject(DomainError::InvalidAssetPath { path, .. })) => {
                assert_eq!(path, PathBuf::from(bad))
            }
            other => panic!("expected invalid-path refusal for {bad:?}, got {other:?}"),
        }
        assert!(matches!(
            save_new(&scratch.path("refused.json"), &p),
            Err(ProjectIoError::InvalidProject(
                DomainError::InvalidAssetPath { .. }
            ))
        ));
        assert!(!scratch.path("refused.json").exists());
    }
}
