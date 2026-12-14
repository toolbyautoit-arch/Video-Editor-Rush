use shotcut::timeline::*;
fn project() -> Project {
    let mut p = Project::default();
    let id = AssetId::new("a").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "a.mp4".into(),
            duration: Frame(600),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: Rate::new(30, 1).unwrap(),
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "c".into(),
        asset_id: id,
        start: Frame(10),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(30),
        speed: Rate::new(3, 2).unwrap(),
        effects: Effects::neutral(Frame(20)),
    });
    p
}
#[test]
fn defaults_are_valid_and_have_two_tracks() {
    let p = Project::default();
    validate(&p).unwrap();
    assert_eq!(p.tracks[0].id, "track-1");
    assert_eq!(p.tracks[1].kind, TrackKind::Audio);
    assert_eq!(p.duration().unwrap(), Frame(0));
}
#[test]
fn split_preserves_rational_source_and_effect_clock() {
    let p = project();
    let q = apply(
        &p,
        Edit::Split {
            clip: "c".into(),
            at: Frame(17),
            right_id: "r".into(),
        },
    )
    .unwrap();
    let a = &q.tracks[0].clips[0];
    let b = &q.tracks[0].clips[1];
    assert_eq!(a.out_frame, SourceFrame::new(21, 2).unwrap());
    assert_eq!(b.in_frame, a.out_frame);
    assert_eq!(a.duration().unwrap(), Frame(7));
    assert_eq!(b.duration().unwrap(), Frame(13));
    assert_eq!(b.effects.offset, Frame(7));
    assert_eq!(p.tracks[0].clips.len(), 1);
}
#[test]
fn locks_and_batch_are_atomic() {
    let mut p = project();
    p.tracks[0].locked = true;
    assert!(
        apply(
            &p,
            Edit::Remove {
                clip: "c".into(),
                ripple: false
            }
        )
        .is_err()
    );
    let q = apply(
        &p,
        Edit::Batch(vec![
            Edit::SetNotes {
                notes: "changed".into(),
            },
            Edit::Remove {
                clip: "missing".into(),
                ripple: false,
            },
        ]),
    );
    assert!(q.is_err());
    assert!(p.notes.is_empty());
}
#[test]
fn rejects_overlap_and_out_of_asset_range() {
    let mut p = project();
    let mut c = p.tracks[0].clips[0].clone();
    c.id = "second".into();
    p.tracks[0].clips.push(c);
    assert!(validate(&p).is_err());
    p.tracks[0].clips.pop();
    p.tracks[0].clips[0].out_frame = SourceFrame::integer(601);
    assert!(validate(&p).is_err());
}
#[test]
fn ripple_remove_preserves_preexisting_gap() {
    let mut p = project();
    let mut c = p.tracks[0].clips[0].clone();
    c.id = "next".into();
    c.start = Frame(40);
    p.tracks[0].clips.push(c);
    let q = apply(
        &p,
        Edit::Remove {
            clip: "c".into(),
            ripple: true,
        },
    )
    .unwrap();
    assert_eq!(q.tracks[0].clips[0].start, Frame(20));
}
#[test]
fn populated_fps_change_rejected_resolution_allowed() {
    let p = project();
    let mut profile = p.profile.clone();
    profile.width = 1920;
    assert!(
        apply(
            &p,
            Edit::SetProfile {
                profile: profile.clone()
            }
        )
        .is_ok()
    );
    profile.frame_rate = Rate::new(24, 1).unwrap();
    assert!(apply(&p, Edit::SetProfile { profile }).is_err());
}
#[test]
fn speed_retimes_duration_and_ripple() {
    let mut p = project();
    let mut c = p.tracks[0].clips[0].clone();
    c.id = "next".into();
    c.start = Frame(40);
    p.tracks[0].clips.push(c);
    let q = apply(
        &p,
        Edit::SetSpeed {
            clip: "c".into(),
            speed: Rate::new(3, 1).unwrap(),
            ripple: true,
        },
    )
    .unwrap();
    assert_eq!(q.tracks[0].clips[0].duration().unwrap(), Frame(10));
    assert_eq!(q.tracks[0].clips[1].start, Frame(30));
}
#[test]
fn rejects_invalid_metadata_and_resources() {
    let mut p = project();
    p.assets.values_mut().next().unwrap().video = None;
    assert!(validate(&p).is_err());
    let mut p = project();
    p.notes = "x".repeat(65537);
    assert!(validate(&p).is_err());
    assert!(
        apply(
            &Project::default(),
            Edit::Batch(vec![
                Edit::SetNotes {
                    notes: String::new()
                };
                257
            ])
        )
        .is_err()
    );
}
#[test]
fn rational_and_duration_arithmetic_checked() {
    assert!(SourceFrame::new(-1, 2).is_err());
    assert!(SourceFrame::new(1, 0).is_err());
    assert_eq!(
        SourceFrame::new(6, 4).unwrap(),
        SourceFrame { num: 3, den: 2 }
    );
    let mut p = project();
    p.tracks[0].clips[0].start = Frame(i64::MAX);
    assert!(validate(&p).is_err());
}
#[test]
fn trim_advances_effect_clock_and_markers_notes_work() {
    let p = project();
    let q = apply(
        &p,
        Edit::Trim {
            clip: "c".into(),
            in_frame: SourceFrame::integer(3),
            out_frame: SourceFrame::integer(30),
            ripple: false,
        },
    )
    .unwrap();
    assert_eq!(q.tracks[0].clips[0].effects.offset, Frame(2));
    let q = apply(
        &q,
        Edit::Batch(vec![
            Edit::SetNotes {
                notes: "note".into(),
            },
            Edit::AddMarker {
                marker: Marker {
                    at: Frame(5),
                    label: "M".into(),
                },
            },
        ]),
    )
    .unwrap();
    assert_eq!(q.markers.len(), 1);
    assert_eq!(q.notes, "note");
}
#[test]
fn trim_rejects_fractional_effect_delta() {
    let p = project();
    assert!(
        apply(
            &p,
            Edit::Trim {
                clip: "c".into(),
                in_frame: SourceFrame::integer(1),
                out_frame: SourceFrame::integer(30),
                ripple: false
            }
        )
        .is_err()
    );
}
#[test]
fn trim_rejects_negative_effect_clock() {
    let mut p = project();
    p.tracks[0].clips[0].in_frame = SourceFrame::integer(3);
    assert!(
        apply(
            &p,
            Edit::Trim {
                clip: "c".into(),
                in_frame: SourceFrame::integer(0),
                out_frame: SourceFrame::integer(30),
                ripple: false
            }
        )
        .is_err()
    );
}
#[test]
fn trim_extension_subtracts_exact_clock_when_available() {
    let mut p = project();
    p.tracks[0].clips[0].in_frame = SourceFrame::integer(3);
    p.tracks[0].clips[0].effects.offset = Frame(4);
    let q = apply(
        &p,
        Edit::Trim {
            clip: "c".into(),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(30),
            ripple: false,
        },
    )
    .unwrap();
    assert_eq!(q.tracks[0].clips[0].effects.offset, Frame(2));
}
#[test]
fn batch_accepts_exactly_256_leaf_edits() {
    let edits = (0..256)
        .map(|i| Edit::SetNotes {
            notes: i.to_string(),
        })
        .collect();
    let p = apply(&Project::default(), Edit::Batch(edits)).unwrap();
    assert_eq!(p.notes, "255");
}
#[test]
fn split_preserves_ceil_duration_for_every_boundary() {
    for (num, den, out) in [(1, 2, 7), (3, 2, 10), (16, 1, 33), (1, 16, 3)] {
        let mut p = project();
        let c = &mut p.tracks[0].clips[0];
        c.speed = Rate::new(num, den).unwrap();
        c.out_frame = SourceFrame::integer(out);
        let duration = c.duration().unwrap();
        c.effects = Effects::neutral(duration);
        let original_end = p.duration().unwrap();
        for local in 1..duration.0 {
            let q = apply(
                &p,
                Edit::Split {
                    clip: "c".into(),
                    at: Frame(10 + local),
                    right_id: "r".into(),
                },
            )
            .unwrap();
            let clips = &q.tracks[0].clips;
            assert_eq!(
                clips[0].duration().unwrap().0 + clips[1].duration().unwrap().0,
                duration.0
            );
            assert_eq!(q.duration().unwrap(), original_end);
            assert_eq!(clips[0].out_frame, clips[1].in_frame);
        }
    }
}
#[test]
fn moving_to_locked_track_rejects_and_flag_can_unlock() {
    let mut p = project();
    let mut t = Track::new("v2", "V2", TrackKind::Video);
    t.locked = true;
    p.tracks.push(t);
    assert!(
        apply(
            &p,
            Edit::Move {
                clip: "c".into(),
                track: "v2".into(),
                start: Frame(0)
            }
        )
        .is_err()
    );
    let q = apply(
        &p,
        Edit::Batch(vec![
            Edit::SetTrackFlags {
                track: "v2".into(),
                muted: true,
                hidden: true,
                locked: false,
            },
            Edit::Move {
                clip: "c".into(),
                track: "v2".into(),
                start: Frame(0),
            },
        ]),
    )
    .unwrap();
    assert_eq!(q.duration().unwrap(), Frame(20));
}
#[test]
fn legacy_migration_is_deterministic_and_pure() {
    let mut old = shotcut::domain::Project::default();
    let p = project();
    let a = p.assets.values().next().unwrap();
    old.assets.insert(
        AssetId::new("a").unwrap(),
        shotcut::domain::MediaAsset {
            path: a.path.clone(),
            info: shotcut::domain::MediaInfo {
                duration: a.duration,
                video: a.video.clone().unwrap(),
                audio: None,
            },
        },
    );
    old.track.clips = vec![
        shotcut::domain::Clip {
            asset_id: AssetId::new("a").unwrap(),
            in_frame: Frame(3),
            out_frame: Frame(33),
        },
        shotcut::domain::Clip {
            asset_id: AssetId::new("a").unwrap(),
            in_frame: Frame(0),
            out_frame: Frame(10),
        },
    ];
    let before = old.clone();
    let q = Project::from_legacy(&old).unwrap();
    assert_eq!(q.tracks.len(), 1);
    assert_eq!(q.tracks[0].clips[1].id, "legacy-clip-2");
    assert_eq!(q.tracks[0].clips[1].start, Frame(30));
    assert_eq!(old, before);
}
#[test]
fn asset_duration_uses_project_grid_ceiling() {
    let mut a = project().assets.into_values().next().unwrap();
    a.duration = Frame(1);
    a.duration_rate = Rate::new(48000, 1).unwrap();
    assert_eq!(
        a.duration_at(Rate::new(30000, 1001).unwrap()).unwrap(),
        Frame(1)
    );
}
#[test]
fn marker_removal_track_insert_and_empty_delete_work() {
    let p = Project::default();
    let q = apply(
        &p,
        Edit::Batch(vec![
            Edit::AddTrack {
                track: Track::new("extra", "Extra", TrackKind::Video),
                index: 1,
            },
            Edit::RenameTrack {
                track: "extra".into(),
                name: "Renamed".into(),
            },
            Edit::ReorderTrack {
                track: "extra".into(),
                to: 0,
            },
            Edit::AddMarker {
                marker: Marker {
                    at: Frame(99),
                    label: "end".into(),
                },
            },
            Edit::RemoveMarker { index: 0 },
        ]),
    )
    .unwrap();
    assert_eq!(q.tracks[0].name, "Renamed");
    assert!(q.markers.is_empty());
    let q = apply(
        &q,
        Edit::RemoveTrack {
            track: "extra".into(),
        },
    )
    .unwrap();
    assert_eq!(q.tracks.len(), 2);
}
#[test]
fn populated_track_deletion_requires_explicit_batch_removes() {
    let p = project();
    assert!(
        apply(
            &p,
            Edit::RemoveTrack {
                track: "track-1".into()
            }
        )
        .is_err()
    );
    let q = apply(
        &p,
        Edit::Batch(vec![
            Edit::Remove {
                clip: "c".into(),
                ripple: false,
            },
            Edit::RemoveTrack {
                track: "track-1".into(),
            },
        ]),
    )
    .unwrap();
    assert_eq!(q.tracks.len(), 1);
}
#[test]
fn locked_tracks_reject_insert_effects_trim_speed_and_rename() {
    let mut p = project();
    p.tracks[0].locked = true;
    let c = p.tracks[0].clips[0].clone();
    let edits = vec![
        Edit::Insert {
            track: "track-1".into(),
            clip: c.clone(),
        },
        Edit::SetEffects {
            clip: "c".into(),
            effects: c.effects.clone(),
        },
        Edit::Trim {
            clip: "c".into(),
            in_frame: c.in_frame,
            out_frame: c.out_frame,
            ripple: false,
        },
        Edit::SetSpeed {
            clip: "c".into(),
            speed: Rate::new(1, 1).unwrap(),
            ripple: false,
        },
        Edit::RenameTrack {
            track: "track-1".into(),
            name: "X".into(),
        },
    ];
    for e in edits {
        assert!(matches!(apply(&p, e), Err(Error::Locked(_))));
    }
}
#[test]
fn validation_rejects_duplicate_ids_paths_and_deep_batches() {
    let mut p = project();
    p.tracks[1].id = p.tracks[0].id.clone();
    assert!(validate(&p).is_err());
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = "../escape.mp4".into();
    assert!(validate(&p).is_err());
    let mut e = Edit::SetNotes { notes: "no".into() };
    for _ in 0..10 {
        e = Edit::Batch(vec![e]);
    }
    assert!(matches!(
        apply(&Project::default(), e),
        Err(Error::Limit(_))
    ));
}
