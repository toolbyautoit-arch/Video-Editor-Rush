use shotcut::{
    document_io::{self, DocumentError},
    domain,
    media::Toolchain,
    render,
    timeline::*,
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
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/media-bins-document-tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn id(s: &str) -> AssetId {
    AssetId::new(s).unwrap()
}
fn bin(id: &str, name: &str) -> MediaBin {
    MediaBin {
        id: id.into(),
        name: name.into(),
    }
}
fn range() -> SourceRange {
    SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(92, 2).unwrap(),
    }
}
fn project() -> Project {
    let mut p = Project::default();
    let asset = Asset {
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
    };
    p.assets.insert(id("source"), asset.clone());
    p.assets.insert(
        id("unused"),
        Asset {
            path: "missing.mp4".into(),
            ..asset
        },
    );
    p.source_ranges.insert(id("source"), range());
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id("source"),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(60),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(60)),
    });
    p
}
fn named() -> Project {
    let mut p = project();
    p.media_bins = vec![
        bin("z", "News"),
        bin("a", "news"),
        bin("empty", "世界 \"quoted\" \\ label"),
        bin("composed", "é"),
        bin("decomposed", "e\u{301}"),
        bin("all", "All"),
        bin("unfiled", "Unfiled"),
    ];
    p.asset_bins.insert(id("source"), "z".into());
    p
}
fn raw(path: &Path, version: u32, p: &impl serde::Serialize) {
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version":version,"project":p})).unwrap(),
    )
    .unwrap();
}
fn entries(path: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    paths
}

#[test]
fn old_v2_defaults_unfiled_and_omits_empty_bins() {
    let d = Scratch::new();
    let p = project();
    let mut value = serde_json::to_value(&p).unwrap();
    value.as_object_mut().unwrap().remove("media_bins");
    value.as_object_mut().unwrap().remove("asset_bins");
    let path = d.0.join("old.json");
    raw(&path, 2, &value);
    let before = fs::read(&path).unwrap();
    let (loaded, missing) = document_io::load(&path).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(missing.len(), 2);
    assert!(loaded.media_bins.is_empty() && loaded.asset_bins.is_empty());
    for asset in loaded.assets.keys() {
        assert_eq!(loaded.asset_bin(asset).unwrap(), None);
    }
    let saved = d.0.join("new.json");
    document_io::save_new(&saved, &loaded).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&fs::read(saved).unwrap()).unwrap();
    assert_eq!(value["schema_version"], 2);
    assert!(value["project"].get("media_bins").is_none());
    assert!(value["project"].get("asset_bins").is_none());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn v1_migration_defaults_unfiled_without_rewrite() {
    let d = Scratch::new();
    let mut old = domain::Project::default();
    old.assets.insert(
        id("legacy"),
        domain::MediaAsset {
            path: "source.mp4".into(),
            info: domain::MediaInfo {
                duration: Frame(240),
                video: project().assets[&id("source")].video.clone().unwrap(),
                audio: None,
            },
        },
    );
    old.track.clips.push(domain::Clip {
        asset_id: id("legacy"),
        in_frame: Frame(3),
        out_frame: Frame(99),
    });
    let path = d.0.join("legacy.json");
    raw(&path, 1, &old);
    let before = fs::read(&path).unwrap();
    let (p, _) = document_io::load(&path).unwrap();
    assert_eq!(p, Project::from_legacy(&old).unwrap());
    assert!(p.media_bins.is_empty() && p.asset_bins.is_empty());
    assert_eq!(p.asset_bin(&id("legacy")).unwrap(), None);
    assert_eq!(fs::read(path).unwrap(), before);
    let saved = d.0.join("v2.json");
    document_io::save_new(&saved, &p).unwrap();
    assert_eq!(document_io::load(&saved).unwrap().0, p);
    let value: serde_json::Value = serde_json::from_slice(&fs::read(saved).unwrap()).unwrap();
    assert_eq!(value["schema_version"], 2);
    assert!(value["project"].get("media_bins").is_none());
    assert!(value["project"].get("asset_bins").is_none());
}

