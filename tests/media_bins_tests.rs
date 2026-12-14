use shotcut::{studio::Studio, timeline::*};
use std::collections::BTreeSet;

fn aid(s: &str) -> AssetId {
    AssetId::new(s).unwrap()
}
fn asset() -> Asset {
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
    }
}
fn project() -> Project {
    let mut p = Project::default();
    p.assets.insert(aid("source"), asset());
    p.assets.insert(aid("other"), asset());
    p.source_ranges.insert(
        aid("source"),
        SourceRange {
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(181, 2).unwrap(),
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: aid("source"),
        start: Frame(0),
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(181, 2).unwrap(),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(90)),
    });
    p.notes = "retained".into();
    p.markers.push(Marker {
        at: Frame(1),
        label: "retained".into(),
    });
    validate(&p).unwrap();
    p
}
fn add(p: &Project, id: &str, name: &str) -> Result<Project, Error> {
    apply(
        p,
        Edit::AddMediaBin {
            bin: MediaBin {
                id: id.into(),
                name: name.into(),
            },
        },
    )
}
fn assign(p: &Project, asset: &str, bin: Option<&str>) -> Result<Project, Error> {
    apply(
        p,
        Edit::SetAssetBin {
            asset_id: aid(asset),
            bin: bin.map(str::to_owned),
        },
    )
}
fn studio() -> Studio {
    let mut s = Studio::new(None, ".".into());
    s.project = project();
    s
}

#[test]
fn bins_default_accessors_and_order() {
    let p = project();
    assert!(p.media_bins.is_empty() && p.asset_bins.is_empty());
    assert_eq!(p.asset_bin(&aid("source")), Ok(None));
    assert!(matches!(
        p.asset_bin(&aid("missing")),
        Err(Error::NotFound(_))
    ));
    let p = add(
        &add(&add(&p, "a", "A").unwrap(), "b", "B").unwrap(),
        "c",
        "C",
    )
    .unwrap();
    assert_eq!(p.media_bin("b").unwrap().name, "B");
    assert!(p.media_bin("B").is_none());
    let p = apply(
        &p,
        Edit::RenameMediaBin {
            bin: "b".into(),
            name: "Bee".into(),
        },
    )
    .unwrap();
    let p = apply(&p, Edit::RemoveMediaBin { bin: "a".into() }).unwrap();
    assert_eq!(
        p.media_bins
            .iter()
            .map(|b| b.id.as_str())
            .collect::<Vec<_>>(),
        ["b", "c"]
    );
}

#[test]
fn bin_names_trim_only_on_edits_and_preserve_unicode() {
    let p = add(&project(), "a", "  News  ").unwrap();
    assert_eq!(p.media_bins[0].name, "News");
    assert_eq!(
        apply(
            &p,
            Edit::RenameMediaBin {
                bin: "a".into(),
                name: " \tNews\n".into()
            }
        )
        .unwrap(),
        p
    );
    let p = apply(
        &p,
        Edit::RenameMediaBin {
            bin: "a".into(),
            name: "  Renamed  ".into(),
        },
    )
    .unwrap();
    assert_eq!(p.media_bins[0].name, "Renamed");
    let mut p = apply(
        &p,
        Edit::RenameMediaBin {
            bin: "a".into(),
            name: "News".into(),
        },
    )
    .unwrap();
    for (i, name) in ["news", "é", "e\u{301}", "All", "Unfiled"]
        .iter()
        .enumerate()
    {
        p = add(&p, &format!("n{i}"), name).unwrap();
    }
    let long = "界".repeat(128);
    assert!(add(&p, "long", &format!(" \t{long}\n")).is_ok());
    assert!(matches!(
        add(&p, "long", &"界".repeat(129)),
        Err(Error::Limit(_))
    ));
    for name in ["", " \t\n", "x\ny", "x\0y", " News "] {
        assert!(
            matches!(add(&p, "bad", name), Err(Error::Invalid(_))),
            "{name:?}"
        );
    }
    assert!(matches!(
        apply(
            &p,
            Edit::RenameMediaBin {
                bin: "a".into(),
                name: "news".into()
            }
        ),
        Err(Error::Invalid(_))
    ));
    let mut raw = p.clone();
    raw.media_bins[0].name = " News ".into();
    assert!(matches!(validate(&raw), Err(Error::Invalid(_))));
}

