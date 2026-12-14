use shotcut::{
    document_io::{self, DocumentError},
    domain, timeline,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/document-tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("fixture: {error}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn legacy() -> domain::Project {
    let mut p = domain::Project::default();
    let id = domain::AssetId::new("asset-unicode-雪").unwrap();
    p.assets.insert(
        id.clone(),
        domain::MediaAsset {
            path: "media/雪.mp4".into(),
            info: domain::MediaInfo {
                duration: domain::Frame(300),
                video: domain::VideoInfo {
                    stream_index: 0,
                    width: 1280,
                    height: 720,
                    frame_rate: domain::Rate::new(30, 1).unwrap(),
                    time_base: domain::Rate::new(1, 90000).unwrap(),
                    start_pts: 0,
                },
                audio: None,
            },
        },
    );
    p.track.clips.push(domain::Clip {
        asset_id: id,
        in_frame: domain::Frame(10),
        out_frame: domain::Frame(90),
    });
    p
}
fn project() -> timeline::Project {
    timeline::Project::from_legacy(&legacy()).unwrap()
}
fn raw(path: &Path, version: u64, p: &impl serde::Serialize) {
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version": version, "project": p})).unwrap(),
    )
    .unwrap();
}

#[test]
fn schema_two_roundtrip_preserves_canonical_model_and_portable_paths() {
    let s = Scratch::new();
    fs::create_dir(s.path("media")).unwrap();
    fs::write(s.path("media/雪.mp4"), b"source").unwrap();
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "media\\雪.mp4".into();
    p.notes = "roundtrip notes".into();
    p.markers.push(timeline::Marker {
        at: domain::Frame(12),
        label: "雪".into(),
    });
    let file = s.path("project.json");
    document_io::save_new(&file, &p).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 2);
    let (loaded, missing) = document_io::load(&file).unwrap();
    assert_eq!(loaded, p);
    assert!(missing.is_empty());
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 2);
}

#[test]
fn detached_audio_roundtrips_as_schema_three() {
    let s = Scratch::new();
    let mut p = project();
    p.assets.values_mut().next().unwrap().audio = Some(timeline::AudioInfo {
        stream_index: 1,
        codec: "aac".into(),
        sample_rate: 48000,
        channels: 2,
        time_base: domain::Rate::new(1, 48000).unwrap(),
        start_pts: 0,
    });
    let detached = timeline::apply(
        &p,
        timeline::Edit::DetachAudio {
            clip: p.tracks[0].clips[0].id.clone(),
            track_id: "detached-track".into(),
            audio_id: "detached-clip".into(),
        },
    )
    .unwrap();
    let file = s.path("detached.json");
    document_io::save_new(&file, &detached).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 3);
    assert_eq!(document_io::load(&file).unwrap().0, detached);
}

#[test]
fn raw_schema_one_migrates_without_rewriting_original() {
    let s = Scratch::new();
    let file = s.path("legacy.json");
    let old = legacy();
    raw(&file, 1, &old);
    let before = fs::read(&file).unwrap();
    let (loaded, missing) = document_io::load(&file).unwrap();
    assert_eq!(loaded, timeline::Project::from_legacy(&old).unwrap());
    assert_eq!(missing.len(), 1);
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn unknown_version_is_rejected_before_payload_even_without_project() {
    let s = Scratch::new();
    for found in [0, 4, u64::MAX] {
        let file = s.path("future.json");
        fs::write(
            &file,
            format!("{{\"schema_version\":{found},\"future_payload\":null}}"),
        )
        .unwrap();
        assert!(
            matches!(document_io::load(&file), Err(DocumentError::UnsupportedVersion { found: actual, supported: 3 }) if actual == found)
        );
    }
}

#[test]
fn missing_media_reports_both_paths_without_substitution() {
    let s = Scratch::new();
    let p = project();
    let file = s.path("missing.json");
    document_io::save_new(&file, &p).unwrap();
    let (loaded, missing) = document_io::load(&file).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].stored_path, PathBuf::from("media/雪.mp4"));
    assert_eq!(missing[0].resolved_path, s.path("media/雪.mp4"));
}

#[test]
fn backslash_missing_media_is_resolved_without_changing_stored_path() {
    let s = Scratch::new();
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "media\\missing.mp4".into();
    let file = s.path("portable-missing.json");
    document_io::save_new(&file, &p).unwrap();
    let (actual, missing) = document_io::load(&file).unwrap();
    assert_eq!(actual, p);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].stored_path, PathBuf::from("media\\missing.mp4"));
    assert_eq!(missing[0].resolved_path, s.path("media/missing.mp4"));
}