#[test]
fn named_bins_roundtrip_is_exact_and_stable() {
    let d = Scratch::new();
    let mut p = named();
    p.notes = "notes 世界".into();
    p.markers.push(Marker {
        at: Frame(7),
        label: "marker".into(),
    });
    let mut second = p.tracks[0].clips[0].clone();
    second.id = "clip2".into();
    second.start = Frame(50);
    p.tracks[0].clips.push(second);
    p.transitions.push(Transition {
        id: "edge".into(),
        left_clip: "clip".into(),
        right_clip: "clip2".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    });
    let mut subtitles = SubtitleTrack::new("sub", "Captions");
    subtitles.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(1),
        end: Frame(12),
        text: "Hello 世界".into(),
        style: TextStyle::default(),
    });
    p.subtitle_tracks.push(subtitles);
    p.tracks[0].clips[0].effects.grayscale = true;
    validate(&p).unwrap();
    let first = d.0.join("first.json");
    let second = d.0.join("second.json");
    document_io::save_new(&first, &p).unwrap();
    let (loaded, _) = document_io::load(&first).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(loaded.source_range(&id("source")).unwrap(), range());
    assert_eq!(loaded.asset_bin(&id("unused")).unwrap(), None);
    document_io::save_new(&second, &loaded).unwrap();
    assert_eq!(fs::read(first).unwrap(), fs::read(second).unwrap());
}

