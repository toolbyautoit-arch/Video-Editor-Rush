use shotcut::timeline::*;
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
fn range(a: i64, b: i64) -> SourceRange {
    SourceRange {
        in_frame: SourceFrame::integer(a),
        out_frame: SourceFrame::integer(b),
    }
}
fn set(p: &Project, r: Option<SourceRange>) -> Result<Project, Error> {
    apply(
        p,
        Edit::SetSourceRange {
            asset_id: id(),
            range: r,
        },
    )
}
#[test]
fn default_is_full_project_grid_not_native_frames() {
    let p = project();
    assert_eq!(p.source_range(&id()).unwrap(), range(0, 300));
    assert!(p.source_ranges.is_empty());
    assert!(matches!(
        p.source_range(&AssetId::new("absent").unwrap()),
        Err(Error::NotFound(_))
    ));
}
#[test]
fn fractional_set_is_exact_and_does_not_change_existing_content() {
    let mut p = project();
    p.tracks[0].clips.push(Clip {
        id: "existing".into(),
        asset_id: id(),
        start: Frame(10),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(90),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(90)),
    });
    p.markers.push(Marker {
        at: Frame(5),
        label: "marker".into(),
    });
    let r = SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(91, 2).unwrap(),
    };
    let q = set(&p, Some(r)).unwrap();
    assert_eq!(q.source_range(&id()).unwrap(), r);
    assert_eq!(q.source_ranges.get(&id()), Some(&r));
    let mut expected = p.clone();
    expected.source_ranges.insert(id(), r);
    assert_eq!(q, expected);
    assert_eq!(q.duration(), p.duration());
    assert!(p.source_ranges.is_empty());
}
#[test]
fn explicit_full_and_none_reset_to_absence_and_noop() {
    let p = project();
    assert_eq!(set(&p, None).unwrap(), p);
    assert_eq!(set(&p, Some(range(0, 300))).unwrap(), p);
    let trimmed = set(&p, Some(range(30, 90))).unwrap();
    assert_eq!(set(&trimmed, None).unwrap(), p);
    assert_eq!(set(&trimmed, Some(range(0, 300))).unwrap(), p);
    assert_eq!(set(&trimmed, Some(range(30, 90))).unwrap(), trimmed);
}
#[test]
fn rejects_invalid_reduction_denominator_sign_bounds_empty_and_unknown_keys_atomically() {
    let p = project();
    let invalid = [
        range(-1, 10),
        range(0, 301),
        range(5, 5),
        range(6, 5),
        SourceRange {
            in_frame: SourceFrame { num: 0, den: 2 },
            out_frame: SourceFrame::integer(10),
        },
        SourceRange {
            in_frame: SourceFrame { num: 1, den: 0 },
            out_frame: SourceFrame::integer(10),
        },
        SourceRange {
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame { num: 20, den: 2 },
        },
        SourceRange {
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame { num: 601, den: 2 },
        },
    ];
    for r in invalid {
        assert!(set(&p, Some(r)).is_err(), "accepted {r:?}");
        let mut malformed = p.clone();
        malformed.source_ranges.insert(id(), r);
        assert!(validate(&malformed).is_err(), "validated {r:?}");
        assert!(malformed.source_range(&id()).is_err());
    }
    for r in [None, Some(range(0, 1))] {
        assert!(matches!(
            apply(
                &p,
                Edit::SetSourceRange {
                    asset_id: AssetId::new("unknown").unwrap(),
                    range: r
                }
            ),
            Err(Error::NotFound(_))
        ));
    }
    let mut malformed = p.clone();
    malformed
        .source_ranges
        .insert(AssetId::new("unknown").unwrap(), range(0, 1));
    assert!(matches!(validate(&malformed), Err(Error::NotFound(_))));
    assert_eq!(p, project());
}
#[test]
fn batch_range_failure_rolls_back_catalog_only_allows_fps_but_stored_ranges_reject_it() {
    let p = project();
    let before = p.clone();
    assert_eq!(p.assets[&id()].duration, Frame(240));
    assert_eq!(p.assets[&id()].duration_rate, Rate::new(24, 1).unwrap());
    assert_eq!(p.source_range(&id()).unwrap(), range(0, 300));
    assert!(
        apply(
            &p,
            Edit::Batch(vec![
                Edit::SetSourceRange {
                    asset_id: id(),
                    range: Some(range(30, 90))
                },
                Edit::SetNotes {
                    notes: "must roll back".into()
                },
                Edit::SetSourceRange {
                    asset_id: id(),
                    range: Some(range(90, 30))
                },
            ])
        )
        .is_err()
    );
    assert_eq!(p, before);
    let mut profile = p.profile.clone();
    profile.frame_rate = Rate::new(25, 1).unwrap();
    let catalog_changed = apply(
        &p,
        Edit::SetProfile {
            profile: profile.clone(),
        },
    )
    .unwrap();
    let mut expected = before.clone();
    expected.profile = profile.clone();
    assert_eq!(catalog_changed, expected);
    assert_eq!(catalog_changed.assets, before.assets);
    assert_eq!(catalog_changed.assets[&id()].duration, Frame(240));
    assert_eq!(
        catalog_changed.assets[&id()].duration_rate,
        Rate::new(24, 1).unwrap()
    );
    assert!(catalog_changed.source_ranges.is_empty());
    assert_eq!(catalog_changed.source_range(&id()).unwrap(), range(0, 250));
    assert_eq!(p, before);

    let trimmed = set(&p, Some(range(30, 90))).unwrap();
    let trimmed_before = trimmed.clone();
    assert_eq!(trimmed.source_ranges.get(&id()), Some(&range(30, 90)));
    assert_eq!(trimmed.source_range(&id()).unwrap(), range(30, 90));
    assert_eq!(trimmed.assets, before.assets);
    assert!(matches!(
        apply(&trimmed, Edit::SetProfile { profile }),
        Err(Error::Unsupported(_))
    ));
    assert_eq!(trimmed, trimmed_before);
    assert_eq!(trimmed.profile, before.profile);
    assert_eq!(trimmed.source_ranges.get(&id()), Some(&range(30, 90)));
    assert_eq!(trimmed.source_range(&id()).unwrap(), range(30, 90));
    assert_eq!(trimmed.assets, before.assets);
}
#[test]
fn huge_rational_cross_products_are_exact_and_duration_overflow_is_rejected() {
    let mut p = project();
    p.assets.get_mut(&id()).unwrap().duration = Frame(i64::MAX);
    p.assets.get_mut(&id()).unwrap().duration_rate = Rate::new(30, 1).unwrap();
    let r = SourceRange {
        in_frame: SourceFrame::new(i64::MAX - 1, u32::MAX).unwrap(),
        out_frame: SourceFrame::new(i64::MAX, u32::MAX).unwrap(),
    };
    assert_eq!(set(&p, Some(r)).unwrap().source_range(&id()).unwrap(), r);
    p.assets.get_mut(&id()).unwrap().duration_rate = Rate::new(1, 1).unwrap();
    assert!(p.source_range(&id()).is_err());
    assert!(set(&p, Some(range(0, 1))).is_err());
}
