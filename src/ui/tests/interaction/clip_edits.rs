use super::*;
use egui::Key;

mod audio_drop;
mod group_drag;

impl PointerEditor {
    fn select_at(&mut self, pos: egui::Pos2, modifiers: egui::Modifiers) {
        self.frame_with_modifiers(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                },
            ],
            modifiers,
        );
        // A quick modifier chord can end before the mouse button is up.
        self.release(pos);
        self.frame(vec![]);
    }

    fn clip_menu(&mut self, frame: i64) {
        let pos = self.video_point(frame);
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        self.frame(vec![]);
        assert!(self.app.timeline.track_context.is_some());
    }

    fn ctrl(&mut self, key: Key) {
        // On Windows egui reports Ctrl as both the physical and command modifier.
        self.chord(key, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    }

    fn chord(&mut self, key: Key, modifiers: egui::Modifiers) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame_with_modifiers(vec![event(true), event(false)], modifiers);
    }
}

fn three_clips() -> DesktopApp {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    for (clip, at, right_id) in [("test-clip", 60, "middle"), ("middle", 110, "last")] {
        app.studio.edit(Edit::Split {
            clip: clip.into(),
            at: Frame(at),
            right_id: right_id.into(),
        });
    }
    assert_eq!(app.studio.project.tracks[0].clips.len(), 3);
    app
}

fn select_last_with_shortcut(e: &mut PointerEditor, key: Key, same_frame_press: bool) {
    let modifiers = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    let pos = e.video_point(125);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let mut events = vec![egui::Event::PointerMoved(pos), button(true)];
    if !same_frame_press {
        e.frame_with_modifiers(std::mem::take(&mut events), modifiers);
    }
    events.push(button(false));
    if same_frame_press {
        events.push(match key {
            Key::C => egui::Event::Copy,
            Key::X => egui::Event::Cut,
            _ => unreachable!(),
        });
    } else {
        events.push(egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        });
    }
    e.frame_with_modifiers(events, modifiers);
}

#[test]
fn copy_on_selection_release_uses_the_new_group() {
    for same_frame_press in [false, true] {
        let mut e = PointerEditor::new(three_clips());
        select_last_with_shortcut(&mut e, Key::C, same_frame_press);
        assert_eq!(e.app.studio.selection_count(), 2);
        e.ctrl(Key::V);
        assert_eq!(e.app.studio.project.tracks[0].clips.len(), 5);
        assert_eq!(e.app.studio.selection_count(), 2);
    }
}

#[test]
fn cut_on_selection_release_uses_the_new_group_and_respects_locks() {
    for same_frame_press in [true, false] {
        for locked in [false, true] {
            let mut app = three_clips();
            app.studio.project.tracks[0].locked = locked;
            let before = app.studio.project.clone();
            let mut e = PointerEditor::new(app);
            select_last_with_shortcut(&mut e, Key::X, same_frame_press);
            if locked {
                assert!(!e.app.studio.can_paste());
            } else {
                let remaining = &e.app.studio.project.tracks[0].clips;
                assert_eq!(remaining.len(), 1);
                assert_eq!(remaining[0].id, "middle");
                e.ctrl(Key::Z);
            }
            assert_eq!(e.app.studio.project, before);
            assert_eq!(e.app.studio.selection_count(), 2);
        }
    }
}

#[test]
fn paste_on_click_release_uses_the_clicked_track_and_frame() {
    let modifiers = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    for paste in [
        egui::Event::Paste("clipboard text".into()),
        egui::Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers,
        },
    ] {
        let mut app = three_clips();
        app.studio.add_track(TrackKind::Video);
        let destination = app.studio.selected_track.clone();
        let before = app.studio.project.clone();
        let mut e = PointerEditor::new(app);
        e.select_at(e.video_point(45), egui::Modifiers::NONE);
        e.select_at(e.video_point(125), egui::Modifiers::CTRL);
        e.ctrl(Key::C);
        let pos = egui::pos2(e.video_point(85).x, e.ruler().bottom() + 27.5);
        e.press(pos);
        e.frame_with_modifiers(vec![pointer_button(pos, false), paste], modifiers);
        let project = &e.app.studio.project;
        assert_eq!(project.track("track-1"), before.track("track-1"));
        let mut starts: Vec<_> = project
            .track(&destination)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.start.0)
            .collect();
        starts.sort_unstable();
        assert_eq!(starts, [85, 115]);
        e.ctrl(Key::Z);
        assert_eq!(e.app.studio.project, before);
    }
}

