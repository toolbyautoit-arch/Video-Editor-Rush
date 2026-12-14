use shotcut::{
    studio::{ExtraSelection, Selection, Studio, TrackPlacement},
    timeline::*,
};

fn studio() -> Studio {
    let mut s = Studio::new(None, ".".into());
    let asset = AssetId::new("asset").unwrap();
    s.project.assets.insert(
        asset.clone(),
        Asset {
            path: "never-opened.mp4".into(),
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
    s.project.tracks[1].kind = TrackKind::Video;
    s.project.tracks[1].name = "V2".into();
    for (t, ids) in [(0, ["a", "b"]), (1, ["u", "v"])] {
        for (n, id) in ids.into_iter().enumerate() {
            s.project.tracks[t].clips.push(Clip {
                id: id.into(),
                asset_id: asset.clone(),
                start: Frame(n as i64 * 20),
                in_frame: SourceFrame::integer(0),
                out_frame: SourceFrame::integer(30),
                speed: Rate::new(1, 1).unwrap(),
                effects: Effects::neutral(Frame(30)),
            });
        }
    }
    for (id, left, right) in [("ab", "a", "b"), ("uv", "u", "v")] {
        s.project.transitions.push(Transition {
            id: id.into(),
            left_clip: left.into(),
            right_clip: right.into(),
            duration: Frame(10),
            kind: TransitionKind::Crossfade,
        });
    }
    s.project
        .tracks
        .push(Track::new("last", "A1", TrackKind::Audio));
    s.select(Some(Selection {
        track: "track-2".into(),
        clip: "u".into(),
    }));
    s.playhead = 12;
    validate(&s.project).unwrap();
    s
}

#[test]
fn relative_insert_uses_anchor_not_selection() {
    for anchor in ["track-1", "track-2", "last"] {
        for kind in [TrackKind::Video, TrackKind::Audio] {
            for above in [false, true] {
                let mut s = studio();
                if anchor == "track-2" {
                    s.select(Some(Selection {
                        track: "track-1".into(),
                        clip: "a".into(),
                    }));
                }
                let before = s.project.clone();
                let selection = s.selected.clone();
                let selected_track = s.selected_track.clone();
                let index =
                    before.tracks.iter().position(|t| t.id == anchor).unwrap() + usize::from(above);
                s.insert_track_relative(
                    anchor,
                    kind,
                    if above {
                        TrackPlacement::Above
                    } else {
                        TrackPlacement::Below
                    },
                );
                assert_eq!(s.project.tracks.len(), before.tracks.len() + 1);
                let new = s.project.tracks[index].clone();
                assert_eq!(new.kind, kind);
                assert!(before.track(&new.id).is_none());
                assert!(new.id.starts_with("studio-track-"));
                assert_eq!(
                    new.name,
                    format!(
                        "{}{}",
                        if kind == TrackKind::Video { "V" } else { "A" },
                        before.tracks.iter().filter(|t| t.kind == kind).count() + 1
                    )
                );
                assert!(!new.muted && !new.hidden && !new.locked && new.clips.is_empty());
                let mut expected = before.clone();
                expected.tracks.insert(index, new.clone());
                assert_eq!(s.project, expected);
                assert_eq!(s.selected_track, new.id);
                assert_eq!(s.selected, None);
                assert!(!s.can_redo());
                s.undo();
                assert_eq!(s.project, before);
                assert_eq!(s.selected, selection);
                assert_eq!(s.selected_track, selected_track);
                assert_eq!(s.playhead, 12);
                assert!(!s.can_undo(), "one insertion is one undo step");
                s.redo();
                assert_eq!(s.project, expected);
                assert_eq!(s.selected_track, new.id);
                assert_eq!(s.selected, None);
            }
        }
    }
}

#[test]
fn relative_insert_resolves_current_anchor_and_allows_locked_neighbor() {
    let mut s = studio();
    s.project.tracks[0].locked = true;
    let anchor = s.project.tracks.remove(0);
    s.project.tracks.push(anchor);
    let index = s.project.tracks.len() - 1;
    s.insert_track_relative("track-1", TrackKind::Audio, TrackPlacement::Below);
    assert_eq!(s.project.tracks[index].id, s.selected_track);
    assert_eq!(s.project.tracks[index + 1].id, "track-1");
}

#[test]
fn populated_remove_is_one_step_and_restores_project_selection_transitions() {
    let mut s = studio();
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: "b".into(),
    }));
    let before = s.project.clone();
    let selected = s.selected.clone();
    s.remove_track_with_contents("track-1");
    let removed = s.project.clone();
    assert!(removed.track("track-1").is_none());
    assert_eq!(
        removed
            .transitions
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        vec!["uv"]
    );
    assert_eq!(removed.assets, before.assets);
    assert_eq!(s.selected, None);
    assert_eq!(s.selected_track, "track-2");
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.selected, selected);
    assert_eq!(s.selected_track, "track-1");
    assert_eq!(s.playhead, 12);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project, removed);
    assert_eq!(s.selected, None);
    assert_eq!(s.selected_track, "track-2");
}