#[test]
fn bin_ids_use_existing_per_kind_policy() {
    let p = project();
    for id in ["", " \t"] {
        assert!(matches!(add(&p, id, "name"), Err(Error::Invalid(_))));
    }
    assert!(add(&p, &"界".repeat(128), "name").is_ok());
    assert!(matches!(
        add(&p, &"界".repeat(129), "name"),
        Err(Error::Limit(_))
    ));
    let mut p = p;
    for (i, id) in ["source", "track-1", "clip", " id ", "id\ncontrol"]
        .iter()
        .enumerate()
    {
        p = add(&p, id, &format!("name{i}")).unwrap();
        assert!(p.media_bin(id).is_some());
    }
    assert!(p.media_bin("id").is_none());
    assert!(matches!(
        add(&p, "source", "different"),
        Err(Error::Invalid(_))
    ));
    let mut raw = p.clone();
    raw.media_bins.push(raw.media_bins[0].clone());
    assert!(matches!(validate(&raw), Err(Error::Invalid(_))));
}

#[test]
fn bin_membership_move_unfile_and_remove_are_metadata_only() {
    let original = project();
    let p = add(&add(&original, "a", "A").unwrap(), "b", "B").unwrap();
    let p = assign(&p, "source", Some("a")).unwrap();
    let p = assign(&p, "source", Some("b")).unwrap();
    assert_eq!(p.asset_bins.len(), 1);
    assert_eq!(p.asset_bin(&aid("source")).unwrap().unwrap().id, "b");
    assert_eq!(assign(&p, "source", Some("b")).unwrap(), p);
    let p = assign(&p, "source", None).unwrap();
    assert!(!p.asset_bins.contains_key(&aid("source")));
    assert_eq!(assign(&p, "source", None).unwrap(), p);
    let p = assign(
        &assign(&p, "source", Some("a")).unwrap(),
        "other",
        Some("a"),
    )
    .unwrap();
    let p = apply(&p, Edit::RemoveMediaBin { bin: "a".into() }).unwrap();
    assert!(p.asset_bins.is_empty());
    let mut expected = original;
    expected.media_bins = vec![MediaBin {
        id: "b".into(),
        name: "B".into(),
    }];
    assert_eq!(p, expected);
    for e in [
        Edit::RemoveMediaBin {
            bin: "absent".into(),
        },
        Edit::RenameMediaBin {
            bin: "absent".into(),
            name: "X".into(),
        },
        Edit::SetAssetBin {
            asset_id: aid("absent"),
            bin: None,
        },
        Edit::SetAssetBin {
            asset_id: aid("source"),
            bin: Some("absent".into()),
        },
    ] {
        assert!(matches!(apply(&p, e), Err(Error::NotFound(_))));
    }
    let mut raw = p.clone();
    raw.asset_bins.insert(aid("source"), "absent".into());
    assert!(matches!(
        raw.asset_bin(&aid("source")),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(validate(&raw), Err(Error::NotFound(_))));
    raw.asset_bins.clear();
    raw.asset_bins.insert(aid("absent"), "b".into());
    assert!(matches!(validate(&raw), Err(Error::NotFound(_))));
}

#[test]
fn bin_limits_and_batches_are_atomic() {
    let mut p = project();
    p.media_bins = (0..128)
        .map(|i| MediaBin {
            id: format!("b{i}"),
            name: format!("Bin {i}"),
        })
        .collect();
    validate(&p).unwrap();
    assert!(matches!(
        add(&p, "overflow", "Overflow"),
        Err(Error::Limit(_))
    ));
    let a = asset();
    p.assets.clear();
    p.source_ranges.clear();
    p.tracks[0].clips.clear();
    for i in 0..4096 {
        let id = aid(&format!("asset{i}"));
        p.assets.insert(id.clone(), a.clone());
        p.asset_bins.insert(id, "b0".into());
    }
    validate(&p).unwrap();
    // Exactly 4096 assets: the 4097th map key cannot trip the existing asset-count limit.
    p.asset_bins.insert(aid("missing-4097"), "b0".into());
    assert!(matches!(validate(&p), Err(Error::Limit(_))));
    let p = project();
    let bytes = serde_json::to_vec(&p).unwrap();
    let good = Edit::AddMediaBin {
        bin: MediaBin {
            id: "a".into(),
            name: "A".into(),
        },
    };
    let set = Edit::SetAssetBin {
        asset_id: aid("source"),
        bin: Some("a".into()),
    };
    assert_eq!(
        apply(&p, Edit::Batch(vec![good.clone(), set]))
            .unwrap()
            .asset_bins
            .len(),
        1
    );
    assert!(
        apply(
            &p,
            Edit::Batch(vec![
                good.clone(),
                Edit::RemoveMediaBin {
                    bin: "absent".into()
                }
            ])
        )
        .is_err()
    );
    assert_eq!(serde_json::to_vec(&p).unwrap(), bytes);
    // Invalid intermediate state cannot be repaired by a later member.
    assert!(
        apply(
            &p,
            Edit::Batch(vec![
                good.clone(),
                good,
                Edit::RemoveMediaBin { bin: "a".into() }
            ])
        )
        .is_err()
    );
    let noop = Edit::SetNotes {
        notes: p.notes.clone(),
    };
    assert!(apply(&p, Edit::Batch(vec![noop.clone(); 256])).is_ok());
    assert!(matches!(
        apply(&p, Edit::Batch(vec![noop.clone(); 257])),
        Err(Error::Limit(_))
    ));
    let mut deep = noop;
    for _ in 0..8 {
        deep = Edit::Batch(vec![deep]);
    }
    assert!(apply(&p, deep.clone()).is_ok());
    assert!(matches!(
        apply(&p, Edit::Batch(vec![deep])),
        Err(Error::Limit(_))
    ));
}

#[test]
fn bin_wrappers_one_undo_noops_and_save_guard() {
    let mut s = studio();
    s.select(Some(shotcut::studio::Selection {
        track: "track-1".into(),
        clip: "clip".into(),
    }));
    s.playhead = 12;
    let before = s.project.clone();
    let id = s.create_media_bin(" A ".into()).unwrap();
    let created = s.project.clone();
    s.undo();
    assert_eq!(s.project, before);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project, created);
    s.rename_media_bin(id.clone(), "B".into());
    let renamed = s.project.clone();
    s.undo();
    assert_eq!(s.project, created);
    s.redo();
    assert_eq!(s.project, renamed);
    s.set_asset_bin(aid("source"), Some(id.clone()));
    let assigned = s.project.clone();
    s.undo();
    assert_eq!(s.project, renamed);
    s.redo();
    assert_eq!(s.project, assigned);
    s.remove_media_bin(id.clone());
    s.undo();
    assert_eq!(s.project, assigned);
    s.redo();
    assert_eq!(s.project, before);
    s.undo();
    s.edit(Edit::SetNotes {
        notes: "redo branch".into(),
    });
    s.undo();
    let snapshot = s.project.clone();
    let stamp = s.gesture_stamp();
    let dirty = s.dirty;
    let selected = s.selected.clone();
    let extra = s.extra_selection().cloned();
    let track = s.selected_track.clone();
    let playhead = s.playhead;
    s.rename_media_bin(id.clone(), " \tB  ".into());
    s.set_asset_bin(aid("source"), Some(id.clone()));
    s.set_asset_bin(aid("other"), None);
    assert!(s.can_redo());
    assert_eq!(s.project, snapshot);
    assert_eq!(s.gesture_stamp(), stamp);
    assert_eq!(s.dirty, dirty);
    assert!(s.create_media_bin("B".into()).is_none());
    assert!(s.status.starts_with("Error:"));
    s.rename_media_bin("absent".into(), "X".into());
    assert!(s.status.starts_with("Error:"));
    s.remove_media_bin("absent".into());
    assert!(s.status.starts_with("Error:"));
    s.set_asset_bin(aid("absent"), None);
    assert!(s.status.starts_with("Error:"));
    s.saving = true;
    assert!(s.create_media_bin("C".into()).is_none());
    assert!(s.status.starts_with("Error:"));
    s.rename_media_bin(id.clone(), "C".into());
    assert!(s.status.starts_with("Error:"));
    s.remove_media_bin(id);
    assert!(s.status.starts_with("Error:"));
    s.set_asset_bin(aid("source"), None);
    assert!(s.status.starts_with("Error:"));
    assert_eq!(s.project, snapshot);
    assert_eq!(s.gesture_stamp(), stamp);
    assert_eq!(s.dirty, dirty);
    assert!(s.can_redo());
    assert_eq!(s.selected, selected);
    assert_eq!(s.extra_selection(), extra.as_ref());
    assert_eq!(s.selected_track, track);
    assert_eq!(s.playhead, playhead);
}