#[test]
fn paste_on_track_title_release_never_edits_the_previous_track() {
    for same_frame_press in [false, true] {
        for locked in [false, true] {
            let mut app = three_clips();
            app.studio.add_track(TrackKind::Video);
            let track = app.studio.project.tracks.last_mut().unwrap();
            track.locked = locked;
            let name = track.name.clone();
            let destination = track.id.clone();
            let before = app.studio.project.clone();
            let mut e = PointerEditor::new(app);
            e.select_at(e.video_point(45), egui::Modifiers::NONE);
            e.select_at(e.video_point(125), egui::Modifiers::CTRL);
            e.ctrl(Key::C);
            let pos = e.label_rect(&name).center();
            let mut events = vec![egui::Event::PointerMoved(pos), pointer_button(pos, true)];
            if !same_frame_press {
                e.frame(std::mem::take(&mut events));
            }
            events.extend([
                pointer_button(pos, false),
                egui::Event::Paste("text".into()),
            ]);
            e.frame_with_modifiers(events, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
            assert_eq!(e.app.studio.selected_track, destination);
            assert_eq!(e.app.studio.project.tracks[0], before.tracks[0]);
            if !locked {
                assert_eq!(e.app.studio.selection_count(), 2);
                assert_eq!(e.app.studio.selected_clip().unwrap().start, Frame(45));
                e.ctrl(Key::Z);
            }
            assert_eq!(e.app.studio.project, before);
        }
    }
}

#[test]
fn paste_on_clip_release_uses_plain_press_even_if_ctrl_is_now_down() {
    let mut e = PointerEditor::new(three_clips());
    e.select_at(e.video_point(45), egui::Modifiers::NONE);
    e.select_at(e.video_point(125), egui::Modifiers::CTRL);
    e.ctrl(Key::C);
    let before = e.app.studio.project.clone();
    let pos = e.video_point(85);
    e.press(pos);
    e.frame_with_modifiers(
        vec![
            pointer_button(pos, false),
            egui::Event::Paste("text".into()),
        ],
        egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
    );
    assert_eq!(e.app.studio.selected_clip().unwrap().start, Frame(85));
    assert_eq!(e.app.studio.selection_count(), 2);
    assert_eq!(e.app.studio.project.tracks[0].clips.len(), 6);
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn paste_after_clicking_past_the_end_appends_without_splitting_the_last_frame() {
    let mut e = PointerEditor::new(three_clips());
    e.select_at(e.video_point(125), egui::Modifiers::CTRL);
    e.ctrl(Key::C);
    let before = e.app.studio.project.clone();
    e.select_at(e.video_point(200), egui::Modifiers::NONE);
    e.ctrl(Key::V);
    assert_eq!(e.app.studio.selected_clip().unwrap().start, Frame(150));
    assert_eq!(e.app.studio.project.tracks[0].clips.len(), 5);
    assert_eq!(
        e.app.studio.project.find_clip("last").unwrap().1,
        before.find_clip("last").unwrap().1
    );
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn cut_after_drag_release_does_not_remove_the_group() {
    let mut e = PointerEditor::new(three_clips());
    e.select_at(e.video_point(125), egui::Modifiers::CTRL);
    let before = e.app.studio.project.clone();
    e.press(e.video_point(45));
    let pos = e.video_point(185);
    e.move_to(pos);
    e.frame(vec![pointer_button(pos, false), egui::Event::Cut]);
    assert_eq!(
        e.app.studio.project.find_clip("test-clip").unwrap().1.start,
        Frame(170)
    );
    assert_eq!(
        e.app.studio.project.find_clip("last").unwrap().1.start,
        Frame(250)
    );
    assert_eq!(e.app.studio.selection_count(), 2);
    assert!(!e.app.studio.can_paste());
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn text_focus_at_start_of_click_keeps_cut_out_of_timeline() {
    let mut e = PointerEditor::new(three_clips());
    let before = e.app.studio.project.clone();
    let search = e.label_rect("Search media...").center();
    e.press(search);
    e.release(search);
    e.frame(vec![]);
    assert!(e.ctx.wants_keyboard_input());
    select_last_with_shortcut(&mut e, Key::X, true);
    assert_eq!(e.app.studio.project, before);
    assert!(!e.app.studio.can_paste());
}

#[test]
fn ctrl_click_highlights_separate_clips_and_pastes_in_order_in_one_edit() {
    let mut e = PointerEditor::new(three_clips());
    e.select_at(e.video_point(125), egui::Modifiers::NONE);
    // The end of the first clip is also in the next clip's expanded trim band.
    e.select_at(
        e.video_point(59),
        egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
    );
    assert_eq!(e.app.studio.playhead, 125);
    assert_eq!(e.app.studio.selection_count(), 2);
    e.label_rect("2 clips selected");
    for (frame, expected) in [(45, true), (80, false), (125, true)] {
        let point = e.video_point(frame);
        let highlight = find_shape(&e.output, &|s| match s {
            egui::Shape::Rect(r)
                if r.rect.contains(point)
                    && r.stroke == egui::Stroke::new(2.0_f32, TEAL)
                    && r.stroke_kind == egui::StrokeKind::Inside =>
            {
                Some(r.rect)
            }
            _ => None,
        });
        assert_eq!(highlight.is_some(), expected, "frame {frame}");
    }
    let before = e.app.studio.project.clone();
    e.ctrl(Key::C);
    e.frame(vec![plain_press(Key::Home)]);
    e.ctrl(Key::V);
    let studio = &e.app.studio;
    let mut clips: Vec<_> = studio.project.tracks[0].clips.iter().collect();
    clips.sort_by_key(|clip| clip.start);
    assert_eq!(clips.len(), 5, "{}", studio.status);
    for (copy, source, start) in [(clips[0], "test-clip", 0), (clips[1], "last", 30)] {
        let mut expected = before.find_clip(source).unwrap().1.clone();
        assert!(studio.is_selected(&copy.id));
        assert!(before.find_clip(&copy.id).is_none());
        expected.id.clone_from(&copy.id);
        expected.start = Frame(start);
        assert_eq!(copy, &expected);
    }
    assert_eq!(clips[2].start, Frame(70));
    let pasted = studio.project.clone();
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
    assert!(e.app.studio.is_selected("test-clip") && e.app.studio.is_selected("last"));
    e.ctrl(Key::Y);
    assert_eq!(e.app.studio.project, pasted);
    assert_eq!(e.app.studio.selection_count(), 2);
}

#[test]
fn shift_range_includes_offscreen_anchor_and_ctrl_toggle_removes_members() {
    let mut app = three_clips();
    app.studio.edit(Edit::Move {
        clip: "last".into(),
        track: "track-1".into(),
        start: Frame(4000),
    });
    app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "last".into(),
    }));
    let mut e = PointerEditor::new(app);
    assert!(e.video_point(4000).x > 1280.0);
    e.select_at(e.video_point(45), egui::Modifiers::SHIFT);
    assert_eq!(e.app.studio.selection_count(), 3);
    e.select_at(e.video_point(80), egui::Modifiers::SHIFT);
    assert_eq!(e.app.studio.selection_count(), 2);
    assert!(!e.app.studio.is_selected("test-clip"));
    e.select_at(e.video_point(80), egui::Modifiers::CTRL);
    assert_eq!(e.app.studio.selection_count(), 1);
    assert!(e.app.studio.is_selected("last"));
    e.select_at(e.video_point(45), egui::Modifiers::NONE);
    assert!(e.app.studio.is_selected("test-clip"));
    e.select_at(e.video_point(45), egui::Modifiers::CTRL);
    assert_eq!(e.app.studio.selection_count(), 0);
}

#[test]
fn group_blocks_split_and_new_modifier_drag_but_ctrl_x_cuts_all() {
    let mut e = PointerEditor::new(three_clips());
    let before = e.app.studio.project.clone();
    e.select_at(e.video_point(125), egui::Modifiers::CTRL);
    let head = e.app.studio.playhead;
    assert!(!e.app.selected_unlocked() && !e.app.selected_effects_unlocked());
    e.chord(Key::S, egui::Modifiers::NONE);
    for modifiers in [egui::Modifiers::CTRL, egui::Modifiers::SHIFT] {
        let pos = e.video_point(80);
        e.frame_with_modifiers(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                },
            ],
            modifiers,
        );
        e.move_to(e.video_point(200));
        e.release(e.video_point(200));
        assert!(e.app.timeline.drag.is_none());
        assert_eq!(e.app.studio.selection_count(), 2);
        assert_eq!(e.app.studio.playhead, head);
    }
    assert_eq!(e.app.studio.project, before);
    e.ctrl(Key::X);
    let remaining = &e.app.studio.project.tracks[0].clips;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, "middle");
    assert_eq!(remaining[0].start, Frame(30));
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.selection_count(), 2);
}