#[test]
fn malformed_bins_rejected_before_publication() {
    let d = Scratch::new();
    fs::write(d.0.join("source.mp4"), b"untouched").unwrap();
    let path = d.0.join("invalid.json");
    for (field, value) in [
        ("media_bins", serde_json::json!(null)),
        ("media_bins", serde_json::json!({})),
        ("media_bins", serde_json::json!([null])),
        ("media_bins", serde_json::json!([{"id":"x"}])),
        ("media_bins", serde_json::json!([{"name":"x"}])),
        ("media_bins", serde_json::json!([{"id":3,"name":"x"}])),
        ("media_bins", serde_json::json!([{"id":"x","name":false}])),
        ("asset_bins", serde_json::json!(null)),
        ("asset_bins", serde_json::json!([])),
        ("asset_bins", serde_json::json!({"source":["a","b"]})),
    ] {
        let mut p = serde_json::to_value(project()).unwrap();
        p[field] = value;
        raw(&path, 2, &p);
        let before = fs::read(&path).unwrap();
        assert!(
            matches!(document_io::load(&path), Err(DocumentError::Json(_))),
            "field {field}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    let mut invalid = Vec::new();
    for name in [
        "",
        " ",
        " raw",
        "raw ",
        "a\nb",
        "a\u{7f}b",
        &"界".repeat(129),
    ] {
        let mut p = named();
        p.media_bins[0].name = name.into();
        invalid.push(p);
    }
    for bad_id in ["", " ", &"界".repeat(129)] {
        let mut p = named();
        p.media_bins[0].id = bad_id.into();
        p.asset_bins.clear();
        invalid.push(p);
    }
    let mut p = named();
    p.media_bins.push(bin("z", "other"));
    invalid.push(p);
    let mut p = named();
    p.media_bins.push(bin("other", "News"));
    invalid.push(p);
    let mut p = named();
    p.asset_bins.insert(id("unknown"), "z".into());
    invalid.push(p);
    let mut p = named();
    p.asset_bins.insert(id("source"), "unknown".into());
    assert!(matches!(
        p.asset_bin(&id("source")),
        Err(Error::NotFound(_))
    ));
    invalid.push(p);
    let mut p = project();
    p.media_bins = (0..129)
        .map(|i| bin(&format!("b{i}"), &format!("n{i}")))
        .collect();
    invalid.push(p);
    for p in invalid {
        assert!(validate(&p).is_err());
        raw(&path, 2, &p);
        let before = fs::read(&path).unwrap();
        let listing = entries(&d.0);
        assert!(matches!(
            document_io::load(&path),
            Err(DocumentError::InvalidProject(_))
        ));
        let out = d.0.join("must-not-publish.json");
        assert!(matches!(
            document_io::save_new(&out, &p),
            Err(DocumentError::InvalidProject(_))
        ));
        assert!(matches!(
            document_io::rebase(&p, &d.0, &d.0),
            Err(DocumentError::InvalidProject(_))
        ));
        assert!(!out.exists());
        assert_eq!(entries(&d.0), listing);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read(d.0.join("source.mp4")).unwrap(), b"untouched");
    }
}

#[test]
fn bin_count_and_unicode_length_boundaries_and_error_families() {
    let mut p = project();
    p.media_bins = (0..128)
        .map(|i| bin(&format!("b{i}"), &format!("n{i}")))
        .collect();
    p.media_bins[0] = bin(&"界".repeat(128), &"名".repeat(128));
    // IDs are per-kind: a bin may share an asset/track ID and IDs are not trimmed.
    p.media_bins[1].id = "source".into();
    p.media_bins[2].id = " track-1 ".into();
    validate(&p).unwrap();
    p.media_bins.push(bin("overflow", "overflow"));
    assert!(matches!(validate(&p), Err(Error::Limit(_))));
    let mut p = named();
    p.media_bins[0].name = "界".repeat(129);
    assert!(matches!(validate(&p), Err(Error::Limit(_))));
    let mut p = named();
    p.media_bins.push(bin("duplicate", "News"));
    assert!(matches!(validate(&p), Err(Error::Invalid(_))));
    assert!(matches!(
        p.asset_bin(&id("unknown")),
        Err(Error::NotFound(_))
    ));
    let mut p = named();
    p.asset_bins.clear();
    let asset = p.assets[&id("source")].clone();
    p.assets.clear();
    p.tracks[0].clips.clear();
    p.source_ranges.clear();
    for i in 0..4096 {
        let a = id(&format!("a{i}"));
        p.assets.insert(a.clone(), asset.clone());
        p.asset_bins.insert(a, "z".into());
    }
    validate(&p).unwrap();
    let d = Scratch::new();
    let path = d.0.join("limit.json");
    document_io::save_new(&path, &p).unwrap();
    assert_eq!(document_io::load(&path).unwrap().0, p);
    p.asset_bins.insert(id("a4096"), "z".into());
    assert!(matches!(validate(&p), Err(Error::Limit(_))));
    let out = d.0.join("over.json");
    assert!(document_io::save_new(&out, &p).is_err());
    assert!(!out.exists());
}

#[test]
fn rebase_preserves_bin_metadata_and_only_changes_paths() {
    let d = Scratch::new();
    let child = d.0.join("child");
    let sibling = d.0.join("sibling");
    fs::create_dir(&child).unwrap();
    fs::create_dir(&sibling).unwrap();
    fs::write(child.join("source.mp4"), b"media").unwrap();
    let mut p = named();
    p.asset_bins.insert(id("unused"), "a".into());
    let before = p.clone();
    let rebased = document_io::rebase(&p, &child, &d.0).unwrap();
    let mut expected = p.clone();
    for a in expected.assets.values_mut() {
        a.path = Path::new("child").join(&a.path);
    }
    assert_eq!(rebased, expected);
    assert_eq!(p, before);
    assert!(document_io::rebase(&p, &child, &sibling).is_err());
    assert_eq!(p, before);
    let out = d.0.join("rebased.json");
    document_io::save_new(&out, &rebased).unwrap();
    let (loaded, missing) = document_io::load(&out).unwrap();
    assert_eq!(loaded, expected);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].stored_path, PathBuf::from("child/missing.mp4"));
    assert_eq!(fs::read(child.join("source.mp4")).unwrap(), b"media");
}

