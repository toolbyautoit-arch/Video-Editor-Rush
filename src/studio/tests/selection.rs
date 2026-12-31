use super::*;

fn selection(id: &str) -> Selection {
    Selection {
        track: "track-1".into(),
        clip: id.into(),
    }
}

fn segments() -> Studio {
    let mut s = Studio::new(None, ".".into());
    let source = AssetId::new("video").unwrap();
    s.project.assets.insert(source.clone(), asset());
    // Deliberately store clips out of timeline order with gaps between them.
    for (id, start, offset) in [("c", 25, 14), ("a", 5, 0), ("d", 35, 21), ("b", 15, 7)] {
        let mut effects = Effects::neutral(Frame(30));
        effects.offset = Frame(offset);
        effects.grayscale = id == "c";
        s.project.tracks[0].clips.push(Clip {
            id: id.into(),
            asset_id: source.clone(),
            start: Frame(start),
            in_frame: SourceFrame::integer(offset),
            out_frame: SourceFrame::integer(offset + 7),
            speed: Rate::new(if id == "c" { 2 } else { 1 }, 1).unwrap(),
            effects,
        });
    }
    timeline::validate(&s.project).unwrap();
    s
}

fn assert_selection(s: &Studio, ids: &[&str]) {
    assert_eq!(s.selection_count(), ids.len());
    for id in ids {
        assert!(s.is_selected(id), "{id}");
    }
    assert_eq!(
        s.selected_clip().map(|c| c.id.as_str()),
        ids.first().copied()
    );
}

#[test]
fn toggle_and_range_use_one_track_and_a_stable_anchor() {
    let mut s = segments();
    let stamp = s.gesture_stamp();
    s.toggle_selection(selection("c"));
    s.select_range(selection("a"));
    assert_selection(&s, &["c", "b", "a"]);
    s.select_range(selection("d"));
    assert_selection(&s, &["c", "d"]);
    s.toggle_selection(selection("b"));
    assert_selection(&s, &["b", "c", "d"]);
    s.toggle_selection(selection("c"));
    assert_selection(&s, &["b", "d"]);
    s.toggle_selection(selection("b"));
    assert_selection(&s, &["d"]);
    s.toggle_selection(selection("d"));
    assert_selection(&s, &[]);
    assert_eq!(s.gesture_stamp(), stamp);
    assert!(!s.can_undo());

    s.add_track(TrackKind::Video);
    s.append(AssetId::new("video").unwrap());
    let second = s.selected.clone().unwrap();
    s.toggle_selection(selection("a"));
    assert_selection(&s, &["a"]);
    s.select_range(selection("d"));
    s.select_range(second.clone());
    assert_selection(&s, &[&second.clip]);
    assert_eq!(s.selected_track, second.track);
}

#[test]
fn disjoint_copy_packs_in_time_order_splits_once_and_restores_both_selections() {
    let mut s = segments();
    s.select(Some(selection("c")));
    s.toggle_selection(selection("a"));
    s.copy();
    s.seek(18);
    let before = s.project.clone();
    s.paste();
    let after = s.project.clone();
    let mut clips: Vec<_> = after.tracks[0].clips.iter().collect();
    clips.sort_by_key(|c| c.start);
    assert_eq!(
        clips.iter().map(|c| c.start.0).collect::<Vec<_>>(),
        [5, 15, 18, 25, 29, 36, 46],
        "{}",
        s.status
    );
    assert_eq!(clips[1].end().unwrap(), Frame(18));
    assert_eq!(clips[1].out_frame, clips[4].in_frame);
    let pasted = [&clips[2].id[..], &clips[3].id[..]];
    assert_selection(&s, &pasted);
    for (id, c) in [("a", clips[2]), ("c", clips[3])] {
        let mut expected = before.find_clip(id).unwrap().1.clone();
        assert!(before.find_clip(&c.id).is_none());
        expected.id.clone_from(&c.id);
        expected.start = c.start;
        assert_eq!(c, &expected);
    }
    s.undo();
    assert_eq!(s.project, before);
    assert_selection(&s, &["a", "c"]);
    s.redo();
    assert_eq!(s.project, after);
    assert_selection(&s, &pasted);
    s.undo();
    s.seek(0);
    s.paste();
    assert_eq!(s.project.find_clip("a").unwrap().1.start, Frame(11));
    assert!(pasted.iter().all(|id| s.project.find_clip(id).is_none()));
}