#[test]
fn right_click_copy_uses_group_only_when_clicked_clip_belongs_to_it() {
    for (frame, count) in [(45, 2), (80, 1)] {
        let mut e = PointerEditor::new(three_clips());
        e.select_at(e.video_point(125), egui::Modifiers::CTRL);
        e.clip_menu(frame);
        assert_eq!(e.app.studio.selection_count(), 2);
        e.click_label("Copy");
        assert_eq!(e.app.studio.selection_count(), count);
        e.ctrl(Key::V);
        assert_eq!(e.app.studio.project.tracks[0].clips.len(), 3 + count);
        assert_eq!(e.app.studio.selection_count(), count);
    }
}

#[test]
fn right_click_group_cut_checks_lock_and_disables_individual_edits() {
    for (locked, action) in [(false, "Lift"), (true, "Cut"), (false, "Cut")] {
        let mut app = three_clips();
        app.studio.project.tracks[0].locked = locked;
        let before = app.studio.project.clone();
        let mut e = PointerEditor::new(app);
        e.select_at(e.video_point(125), egui::Modifiers::CTRL);
        e.clip_menu(45);
        e.click_label(action);
        if locked || action == "Lift" {
            assert_eq!(e.app.studio.project, before);
            assert!(!e.app.studio.can_paste());
            assert_eq!(e.app.studio.selection_count(), 2);
        } else {
            assert!(e.app.studio.can_paste());
            assert_eq!(e.app.studio.project.tracks[0].clips.len(), 1);
            e.ctrl(Key::Z);
            assert_eq!(e.app.studio.project, before);
        }
    }
}