#[test]
fn bin_allocator_reserves_loaded_and_lifetime_ids() {
    let mut s = studio();
    s.project.media_bins.push(MediaBin {
        id: "studio-bin-1".into(),
        name: "Loaded".into(),
    });
    s.project.assets.insert(aid("studio-bin-2"), asset());
    s.project.tracks[0].id = "studio-bin-3".into();
    s.project.tracks[0].clips[0].id = "studio-bin-4".into();
    let mut ids: BTreeSet<String> = (1..=4).map(|i| format!("studio-bin-{i}")).collect();
    let id = s.create_media_bin("First".into()).unwrap();
    assert!(ids.insert(id));
    s.undo();
    let id = s.create_media_bin("Second".into()).unwrap();
    assert!(ids.insert(id.clone()));
    s.remove_media_bin(id);
    let id = s.create_media_bin("Third".into()).unwrap();
    assert!(ids.insert(id));
    s.new_project();
    assert!(s.project.media_bins.is_empty());
    let id = s.create_media_bin("Fourth".into()).unwrap();
    assert!(ids.insert(id));
    assert!(s.create_media_bin(" \t".into()).is_none());
    s.project.media_bins = (0..128)
        .map(|i| MediaBin {
            id: format!("loaded-{i}"),
            name: format!("Loaded {i}"),
        })
        .collect();
    assert!(s.create_media_bin("Overflow".into()).is_none());
    assert!(s.status.starts_with("Error:"));
}