#[test]
fn cut_closes_only_selected_intervals_and_failed_cut_preserves_clipboard() {
    let mut s = segments();
    s.select(Some(selection("c")));
    s.toggle_selection(selection("a"));
    s.seek(27);
    let before = s.project.clone();
    assert!(s.can_cut());
    s.cut();
    assert_selection(&s, &[]);
    assert_eq!(s.project.tracks[0].clips.len(), 2);
    // A is 7 frames long. C is 7 source frames at 2x, or 4 timeline frames.
    // Retain all existing gaps, even with out-of-order storage.
    for (id, start) in [("b", 8), ("d", 24)] {
        let mut expected = before.find_clip(id).unwrap().1.clone();
        expected.start = Frame(start);
        assert_eq!(s.project.find_clip(id).unwrap().1, &expected);
    }
    assert_eq!(s.playhead, 18);
    s.undo();
    assert_eq!(s.playhead, 27);
    assert_eq!(s.project, before);
    assert_selection(&s, &["a", "c"]);
    s.select(Some(selection("b")));
    s.select_range(selection("d"));
    s.edit(Edit::SetTrackFlags {
        track: "track-1".into(),
        muted: false,
        hidden: false,
        locked: true,
    });
    let locked = s.project.clone();
    assert!(!s.can_cut());
    s.cut();
    s.paste();
    assert_eq!(s.project, locked);
    assert_selection(&s, &["b", "c", "d"]);
    s.add_track(TrackKind::Video);
    s.paste();
    assert_eq!(s.selection_count(), 2);
    let copies = &s.project.track(&s.selected_track).unwrap().clips;
    assert_eq!((copies[0].in_frame.num, copies[1].in_frame.num), (0, 14));
}

#[test]
fn selection_follows_history_while_single_clip_actions_leave_groups_untouched() {
    let mut s = segments();
    s.select(Some(selection("c")));
    s.select_range(selection("a"));
    let before = s.project.clone();
    let stamp = s.gesture_stamp();
    s.seek(27);
    s.split_selected();
    s.delete_selected(false);
    s.set_effects(Effects::neutral(Frame(30)));
    assert_eq!(s.project, before);
    assert_eq!(s.gesture_stamp(), stamp);
    s.edit(Edit::Remove {
        clip: "b".into(),
        ripple: false,
    });
    assert_selection(&s, &["c", "a"]);
    s.edit(Edit::Remove {
        clip: "c".into(),
        ripple: false,
    });
    assert_selection(&s, &["a"]);
    s.undo();
    assert_selection(&s, &["c", "a"]);
    s.add_subtitle_track();
    s.add_subtitle(&s.project.subtitle_tracks[0].id.clone());
    assert_selection(&s, &[]);
    s.select(Some(selection("b")));
    assert_selection(&s, &[]);
    s.select(Some(selection("c")));
    assert_selection(&s, &["c"]);
    s.select_range(selection("a"));
    s.copy();
    s.new_project();
    assert_selection(&s, &[]);
    assert!(!s.can_paste());
}

#[test]
fn incident_secondary_blocks_cut_and_split_paste_but_an_intact_pair_can_shift() {
    let mut s = segments();
    s.edit(Edit::Move {
        clip: "b".into(),
        track: "track-1".into(),
        start: Frame(12),
    });
    s.select(Some(selection("a")));
    s.add_crossfade(Frame(2));
    let edge = s.selected_transition().unwrap().clone();
    s.select(Some(selection("c")));
    s.select_range(selection("d"));
    s.copy();
    s.select(Some(selection("a")));
    s.toggle_selection(selection("c"));
    let before = s.project.clone();
    assert!(!s.can_cut());
    let stamp = s.gesture_stamp();
    s.delete_selected(true);
    assert_eq!(s.gesture_stamp(), stamp);
    assert_eq!(s.project, before);
    s.cut();
    assert_eq!(s.project, before);
    s.seek(8);
    s.paste();
    assert!(s.status.contains("incident transition"), "{}", s.status);
    assert_eq!(s.project, before);
    assert_selection(&s, &["c", "a"]);
    s.seek(0);
    s.paste();
    assert_eq!(s.selection_count(), 2);
    assert_eq!(
        s.selected_clip().unwrap().in_frame,
        SourceFrame::integer(14)
    );
    assert_eq!(s.project.find_transition(&edge.id), Some(&edge));
    assert_eq!(
        s.project.transition_window(&edge.id).unwrap().start,
        Frame(16)
    );
    s.select_transition(&edge.id);
    assert_selection(&s, &[]);
}

#[test]
fn group_ripple_rejects_missing_duplicate_and_locked_selections_atomically() {
    let mut s = segments();
    let before = s.project.clone();
    for ids in [vec![], vec!["b", "b"], vec!["c", "missing"]] {
        let result = timeline::apply(
            &s.project,
            Edit::RippleDeleteClips {
                track: "track-1".into(),
                clips: ids.into_iter().map(String::from).collect(),
            },
        );
        assert!(result.is_err());
        assert_eq!(s.project, before);
    }
    s.project.tracks[0].locked = true;
    s.select(Some(selection("a")));
    s.select_range(selection("c"));
    s.seek(37);
    let locked = s.project.clone();
    s.delete_selected(true);
    assert_eq!(s.project, locked);
    assert_eq!(s.playhead, 37);
    assert!(!s.can_undo());
    assert_selection(&s, &["a", "b", "c"]);
}