fn check_body_drag(id: &str, delta: i64, snap: bool, expected_start: Option<i64>) {
    let mut app = adjacent_follower();
    let joined = app.studio.project.clone();
    // B [30, 60), C [100, 160): 40 frames to close, at two pixels per frame.
    app.studio.edit(Edit::Move {
        clip: "C".into(),
        track: "track-1".into(),
        start: Frame(100),
    });
    app.timeline.snapping = true;
    let mut editor = PointerEditor::new(app);
    if !snap {
        editor.click_label("Snap");
    }
    assert_eq!(editor.app.timeline.snapping, snap);

    let before = editor.app.studio.project.clone();
    let stamp = editor.app.studio.gesture_stamp();
    let moving = before.find_clip(id).unwrap().1;
    let center = moving.start.0 + moving.duration().unwrap().0 / 2;
    editor.press(editor.video_point(center));
    editor.move_to(editor.video_point(center + 20 * delta.signum()));
    assert_eq!(editor.app.studio.selected_clip().unwrap().id, id);
    assert!(editor.app.timeline.drag.is_some());
    assert_eq!(editor.app.studio.project, before, "preview is not an edit");
    assert_eq!(editor.app.studio.gesture_stamp(), stamp);

    // Only the button-up event carries the final coordinate, not the last move.
    editor.release(editor.video_point(center + delta));
    assert!(editor.app.timeline.drag.is_none());
    let project = &editor.app.studio.project;
    crate::timeline::validate(project).unwrap();
    if let Some(start) = expected_start {
        let (track, moved) = project.find_clip(id).unwrap();
        assert_eq!(track.id, "track-1");
        assert_eq!(track.clips.len(), 2);
        let mut expected = moving.clone();
        expected.start = Frame(start);
        assert_eq!(
            moved.start, expected.start,
            "{id} delta {delta}: {}",
            editor.app.studio.status
        );
        assert_eq!(
            moved, &expected,
            "body movement should preserve source and effects"
        );
        let neighbor = if id == "B" { "C" } else { "B" };
        assert_eq!(
            project.find_clip(neighbor).unwrap().1,
            before.find_clip(neighbor).unwrap().1
        );
        editor.ctrl(Key::Z);
        assert_eq!(
            editor.app.studio.project, before,
            "one undo restores the gap"
        );
    } else {
        assert_eq!(
            project, &before,
            "unsafe drop of {id} by {delta} must be rejected"
        );
        assert_eq!(editor.app.studio.gesture_stamp(), stamp);
    }
    editor.ctrl(Key::Z);
    assert_eq!(
        editor.app.studio.project, joined,
        "next undo must reach the setup move"
    );
}

#[test]
fn moving_end_snaps_to_neighbor_start_across_small_gap() {
    check_body_drag("B", 38, true, Some(70));
}

#[test]
fn moving_end_snaps_back_to_neighbor_start_after_overshoot() {
    check_body_drag("B", 42, true, Some(70));
}

#[test]
fn moving_start_snaps_to_neighbor_end_across_small_gap() {
    check_body_drag("C", -38, true, Some(60));
}

