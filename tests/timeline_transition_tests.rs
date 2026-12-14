use shotcut::timeline::*;
fn project() -> Project {
    let mut p = Project::default();
    let id = AssetId::new("asset").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "a.mp4".into(),
            duration: Frame(300),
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
    for (id, start) in [("a", 0), ("b", 30), ("c", 65)] {
        p.tracks[0].clips.push(Clip {
            id: id.into(),
            asset_id: AssetId::new("asset").unwrap(),
            start: Frame(start),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(30),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(30)),
        });
    }
    p
}
#[test]
fn explicit_crossfade_overlap_is_valid() {
    let mut p = project();
    p.tracks[0].clips[1].start = Frame(20);
    p.tracks[0].clips[2].start = Frame(55);
    let mut json = serde_json::to_value(p).unwrap();
    json["transitions"] = serde_json::json!([{"id":"ab","left_clip":"a","right_clip":"b","duration":10,"kind":"Crossfade"}]);
    let p: Project = serde_json::from_value(json).unwrap();
    assert!(
        validate(&p).is_ok(),
        "explicit, adjacent crossfade must legalize precisely its overlap"
    );
}
#[test]
fn add_resize_remove_shift_only_same_track_suffix_and_restore_exactly() {
    let p = project();
    let q = apply(
        &p,
        Edit::AddTransition {
            transition: Transition {
                id: "ab".into(),
                left_clip: "a".into(),
                right_clip: "b".into(),
                duration: Frame(10),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    assert_eq!(q.find_clip("b").unwrap().1.start, Frame(20));
    assert_eq!(q.find_clip("c").unwrap().1.start, Frame(55));
    assert_eq!(
        q.transition_window("ab").unwrap(),
        TransitionWindow {
            start: Frame(20),
            end: Frame(30)
        }
    );
    let r = apply(
        &q,
        Edit::SetTransitionDuration {
            transition: "ab".into(),
            duration: Frame(15),
        },
    )
    .unwrap();
    assert_eq!(r.find_clip("c").unwrap().1.start, Frame(50));
    assert_eq!(
        apply(
            &r,
            Edit::RemoveTransition {
                transition: "ab".into()
            }
        )
        .unwrap(),
        p
    );
}
#[test]
fn incident_edits_and_locked_edges_reject_atomically() {
    let p = project();
    let edge = Transition {
        id: "ab".into(),
        left_clip: "a".into(),
        right_clip: "b".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    };
    let mut q = apply(
        &p,
        Edit::AddTransition {
            transition: edge.clone(),
        },
    )
    .unwrap();
    for edit in [
        Edit::Move {
            clip: "a".into(),
            track: "track-1".into(),
            start: Frame(0),
        },
        Edit::Remove {
            clip: "b".into(),
            ripple: true,
        },
        Edit::Split {
            clip: "b".into(),
            at: Frame(25),
            right_id: "right".into(),
        },
        Edit::SetSpeed {
            clip: "b".into(),
            speed: Rate::new(2, 1).unwrap(),
            ripple: true,
        },
        Edit::Trim {
            clip: "a".into(),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(29),
            ripple: false,
        },
    ] {
        assert!(
            apply(&q, edit)
                .unwrap_err()
                .to_string()
                .contains("transition")
        );
    }
    assert!(
        apply(
            &q,
            Edit::SetEffects {
                clip: "a".into(),
                effects: Effects::neutral(Frame(30))
            }
        )
        .is_ok()
    );
    q.tracks[0].locked = true;
    assert!(
        apply(
            &q,
            Edit::RemoveTransition {
                transition: "ab".into()
            }
        )
        .is_err()
    );
    let mut locked = p.clone();
    locked.tracks[0].locked = true;
    assert!(apply(&locked, Edit::AddTransition { transition: edge }).is_err());
}
#[test]
fn rejects_orphans_duplicate_edges_and_nested_or_triple_overlap() {
    let p = project();
    let edge = Transition {
        id: "ab".into(),
        left_clip: "a".into(),
        right_clip: "b".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    };
    let q = apply(&p, Edit::AddTransition { transition: edge }).unwrap();
    let mut bad = q.clone();
    bad.transitions[0].left_clip = "missing".into();
    assert!(validate(&bad).is_err());
    let mut bad = q.clone();
    bad.transitions.push(bad.transitions[0].clone());
    assert!(validate(&bad).is_err());
    let mut bad = q.clone();
    bad.tracks[0].clips[2].start = Frame(25);
    assert!(validate(&bad).is_err());
    assert!(
        apply(
            &q,
            Edit::SetTransitionDuration {
                transition: "ab".into(),
                duration: Frame(30)
            }
        )
        .is_err()
    );
    assert_eq!(q.find_clip("b").unwrap().1.start, Frame(20));
}
#[test]
fn adjacent_chain_is_valid_but_triple_active_chain_rolls_back() {
    let mut p = project();
    p.tracks[0].clips[2].start = Frame(60);
    for (id, left, right, d) in [("ab", "a", "b", 10), ("bc", "b", "c", 20)] {
        p = apply(
            &p,
            Edit::AddTransition {
                transition: Transition {
                    id: id.into(),
                    left_clip: left.into(),
                    right_clip: right.into(),
                    duration: Frame(d),
                    kind: TransitionKind::Crossfade,
                },
            },
        )
        .unwrap();
    }
    validate(&p).unwrap();
    assert!(
        apply(
            &p,
            Edit::SetTransitionDuration {
                transition: "bc".into(),
                duration: Frame(21)
            }
        )
        .is_err()
    );
    assert_eq!(p.find_clip("c").unwrap().1.start, Frame(30));
}
#[test]
fn unrelated_ripple_preserves_edges_and_does_not_touch_subtitles_markers_other_tracks() {
    let mut p = project();
    let mut before = p.tracks[0].clips[0].clone();
    before.id = "before".into();
    for c in &mut p.tracks[0].clips {
        c.start.0 += 30;
    }
    p.tracks[0].clips.push(before);
    p.markers.push(Marker {
        at: Frame(100),
        label: "marker".into(),
    });
    p.subtitle_tracks.push(SubtitleTrack {
        id: "s".into(),
        name: "Subs".into(),
        hidden: false,
        locked: false,
        cues: vec![SubtitleCue {
            id: "caption".into(),
            start: Frame(100),
            end: Frame(110),
            text: "text".into(),
            style: TextStyle::default(),
        }],
    });
    let mut other = Track::new("other", "Other", TrackKind::Video);
    let mut c = p.tracks[0].clips[0].clone();
    c.id = "other-c".into();
    other.clips.push(c);
    p.tracks.push(other);
    let p = apply(
        &p,
        Edit::AddTransition {
            transition: Transition {
                id: "ab".into(),
                left_clip: "a".into(),
                right_clip: "b".into(),
                duration: Frame(10),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    let q = apply(
        &p,
        Edit::Remove {
            clip: "before".into(),
            ripple: true,
        },
    )
    .unwrap();
    assert_eq!(
        q.transition_window("ab").unwrap(),
        TransitionWindow {
            start: Frame(20),
            end: Frame(30)
        }
    );
    assert_eq!(q.markers, p.markers);
    assert_eq!(q.subtitle_tracks, p.subtitle_tracks);
    assert_eq!(q.tracks[2], p.tracks[2]);
    let mut copy = q.find_clip("a").unwrap().1.clone();
    copy.id = "copy".into();
    copy.start = Frame(120);
    let r = apply(
        &q,
        Edit::Insert {
            track: "track-1".into(),
            clip: copy,
        },
    )
    .unwrap();
    assert_eq!(r.transitions, q.transitions);
}
