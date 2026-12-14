//! Public canonical-document coverage; no private controller seams.
use shotcut::{
    document_io, domain,
    timeline::{self, *},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam/markers");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "integration-document-fixture-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create owned document fixture: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn legacy() -> domain::Project {
    let mut old = domain::Project::default();
    let id = AssetId::new("source-雪").unwrap();
    old.assets.insert(
        id.clone(),
        domain::MediaAsset {
            path: "media/雪.mp4".into(),
            info: domain::MediaInfo {
                duration: Frame(300),
                video: VideoInfo {
                    stream_index: 0,
                    width: 1280,
                    height: 720,
                    frame_rate: old.profile.frame_rate,
                    time_base: Rate::new(1, 90000).unwrap(),
                    start_pts: 0,
                },
                audio: None,
            },
        },
    );
    old.track.clips.push(domain::Clip {
        asset_id: id,
        in_frame: Frame(10),
        out_frame: Frame(90),
    });
    old
}
fn canonical() -> Project {
    let mut p = Project::from_legacy(&legacy()).unwrap();
    p.notes = "Unrelated notes\n雪 / café / literal \\n".into();
    p.subtitle_tracks.push(SubtitleTrack {
        id: "captions".into(),
        name: "字幕".into(),
        hidden: false,
        locked: false,
        cues: vec![SubtitleCue {
            id: "cue-雪".into(),
            start: Frame(3),
            end: Frame(110),
            text: "字幕\nsecond line 😀".into(),
            style: TextStyle::default(),
        }],
    });
    // Compatibility data: intentionally unsorted, coincident, blank and beyond end.
    p.markers = vec![
        Marker {
            at: Frame(900),
            label: "beyond end 雪".into(),
        },
        Marker {
            at: Frame(12),
            label: "".into(),
        },
        Marker {
            at: Frame(12),
            label: "duplicate 😀".into(),
        },
        Marker {
            at: Frame(4),
            label: "remove me".into(),
        },
        Marker {
            at: Frame(2),
            label: "更新 café".into(),
        },
    ];
    timeline::validate(&p).unwrap();
    p
}
fn raw(path: &Path, schema: u64, project: &impl serde::Serialize) {
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version": schema, "project": project}))
            .unwrap(),
    )
    .unwrap();
}
fn source(f: &Fixture) {
    fs::create_dir(f.path("media")).unwrap();
    fs::write(f.path("media/雪.mp4"), b"unrelated media sentinel\0").unwrap();
}

#[test]
fn marker_schema_compatibility_roundtrip_after_update_and_remove_preserves_canonical_data() {
    let f = Fixture::new();
    source(&f);
    let original = canonical();
    assert_eq!(
        original.duration().unwrap(),
        Frame(110),
        "marker cannot extend subtitle/clip duration"
    );
    let replacement = Marker {
        at: Frame(1),
        label: "edited \\ =;# 雪 😀".into(),
    };
    let updated = timeline::apply(
        &original,
        Edit::UpdateMarker {
            index: 4,
            replacement: replacement.clone(),
        },
    )
    .unwrap();
    assert_eq!(&updated.markers[..4], &original.markers[..4]);
    assert_eq!(updated.markers[4], replacement);
    let edited = timeline::apply(&updated, Edit::RemoveMarker { index: 3 }).unwrap();
    assert_eq!(
        edited.markers,
        vec![
            original.markers[0].clone(),
            original.markers[1].clone(),
            original.markers[2].clone(),
            replacement
        ]
    );
    assert_eq!(original, canonical(), "public edits do not mutate caller");
    assert_eq!(edited.assets, original.assets);
    assert_eq!(edited.tracks, original.tracks);
    assert_eq!(edited.subtitle_tracks, original.subtitle_tracks);
    assert_eq!(edited.notes, original.notes);
    assert_eq!(edited.duration().unwrap(), Frame(110));

    // Save/load both before and after edit: permissive domain data is not normalized.
    for (name, p) in [("before.json", &original), ("after.json", &edited)] {
        let path = f.path(name);
        document_io::save_new(&path, p).unwrap();
        let bytes = fs::read(&path).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["schema_version"], 2);
        assert_eq!(
            json["project"]["markers"],
            serde_json::to_value(&p.markers).unwrap()
        );
        for marker in json["project"]["markers"].as_array().unwrap() {
            assert!(
                marker.get("id").is_none(),
                "no persisted marker identity added"
            );
        }
        let (loaded, missing) = document_io::load(&path).unwrap();
        assert_eq!(&loaded, p, "entire canonical model roundtrips");
        assert!(missing.is_empty());
        assert_eq!(fs::read(&path).unwrap(), bytes, "load is read-only");
    }
    assert_eq!(
        fs::read(f.path("media/雪.mp4")).unwrap(),
        b"unrelated media sentinel\0"
    );
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 3, "no staging debris");
}

#[test]
fn marker_schema_compatibility_absent_markers_defaults_empty_without_losing_unrelated_fields() {
    let f = Fixture::new();
    source(&f);
    let mut expected = canonical();
    expected.markers.clear();
    let mut project = serde_json::to_value(&expected).unwrap();
    project.as_object_mut().unwrap().remove("markers");
    let path = f.path("old-schema-two.json");
    raw(&path, 2, &project);
    let before = fs::read(&path).unwrap();
    let (loaded, missing) = document_io::load(&path).unwrap();
    assert!(loaded.markers.is_empty());
    assert_eq!(loaded, expected);
    assert!(missing.is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
    let saved = f.path("resaved.json");
    document_io::save_new(&saved, &loaded).unwrap();
    assert_eq!(document_io::load(&saved).unwrap().0, expected);
}

#[test]
fn marker_schema_compatibility_schema_one_migrates_empty_markers_and_preserves_original_document() {
    let f = Fixture::new();
    source(&f);
    let old = legacy();
    let path = f.path("schema-one.json");
    raw(&path, 1, &old);
    let before = fs::read(&path).unwrap();
    let (loaded, missing) = document_io::load(&path).unwrap();
    let expected = Project::from_legacy(&old).unwrap();
    assert_eq!(loaded, expected);
    assert!(loaded.markers.is_empty());
    assert!(!loaded.assets.is_empty());
    assert_eq!(loaded.tracks[0].clips.len(), 1);
    assert!(missing.is_empty());
    assert_eq!(
        fs::read(&path).unwrap(),
        before,
        "migration never rewrites schema one"
    );
    let migrated = f.path("schema-two.json");
    document_io::save_new(&migrated, &loaded).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&migrated).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 2);
    assert_eq!(document_io::load(&migrated).unwrap().0, expected);
}
