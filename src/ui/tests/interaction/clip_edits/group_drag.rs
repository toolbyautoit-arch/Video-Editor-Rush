use super::*;

fn assert_position(e: &PointerEditor, id: &str, start: i64) {
    let studio = &e.app.studio;
    assert_eq!(
        studio.project.find_clip(id).unwrap().1.start,
        Frame(start),
        "{id}: {}",
        studio.status
    );
}

#[test]
fn drag_any_member_to_zero_keeps_the_whole_selection_and_one_undo() {
    for (grab, snap) in [(45, false), (80, true), (149, true)] {
        let mut app = three_clips();
        app.timeline.snapping = snap;
        app.studio.project.tracks[0].clips.reverse();
        let mut e = PointerEditor::new(app);
        e.select_at(e.video_point(125), egui::Modifiers::SHIFT);
        let before = e.app.studio.project.clone();
        let stamp = e.app.studio.gesture_stamp();
        let head = e.app.studio.playhead;
        e.press(e.video_point(grab));
        e.move_to(e.video_point(grab - 30));
        assert_eq!(e.app.studio.gesture_stamp(), stamp);
        assert_eq!(e.app.studio.project, before);
        assert_eq!(e.app.studio.selection_count(), 3);
        for frame in [15, 55, 100] {
            let pos = e.video_point(frame);
            assert!(
                find_shape(&e.output, &|s| match s {
                    egui::Shape::Rect(r)
                        if r.rect.contains(pos)
                            && r.stroke == egui::Stroke::new(2.0_f32, AMBER) =>
                        Some(r.rect),
                    _ => None,
                })
                .is_some(),
                "missing drag preview at {frame}"
            );
        }
        // Overshoot onto the track header. The leftmost clip clamps at zero.
        e.release(e.video_point(-5));
        let moved = e.app.studio.project.clone();
        for clip in &before.tracks[0].clips {
            let mut expected = clip.clone();
            expected.start.0 -= 30;
            assert_eq!(moved.find_clip(&clip.id).unwrap().1, &expected);
            assert!(e.app.studio.is_selected(&clip.id));
        }
        assert_eq!(e.app.studio.playhead, head);
        e.ctrl(Key::Z);
        assert_eq!(e.app.studio.project, before);
        assert_eq!(e.app.studio.selection_count(), 3);
        e.ctrl(Key::Y);
        assert_eq!(e.app.studio.project, moved);
        assert_eq!(e.app.studio.selection_count(), 3);
    }
}

#[test]
fn occupied_zero_reorders_runs_and_carries_their_internal_gap_once() {
    for gap in [0, 12] {
        let mut app = three_clips();
        let track = &mut app.studio.project.tracks[0];
        for c in &mut track.clips {
            c.start.0 -= 30;
            if c.id == "last" {
                c.start.0 += gap;
            }
        }
        let mut end = track.clips[0].clone();
        end.id = "tail".into();
        end.start = Frame(120 + gap);
        track.clips.insert(0, end);
        let mut e = PointerEditor::new(app);
        e.select_at(e.video_point(50), egui::Modifiers::NONE);
        e.select_at(e.video_point(100 + gap), egui::Modifiers::CTRL);
        let before = e.app.studio.project.clone();
        e.press(e.video_point(100 + gap));
        e.move_to(e.video_point(80));
        e.release(e.video_point(0));
        assert_position(&e, "middle", 0);
        assert_position(&e, "last", 50 + gap);
        assert_position(&e, "test-clip", 90 + gap);
        assert_position(&e, "tail", 120 + gap);
        assert_eq!(e.app.studio.project.duration(), before.duration());
        assert_eq!(e.app.studio.selection_count(), 2);
        e.ctrl(Key::Z);
        assert_eq!(e.app.studio.project, before);
    }
}

#[test]
fn disjoint_group_moves_without_overwriting_unselected_clip_and_rejects_overlap() {
    let mut app = three_clips();
    app.timeline.snapping = false;
    app.studio.project.tracks[0].clips[2].start = Frame(150);
    let mut e = PointerEditor::new(app);
    e.select_at(e.video_point(165), egui::Modifiers::CTRL);
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.press(e.video_point(45));
    e.move_to(e.video_point(71));
    e.release(e.video_point(71));
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
    e.press(e.video_point(165));
    e.move_to(e.video_point(150));
    e.release(e.video_point(0));
    assert_position(&e, "test-clip", 0);
    assert_position(&e, "middle", 60);
    assert_position(&e, "last", 120);
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn snap_uses_whole_group_and_single_click_can_still_select_just_one() {
    let mut app = three_clips();
    app.studio.project.tracks[0].clips[2].start = Frame(180);
    let mut e = PointerEditor::new(app);
    e.select_at(e.video_point(80), egui::Modifiers::CTRL);
    e.press(e.video_point(45));
    e.move_to(e.video_point(111));
    e.release(e.video_point(118));
    assert_position(&e, "test-clip", 100);
    assert_position(&e, "middle", 130);
    assert_position(&e, "last", 180);
    e.select_at(e.video_point(141), egui::Modifiers::NONE);
    assert_eq!(e.app.studio.selection_count(), 1);
    assert!(e.app.studio.is_selected("middle"));
}

#[test]
fn group_cross_row_move_obeys_locks_and_keeps_the_paste_target_in_sync() {
    for locked in [true, false] {
        let mut app = three_clips();
        app.studio.add_track(TrackKind::Video);
        let destination = app.studio.selected_track.clone();
        app.studio.project.tracks.last_mut().unwrap().locked = locked;
        let mut e = PointerEditor::new(app);
        e.select_at(e.video_point(45), egui::Modifiers::NONE);
        e.select_at(e.video_point(125), egui::Modifiers::CTRL);
        let before = e.app.studio.project.clone();
        let stamp = e.app.studio.gesture_stamp();
        e.press(e.video_point(125));
        let drop = egui::pos2(e.video_point(0).x, e.ruler().bottom() + 27.5);
        e.move_to(drop);
        e.release(drop);
        if locked {
            assert_eq!(e.app.studio.project, before);
            assert_eq!(e.app.studio.gesture_stamp(), stamp);
        } else {
            assert_eq!(e.app.studio.selected_track, destination);
            assert_eq!(
                e.app
                    .studio
                    .project
                    .track(&destination)
                    .unwrap()
                    .clips
                    .len(),
                2
            );
            assert_position(&e, "test-clip", 0);
            assert_position(&e, "last", 80);
            assert_position(&e, "middle", 60);
            e.ctrl(Key::Z);
            assert_eq!(e.app.studio.project, before);
        }
        assert_eq!(e.app.studio.selected_track, "track-1");
        assert_eq!(e.app.studio.selection_count(), 2);
    }
}