#[test]
fn missing_secondary_media_and_group_overflow_never_paste_a_partial_selection() {
    let mut s = segments();
    let mut with_second_asset = s.project.clone();
    let id = AssetId::new("second").unwrap();
    with_second_asset.assets.insert(id.clone(), asset());
    with_second_asset.tracks[0].clips[0].asset_id = id;
    with_second_asset.tracks[0].clips[2].start = Frame(i64::MAX - 7);
    s.commit(with_second_asset.clone(), "Imported");
    s.select(Some(selection("c")));
    s.toggle_selection(selection("a"));
    s.copy();
    s.undo();
    assert!(!s.can_paste());
    s.paste();
    assert!(s.can_redo());
    assert_eq!(s.project.tracks[0].clips.len(), 4);
    s.redo();
    assert!(s.can_paste());
    s.seek(i64::MAX - 7);
    let stamp = s.gesture_stamp();
    s.paste();
    assert!(s.status.contains("overflow"), "{}", s.status);
    assert_eq!(s.gesture_stamp(), stamp);
    assert_eq!(s.project, with_second_asset);
    assert_selection(&s, &["a", "c"]);
}

#[test]
fn large_range_can_be_cut_and_pasted_as_one_edit_beyond_batch_limit() {
    let mut s = segments();
    let sample = s.project.tracks[0].clips[1].clone();
    s.project.tracks[0].clips = (0..300)
        .map(|i| Clip {
            id: format!("c{i}"),
            start: Frame(i * 7),
            ..sample.clone()
        })
        .collect();
    let before = s.project.clone();
    s.select(Some(selection("c0")));
    s.select_range(selection("c299"));
    s.cut();
    assert!(s.project.tracks[0].clips.is_empty(), "{}", s.status);
    s.paste();
    assert_eq!(s.selection_count(), 300, "{}", s.status);
    assert_eq!(s.project.duration(), before.duration());
    s.undo();
    assert!(s.project.tracks[0].clips.is_empty());
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.selection_count(), 300);
}

#[test]
fn group_move_handles_offscreen_ranges_beyond_the_batch_limit() {
    let mut s = segments();
    let sample = s.project.tracks[0].clips[1].clone();
    s.project.tracks[0].clips = (0..300)
        .rev()
        .map(|i| Clip {
            id: format!("c{i}"),
            start: Frame(31 + i * 7),
            ..sample.clone()
        })
        .collect();
    s.select(Some(selection("c299")));
    s.select_range(selection("c0"));
    let before = s.project.clone();
    s.edit(Edit::MoveClips {
        track: "track-1".into(),
        clips: before.tracks[0]
            .clips
            .iter()
            .map(|c| c.id.clone())
            .collect(),
        destination: "track-1".into(),
        start: Frame(0),
    });
    assert_eq!(s.selection_count(), 300, "{}", s.status);
    for c in &s.project.tracks[0].clips {
        assert_eq!(c.start.0 + 31, before.find_clip(&c.id).unwrap().1.start.0);
    }
    s.undo();
    assert_eq!(s.project, before);
    assert!(!s.can_undo());
}

#[test]
fn group_move_rejects_a_bad_member_or_destination_atomically() {
    let mut s = segments();
    s.select(Some(selection("a")));
    s.toggle_selection(selection("c"));
    let request = |other: &str, dest: &str, start| Edit::MoveClips {
        track: "track-1".into(),
        clips: vec!["a".into(), other.into()],
        destination: dest.into(),
        start: Frame(start),
    };
    let before = s.project.clone();
    for edit in [
        request("a", "track-1", 0),
        request("missing", "track-1", 0),
        request("c", "track-2", 0),
        request("c", "track-1", -1),
        request("c", "track-1", i64::MAX - 10),
    ] {
        s.edit(edit);
        assert_eq!(s.project, before);
        assert!(!s.can_undo());
        assert_selection(&s, &["c", "a"]);
    }
    s.project.tracks[0].locked = true;
    let locked = s.project.clone();
    s.edit(request("c", "track-1", 0));
    assert_eq!(s.project, locked);
    assert!(!s.can_undo());
    s.project.tracks[0].locked = false;
    s.edit(Edit::Move {
        clip: "b".into(),
        track: "track-1".into(),
        start: Frame(12),
    });
    s.select(Some(selection("a")));
    s.add_crossfade(Frame(2));
    let pair = s.project.clone();
    assert_eq!(pair.transitions.len(), 1);
    s.edit(request("c", "track-1", 0));
    assert_eq!(s.project, pair);
    assert!(s.status.contains("incident transition"), "{}", s.status);
}