#[test]
fn moving_start_snaps_back_to_neighbor_end_after_overshoot() {
    check_body_drag("C", -42, true, Some(60));
}

#[test]
fn cross_row_drag_prefers_destination_join_over_closer_source_guide_and_undo_restores_both() {
    let mut app = adjacent_follower();
    app.timeline.snapping = true;
    app.studio.add_track(TrackKind::Video);
    let destination = app.studio.selected_track.clone();
    let mut target = app.studio.project.find_clip("C").unwrap().1.clone();
    target.id = "D".into();
    target.start = Frame(155);
    app.studio.edit(Edit::Insert {
        track: destination.clone(),
        clip: target,
    });
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);

    // Start dragging B on its own row, then change only the row. At [121, 151),
    // C's end (120) is closer than D's start (155), but D is the local join.
    editor.press(editor.video_point(45));
    let source = editor.video_point(136);
    editor.move_to(source);
    assert_eq!(editor.app.studio.selected_clip().unwrap().id, "B");
    // Newly appended tracks render at the top, directly below the ruler.
    let drop = egui::pos2(source.x, editor.ruler().bottom() + 27.5);
    editor.move_to(drop);
    assert_eq!(
        editor.app.studio.project, before,
        "preview must not edit either row"
    );
    editor.release(drop);

    let project = &editor.app.studio.project;
    let (track, moved) = project.find_clip("B").unwrap();
    assert_eq!(track.id, destination, "{}", editor.app.studio.status);
    assert_eq!(moved.start, Frame(125));
    assert_eq!(
        moved.end().unwrap(),
        project.find_clip("D").unwrap().1.start
    );
    for id in ["C", "D"] {
        assert_eq!(
            project.find_clip(id).unwrap().1,
            before.find_clip(id).unwrap().1
        );
    }
    crate::timeline::validate(project).unwrap();
    editor.ctrl(Key::Z);
    assert_eq!(
        editor.app.studio.project, before,
        "one undo restores both rows"
    );
}

#[test]
fn snap_disabled_keeps_small_gaps_and_rejects_overshoots() {
    check_body_drag("B", 38, false, Some(68));
    check_body_drag("C", -38, false, Some(62));
    check_body_drag("B", 42, false, None);
    check_body_drag("C", -42, false, None);
}

#[test]
fn large_overlaps_leave_both_clips_and_history_untouched() {
    check_body_drag("B", 56, true, None);
    check_body_drag("C", -56, true, None);
}

#[test]
fn split_copy_home_paste_at_occupied_zero_and_undo_through_shortcuts() {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.studio.edit(Edit::Move {
        clip: "test-clip".into(),
        track: "track-1".into(),
        start: Frame(0),
    });
    let mut editor = PointerEditor::new(app);
    let before = editor.app.studio.project.clone();
    let pos = editor.video_point(45);
    editor.press(pos);
    editor.release(pos);
    assert_eq!(editor.app.studio.playhead, 45);
    editor.frame(vec![plain_press(Key::S)]);
    let split = editor.app.studio.project.clone();
    let halves = &split.track("track-1").unwrap().clips;
    assert_eq!(halves.len(), 2);
    assert_eq!(
        split.find_clip("test-clip").unwrap().1.end().unwrap(),
        Frame(45)
    );

    let mut copied = editor.app.studio.selected_clip().unwrap().clone();
    editor.ctrl(Key::C);
    assert!(editor.app.studio.can_paste());
    editor.frame(vec![plain_press(Key::Home)]);
    assert_eq!(editor.app.studio.playhead, 0);
    assert_eq!(editor.app.studio.project, split);
    editor.ctrl(Key::V);

    let project = &editor.app.studio.project;
    assert_eq!(
        project.track("track-1").unwrap().clips.len(),
        3,
        "{}",
        editor.app.studio.status
    );
    let pasted = editor.app.studio.selected_clip().unwrap();
    assert!(split.find_clip(&pasted.id).is_none());
    copied.id.clone_from(&pasted.id);
    copied.start = Frame(0);
    assert_eq!(pasted, &copied);
    for original in halves {
        let mut shifted = original.clone();
        shifted.start.0 += copied.duration().unwrap().0;
        assert_eq!(project.find_clip(&original.id).unwrap().1, &shifted);
    }
    crate::timeline::validate(project).unwrap();
    editor.ctrl(Key::Z);
    assert_eq!(editor.app.studio.project, split, "paste is one edit");
    editor.ctrl(Key::Z);
    assert_eq!(
        editor.app.studio.project, before,
        "split is the previous edit"
    );
}