#[test]
fn removal_uses_target_not_selected_and_restores_transition_selection() {
    let mut s = studio();
    s.select_transition("uv");
    let before = s.project.clone();
    s.remove_track_with_contents("track-2");
    assert_eq!(s.extra_selection(), None);
    assert!(s.project.track("track-1").is_some());
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(
        s.extra_selection(),
        Some(&ExtraSelection::Transition("uv".into()))
    );
}

#[test]
fn rejected_actions_preserve_redo_selection_and_document() {
    for action in 0..3 {
        let mut s = studio();
        s.project.tracks[0].locked = true;
        s.edit(Edit::SetNotes {
            notes: "redo survives".into(),
        });
        s.undo();
        let before = s.project.clone();
        let selected = s.selected.clone();
        let selected_track = s.selected_track.clone();
        let stamp = s.gesture_stamp();
        match action {
            0 => s.remove_track_with_contents("missing"),
            1 => s.remove_track_with_contents("track-1"),
            _ => s.insert_track_relative("missing", TrackKind::Video, TrackPlacement::Above),
        }
        assert!(s.status.starts_with("Error:"), "{}", s.status);
        assert_eq!(s.project, before);
        assert_eq!(s.selected, selected);
        assert_eq!(s.selected_track, selected_track);
        assert_eq!(s.gesture_stamp(), stamp);
        assert_eq!(s.playhead, 12);
        assert!(s.can_redo());
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(s.project.notes, "redo survives");
    }
}

#[test]
fn track_limit_failure_preserves_redo_and_selection() {
    let mut s = studio();
    while s.project.tracks.len() < 128 {
        let n = s.project.tracks.len();
        s.project
            .tracks
            .push(Track::new(format!("limit-{n}"), "A", TrackKind::Audio));
    }
    s.edit(Edit::SetNotes {
        notes: "redo survives".into(),
    });
    s.undo();
    let before = s.project.clone();
    let selection = s.selected.clone();
    let selected_track = s.selected_track.clone();
    s.insert_track_relative("last", TrackKind::Video, TrackPlacement::Above);
    assert_eq!(s.project, before);
    assert_eq!(s.selected, selection);
    assert_eq!(s.selected_track, selected_track);
    assert!(s.status.contains("128"));
    assert!(s.can_redo());
    assert!(!s.can_undo());
}

#[test]
fn final_track_removal_clears_selection_and_undo_restores_everything() {
    let mut s = studio();
    s.project.tracks.truncate(1);
    s.project.transitions.retain(|e| e.id == "ab");
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: "a".into(),
    }));
    let before = s.project.clone();
    s.remove_track_with_contents("track-1");
    assert!(s.project.tracks.is_empty());
    assert!(s.project.transitions.is_empty());
    assert_eq!(s.project.assets, before.assets);
    assert_eq!(s.selected, None);
    assert!(s.selected_track.is_empty());
    assert_eq!(s.playhead, 0);
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.selected.as_ref().unwrap().clip, "a");
    assert_eq!(s.selected_track, "track-1");
    assert_eq!(s.playhead, 12);
    assert!(!s.can_undo());
    s.redo();
    assert!(s.project.tracks.is_empty());
}

#[test]
fn relative_insert_allocates_fresh_id_after_undo() {
    let mut s = studio();
    s.insert_track_relative("track-1", TrackKind::Video, TrackPlacement::Above);
    let first = s.selected_track.clone();
    s.undo();
    s.insert_track_relative("track-1", TrackKind::Video, TrackPlacement::Above);
    assert_ne!(s.selected_track, first);
    assert!(!s.can_redo());
}