#[test]
fn bin_edits_preserve_extra_selection_and_navigation() {
    let mut s = studio();
    let mut track = SubtitleTrack::new("captions", "Captions");
    track.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(0),
        end: Frame(30),
        text: "Caption".into(),
        style: TextStyle::default(),
    });
    s.project.subtitle_tracks.push(track);
    s.select_subtitle("captions", "cue");
    s.selected_track = "track-2".into();
    s.playhead = 7;
    s.missing.push("missing.mp4".into());
    let base = s.base_dir.clone();
    let missing = s.missing.clone();
    let extra = s.extra_selection().cloned();
    let bin = s.create_media_bin("Captures".into()).unwrap();
    s.rename_media_bin(bin.clone(), "Takes".into());
    s.set_asset_bin(aid("source"), Some(bin.clone()));
    s.remove_media_bin(bin);
    s.undo();
    s.redo();
    assert_eq!(s.extra_selection(), extra.as_ref());
    assert_eq!(s.selected_track, "track-2");
    assert_eq!(s.playhead, 7);
    assert_eq!(s.base_dir, base);
    assert_eq!(s.missing, missing);
}
#[test]
fn bin_allocator_reserves_opened_ids_even_after_removal_and_new() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".agentteam/named-bins")
        .join(format!(
            "core-open-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("loaded.json");
    let p = Project {
        media_bins: (1..=4)
            .map(|i| MediaBin {
                id: format!("studio-bin-{i}"),
                name: format!("Loaded {i}"),
            })
            .collect(),
        ..Project::default()
    };
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"schema_version": 2, "project": p})).unwrap(),
    )
    .unwrap();
    let mut s = Studio::new(None, ".".into());
    s.open(path);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while s.status == "Opening project" {
        if std::time::Instant::now() >= deadline {
            break;
        }
        s.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(s.project, p, "{}", s.status);
    s.remove_media_bin("studio-bin-1".into());
    s.new_project();
    let id = s.create_media_bin("Fresh".into()).unwrap();
    assert!(!p.media_bins.iter().any(|b| b.id == id));
    drop(s);
    std::fs::remove_dir_all(root).unwrap();
}