#[test]
fn traversal_embedded_drives_and_ads_are_rejected_before_publication() {
    let s = Scratch::new();
    for bad in [
        "../outside",
        "media\\..\\outside",
        "C:\\outside",
        "/outside",
        "\\\\host\\share",
        "media/C:outside",
        "media\\D:outside",
        "media/clip.mp4:stream",
        "https://host/file",
    ] {
        let mut p = project();
        p.assets.values_mut().next().unwrap().path = bad.into();
        let file = s.path("bad.json");
        raw(&file, 2, &p);
        assert!(document_io::load(&file).is_err(), "load {bad}");
        let output = s.path("not-created.json");
        assert!(document_io::save_new(&output, &p).is_err(), "save {bad}");
        assert!(!output.exists());
    }
}

#[test]
fn existing_destination_and_source_media_are_never_overwritten() {
    let s = Scratch::new();
    fs::create_dir(s.path("media")).unwrap();
    let source = s.path("media/雪.mp4");
    fs::write(&source, b"precious source\0").unwrap();
    assert!(document_io::save_new(&source, &project()).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"precious source\0");
    let file = s.path("existing.json");
    fs::write(&file, b"original").unwrap();
    assert!(document_io::save_new(&file, &project()).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"original");
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 2, "staging cleaned");
}

#[test]
fn missing_source_cannot_be_created_as_the_document() {
    let s = Scratch::new();
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "missing-source.json".into();
    let file = s.path("missing-source.json");
    assert!(matches!(
        document_io::save_new(&file, &p),
        Err(DocumentError::SourceDestination { .. })
    ));
    assert!(!file.exists());
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 0);
}

#[cfg(windows)]
#[test]
fn missing_source_case_alias_is_refused_before_any_file_or_stage() {
    for (stored, destination) in [
        ("Missing.json", "missing.json"),
        ("MISSING.JSON", "missing.json"),
        ("Édit.json", "édit.json"),
    ] {
        let s = Scratch::new();
        let mut p = project();
        p.assets.values_mut().next().unwrap().path = stored.into();
        let file = s.path(destination);
        assert!(
            matches!(
                document_io::save_new(&file, &p),
                Err(DocumentError::SourceDestination { .. })
            ),
            "stored={stored:?} destination={destination:?}"
        );
        assert!(!file.exists());
        assert!(!s.path(stored).exists());
        assert_eq!(
            fs::read_dir(&s.0).unwrap().count(),
            0,
            "no output or staging artifact"
        );
        assert_eq!(
            p.assets.values().next().unwrap().path,
            PathBuf::from(stored)
        );
    }
}

#[test]
fn existing_hard_link_to_source_keeps_both_files_unchanged() {
    let s = Scratch::new();
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "source.json".into();
    let source = s.path("source.json");
    let destination = s.path("linked.json");
    fs::write(&source, b"precious media").unwrap();
    fs::hard_link(&source, &destination).unwrap();
    assert!(document_io::save_new(&destination, &p).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"precious media");
    assert_eq!(fs::read(&destination).unwrap(), b"precious media");
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 2);
}

#[test]
fn invalid_model_is_rejected_on_load_and_save() {
    let s = Scratch::new();
    let mut p = project();
    p.profile.width = 1;
    assert!(document_io::save_new(&s.path("new.json"), &p).is_err());
    assert!(!s.path("new.json").exists());
    raw(&s.path("bad.json"), 2, &p);
    assert!(document_io::load(&s.path("bad.json")).is_err());
}

#[test]
fn rebase_only_allows_descendants_preserves_missing_and_input() {
    let s = Scratch::new();
    let old = s.path("old");
    fs::create_dir(&old).unwrap();
    let p = project();
    let rebased = document_io::rebase(&p, &old, &s.0).unwrap();
    assert_eq!(
        rebased.assets.values().next().unwrap().path,
        PathBuf::from("old/media/雪.mp4")
    );
    assert_eq!(p, project());
    let file = s.path("rebased.json");
    document_io::save_new(&file, &rebased).unwrap();
    assert_eq!(document_io::load(&file).unwrap().1.len(), 1);
    let sibling = s.path("sibling");
    fs::create_dir(&sibling).unwrap();
    assert!(document_io::rebase(&p, &old, &sibling).is_err());
}

#[test]
fn symlink_escape_including_missing_descendant_is_refused() {
    let s = Scratch::new();
    let base = s.path("base");
    let outside = s.path("outside");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&outside).unwrap();
    let link = base.join("media");
    #[cfg(windows)]
    let result = std::os::windows::fs::symlink_dir(&outside, &link);
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(&outside, &link);
    if let Err(error) = result {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            return;
        }
        panic!("symlink fixture: {error}");
    }
    let file = base.join("bad.json");
    raw(&file, 2, &project());
    assert!(matches!(
        document_io::load(&file),
        Err(DocumentError::PathEscape { .. })
    ));
    assert!(matches!(
        document_io::save_new(&base.join("new.json"), &project()),
        Err(DocumentError::PathEscape { .. })
    ));
    assert!(matches!(
        document_io::rebase(&project(), &base, &s.0),
        Err(DocumentError::PathEscape { .. })
    ));
}