#[test]
fn bin_document_io_never_changes_media() {
    let d = Scratch::new();
    let media = d.0.join("source.mp4");
    fs::write(&media, b"source bytes\0\xff").unwrap();
    let bytes = fs::read(&media).unwrap();
    let len = fs::metadata(&media).unwrap().len();
    let mut p = project();
    let original = p.clone();
    for edit in [
        Edit::AddMediaBin {
            bin: bin("one", " one "),
        },
        Edit::AddMediaBin {
            bin: bin("two", "two"),
        },
        Edit::RenameMediaBin {
            bin: "one".into(),
            name: "renamed".into(),
        },
        Edit::SetAssetBin {
            asset_id: id("source"),
            bin: Some("one".into()),
        },
        Edit::SetAssetBin {
            asset_id: id("source"),
            bin: Some("two".into()),
        },
        Edit::SetAssetBin {
            asset_id: id("source"),
            bin: None,
        },
        Edit::SetAssetBin {
            asset_id: id("source"),
            bin: Some("one".into()),
        },
        Edit::RemoveMediaBin { bin: "one".into() },
    ] {
        p = apply(&p, edit).unwrap();
        assert_eq!(p.assets, original.assets);
        assert_eq!(p.tracks, original.tracks);
        assert_eq!(p.source_ranges, original.source_ranges);
        assert_eq!(fs::read(&media).unwrap(), bytes);
        assert_eq!(fs::metadata(&media).unwrap().len(), len);
        assert!(!d.0.join("missing.mp4").exists());
    }
    assert_eq!(p.asset_bin(&id("source")).unwrap(), None);
    let out = d.0.join("new.json");
    document_io::save_new(&out, &p).unwrap();
    let saved = fs::read(&out).unwrap();
    assert_eq!(document_io::load(&out).unwrap().0, p);
    assert_eq!(document_io::rebase(&p, &d.0, &d.0).unwrap(), p);
    let listing = entries(&d.0);
    for dest in [&out, &media, &d.0.join("missing.mp4")] {
        assert!(document_io::save_new(dest, &p).is_err());
    }
    assert_eq!(entries(&d.0), listing);
    assert_eq!(fs::read(out).unwrap(), saved);
    assert_eq!(fs::read(media).unwrap(), bytes);
}

#[test]
fn bin_metadata_is_render_ancillary_but_snapshot_retained() {
    let d = Scratch::new();
    fs::write(d.0.join("source.mp4"), b"regular placeholder, not decoded").unwrap();
    let p = project();
    let mut q = named();
    q.media_bins[0].name = "../inert/path.mp4".into();
    q.asset_bins.insert(id("unused"), "a".into());
    let baseline = render::timeline::compile(&p, &d.0).unwrap();
    let plan = render::timeline::compile(&q, &d.0).unwrap();
    assert_eq!(baseline.project(), &p);
    assert_eq!(plan.project(), &q);
    assert_eq!(baseline.inputs(), plan.inputs());
    assert_eq!(plan.inputs().len(), 1);
    assert_eq!(baseline.input_args(), plan.input_args());
    assert_eq!(baseline.filtergraph(), plan.filtergraph());
    assert_eq!(baseline.total_frames(), plan.total_frames());
    let tools = Toolchain {
        ffmpeg: "unused-ffmpeg".into(),
        ffprobe: "unused-ffprobe".into(),
    };
    assert_eq!(
        baseline.video_job(&tools, Frame(0)).unwrap().args,
        plan.video_job(&tools, Frame(0)).unwrap().args
    );
    assert_eq!(
        baseline.audio_job(&tools, Frame(0)).unwrap().args,
        plan.audio_job(&tools, Frame(0)).unwrap().args
    );
    let retained = q.clone();
    q.media_bins.clear();
    assert_eq!(plan.project(), &retained);
    let out = d.0.join("project.json");
    document_io::save_new(&out, &retained).unwrap();
    let (loaded, missing) = document_io::load(&out).unwrap();
    assert_eq!(loaded, retained);
    assert_eq!(missing.len(), 1);
    assert_eq!(loaded.asset_bin(&id("unused")).unwrap().unwrap().id, "a");
    q.asset_bins.insert(id("source"), "dangling".into());
    assert!(render::timeline::compile(&q, &d.0).is_err());
}
