use shotcut::{document_io, domain, timeline::*};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/source-range-document-tests");
        fs::create_dir_all(&root).unwrap();
        let dir = root.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn id() -> AssetId {
    AssetId::new("source").unwrap()
}
fn project() -> Project {
    let mut p = Project::default();
    p.assets.insert(
        id(),
        Asset {
            path: "source.mp4".into(),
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
    p
}
fn fractional() -> SourceRange {
    SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(91, 2).unwrap(),
    }
}

#[test]
fn old_schema_two_defaults_full_and_empty_map_is_omitted() {
    let dir = Scratch::new();
    let p = project();
    let raw = serde_json::to_value(&p).unwrap();
    assert!(raw.get("source_ranges").is_none());
    let path = dir.0.join("old-two.json");
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({ "schema_version": 2, "project": raw })).unwrap(),
    )
    .unwrap();
    let (loaded, missing) = document_io::load(&path).unwrap();
    assert_eq!(loaded, p);
    assert!(loaded.source_ranges.is_empty());
    assert_eq!(
        loaded.source_range(&id()).unwrap().out_frame,
        SourceFrame::integer(300)
    );
    assert_eq!(missing.len(), 1);
}
#[test]
fn schema_one_migrates_to_absent_full_ranges_without_rewriting_original() {
    let dir = Scratch::new();
    let mut old = domain::Project::default();
    old.assets.insert(
        id(),
        domain::MediaAsset {
            path: "source.mp4".into(),
            info: domain::MediaInfo {
                duration: Frame(240),
                video: project().assets[&id()].video.clone().unwrap(),
                audio: None,
            },
        },
    );
    let path = dir.0.join("old-one.json");
    let bytes =
        serde_json::to_vec(&serde_json::json!({ "schema_version": 1, "project": old })).unwrap();
    fs::write(&path, &bytes).unwrap();
    let (loaded, _) = document_io::load(&path).unwrap();
    assert!(loaded.source_ranges.is_empty());
    assert_eq!(
        loaded.source_range(&id()).unwrap().in_frame,
        SourceFrame::integer(0)
    );
    assert_eq!(
        loaded.source_range(&id()).unwrap().out_frame,
        SourceFrame::integer(300)
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}
#[test]
fn schema_two_fractional_roundtrip_repeated_save_and_rebase_are_exact() {
    let dir = Scratch::new();
    let base = dir.0.join("old");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("source.mp4"), b"immutable source").unwrap();
    let p = apply(
        &project(),
        Edit::SetSourceRange {
            asset_id: id(),
            range: Some(fractional()),
        },
    )
    .unwrap();
    let first = base.join("first.json");
    document_io::save_new(&first, &p).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&fs::read(&first).unwrap()).unwrap();
    assert_eq!(raw["schema_version"], 2);
    assert_eq!(
        raw["project"]["source_ranges"]["source"]["in_frame"],
        serde_json::json!({"num":1,"den":2})
    );
    let (loaded, missing) = document_io::load(&first).unwrap();
    assert_eq!(loaded, p);
    assert!(missing.is_empty());
    let rebased = document_io::rebase(&loaded, &base, &dir.0).unwrap();
    assert_eq!(rebased.source_ranges, p.source_ranges);
    assert_eq!(rebased.assets[&id()].path, PathBuf::from("old/source.mp4"));
    let mut expected = p.clone();
    expected.assets.get_mut(&id()).unwrap().path = "old/source.mp4".into();
    assert_eq!(rebased, expected);
    let second = dir.0.join("second.json");
    document_io::save_new(&second, &rebased).unwrap();
    assert_eq!(document_io::load(&second).unwrap().0, rebased);
    assert_eq!(
        fs::read(base.join("source.mp4")).unwrap(),
        b"immutable source"
    );
    assert!(document_io::save_new(&second, &rebased).is_err());
    assert_eq!(p.source_range(&id()).unwrap(), fractional());
}
#[test]
fn invalid_serialized_ranges_are_rejected_at_document_boundaries() {
    let dir = Scratch::new();
    for (key, range) in [
        (
            "unknown",
            serde_json::json!({"in_frame":{"num":0,"den":1},"out_frame":{"num":1,"den":1}}),
        ),
        (
            "source",
            serde_json::json!({"in_frame":{"num":0,"den":2},"out_frame":{"num":1,"den":1}}),
        ),
        (
            "source",
            serde_json::json!({"in_frame":{"num":0,"den":1},"out_frame":{"num":301,"den":1}}),
        ),
    ] {
        let mut raw = serde_json::to_value(project()).unwrap();
        raw["source_ranges"] = serde_json::json!({key: range});
        let path = dir.0.join("invalid.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"schema_version":2,"project":raw})).unwrap(),
        )
        .unwrap();
        assert!(document_io::load(&path).is_err());
    }
    let mut invalid = project();
    invalid.source_ranges.insert(
        id(),
        SourceRange {
            in_frame: SourceFrame::integer(1),
            out_frame: SourceFrame::integer(1),
        },
    );
    let path = dir.0.join("must-not-publish.json");
    assert!(document_io::save_new(&path, &invalid).is_err());
    assert!(!path.exists());
}
