//! Native egui pointer-event regressions: no synthetic payloads or direct gesture commits.
use super::*;

mod clip_edits;
mod ripple;
mod zoom;

struct PointerEditor {
    app: DesktopApp,
    ctx: egui::Context,
    time: f64,
    output: egui::FullOutput,
}
impl PointerEditor {
    fn new(app: DesktopApp) -> Self {
        let mut editor = Self {
            app,
            ctx: egui::Context::default(),
            time: 0.0,
            output: Default::default(),
        };
        editor.frame(vec![]);
        editor.frame(vec![]); // Let resizable native panels settle before locating rendered widgets.
        editor
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.frame_with_modifiers(events, egui::Modifiers::NONE);
    }
    fn frame_with_modifiers(&mut self, events: Vec<egui::Event>, modifiers: egui::Modifiers) {
        self.time += 1.0 / 60.0;
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(self.time),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
    }
    fn press(&mut self, pos: egui::Pos2) {
        self.frame(vec![
            egui::Event::PointerMoved(pos),
            pointer_button(pos, true),
        ]);
    }
    fn move_to(&mut self, pos: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos)]);
    }
    fn release(&mut self, pos: egui::Pos2) {
        self.frame(vec![pointer_button(pos, false)]);
    }
    fn source_row(&self) -> egui::Rect {
        find_shape(&self.output, &|shape| match shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("VID  clip.mp4") => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("actual media source button is rendered")
    }
    fn ruler(&self) -> egui::Rect {
        let normal = crate::ui::PANEL;
        let disabled = normal.gamma_multiply(self.ctx.style().visuals.disabled_alpha());
        find_shape(&self.output, &|shape| match shape {
            egui::Shape::Rect(rect)
                if (rect.fill == normal || rect.fill == disabled) && rect.rect.height() == 27.0 =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .expect("actual timeline ruler is rendered")
    }
    fn video_point(&self, frame: i64) -> egui::Pos2 {
        let ruler = self.ruler();
        let row = self
            .app
            .studio
            .project
            .tracks
            .iter()
            .rev()
            .position(|t| t.id == "track-1")
            .unwrap();
        egui::pos2(
            ruler.left() + frame as f32 * self.app.timeline.zoom,
            ruler.bottom()
                + (row + self.app.studio.project.subtitle_tracks.len()) as f32 * 55.0
                + 27.5,
        )
    }
}
fn plain_press(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}
#[test]
fn s_then_x_ripples_the_selected_half_and_undo_restores_each_edit() {
    let mut editor = PointerEditor::new(adjacent_follower());
    editor.app.studio.seek(45);
    let before = editor.app.studio.project.clone();
    editor.frame(vec![plain_press(egui::Key::S)]);
    let split = editor.app.studio.project.clone();
    let selected = editor.app.studio.selected_clip().unwrap().id.clone();
    assert_eq!(split.find_clip("B").unwrap().1.end().unwrap(), Frame(45));
    editor.frame(vec![plain_press(egui::Key::X)]);
    let project = &editor.app.studio.project;
    assert!(project.find_clip(&selected).is_none());
    assert_eq!(project.find_clip("C").unwrap().1.start, Frame(45));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, split);
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn typing_x_in_media_search_leaves_selected_clip_intact() {
    let mut editor = PointerEditor::new(populated());
    let before = editor.app.studio.project.clone();
    let pos = editor.label_rect("Search media...").center();
    editor.press(pos);
    editor.release(pos);
    editor.frame(vec![]);
    assert!(editor.ctx.wants_keyboard_input());
    assert!(editor.app.studio.selected_clip().is_some());
    editor.frame(vec![
        plain_press(egui::Key::X),
        egui::Event::Text("x".into()),
    ]);
    assert_eq!(editor.app.search, "x");
    assert_eq!(editor.app.studio.project, before);
}
fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
fn find_shape(
    output: &egui::FullOutput,
    find: &impl Fn(&egui::Shape) -> Option<egui::Rect>,
) -> Option<egui::Rect> {
    fn visit(
        shape: &egui::Shape,
        find: &impl Fn(&egui::Shape) -> Option<egui::Rect>,
    ) -> Option<egui::Rect> {
        find(shape).or_else(|| {
            if let egui::Shape::Vec(shapes) = shape {
                shapes.iter().find_map(|s| visit(s, find))
            } else {
                None
            }
        })
    }
    output.shapes.iter().find_map(|s| visit(&s.shape, find))
}

#[test]
fn scrub_busy_preview_keeps_only_the_latest_target_until_idle_or_release() {
    let mut app = populated();
    app.seek_ui(5);
    for frame in 6..=125 {
        app.drag_seek_ui(frame);
        app.flush_drag_seek(true, true);
        assert_eq!(app.studio.playhead, 5);
        assert_eq!(app.display_playhead(), frame);
    }
    // Completion while the pointer stays down must not require another move.
    app.flush_drag_seek(true, false);
    assert_eq!(app.studio.playhead, 125);
    app.drag_seek_ui(98);
    app.drag_seek_ui(23);
    app.flush_drag_seek(false, true);
    assert_eq!(app.studio.playhead, 23);
    assert!(app.deferred_seek.is_none());

    app.drag_seek_ui(34);
    app.seek_ui(63);
    app.flush_drag_seek(true, false);
    assert_eq!(
        app.display_playhead(),
        63,
        "ordinary seek supersedes a drag"
    );
}

#[test]
fn scrub_monitor_releases_at_the_last_position_without_another_change() {
    let mut e = PointerEditor::new(populated());
    let label = find_shape(&e.output, &|shape| match shape {
        egui::Shape::Text(t) if t.galley.text() == "150 frames" => {
            Some(t.galley.rect.translate(t.pos.to_vec2()))
        }
        _ => None,
    })
    .expect("project monitor slider label");
    let end = label.left_center() - egui::vec2(70.0, 0.0);
    e.press(end - egui::vec2(150.0, 0.0));
    let start = e.app.studio.playhead;
    e.move_to(end);
    let target = e.app.display_playhead();
    assert!(target > start);
    // Model a pending preview at a different frame on the release pass.
    e.app.studio.playhead = start;
    e.app.drag_seek_ui(target);
    e.release(end);
    assert_eq!(e.app.studio.playhead, target);
    assert!(e.app.deferred_seek.is_none());
}

#[test]
fn scrub_ruler_release_uses_the_final_pointer_even_beyond_the_origin() {
    let mut e = PointerEditor::new(populated());
    let origin = e.ruler().left_center();
    e.press(origin + egui::vec2(30.0, 0.0));
    e.move_to(origin + egui::vec2(90.0, 0.0));
    assert_eq!(e.app.studio.playhead, 50);
    e.release(origin - egui::vec2(8.0, 0.0));
    assert_eq!(e.app.studio.playhead, 0);
}

#[test]
fn media_bin_pointer_drag_inserts_exactly_one_clip_at_drop_frame() {
    let mut app = populated();
    app.studio.delete_selected(false);
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let source = editor.source_row().center();
    let drop = editor.video_point(75);
    editor.press(source);
    editor.move_to(source + egui::vec2(12.0, 0.0));
    editor.move_to(drop);
    assert_eq!(
        editor.app.studio.project, before,
        "hovering must not mutate the timeline"
    );
    editor.release(drop);
    let track = editor.app.studio.project.track("track-1").unwrap();
    assert_eq!(
        track.clips.len(),
        1,
        "native media-row drag must deliver one insertion"
    );
    assert_eq!(track.clips[0].start, Frame(75));
    assert_eq!(track.clips[0].asset_id.as_str(), "source-1");
    editor.frame(vec![]);
    assert_eq!(
        editor
            .app
            .studio
            .project
            .track("track-1")
            .unwrap()
            .clips
            .len(),
        1
    );
    editor.app.studio.undo();
    assert_eq!(
        editor.app.studio.project, before,
        "one undo removes precisely the drop"
    );
}
#[test]
fn coalesced_right_trim_uses_pressed_edge_and_full_motion() {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(150);
    editor.press(press);
    editor.move_to(press + egui::vec2(10.0, 0.0));
    assert_eq!(
        editor.app.studio.project, before,
        "drag preview must not create history"
    );
    editor.release(press + egui::vec2(10.0, 0.0));
    let clip = editor.app.studio.project.find_clip("test-clip").unwrap().1;
    assert_eq!(clip.start, Frame(30));
    assert_eq!(clip.out_frame, crate::timeline::SourceFrame::integer(125));
    assert_eq!(clip.end().unwrap(), Frame(155));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before, "one undo restores trim");
}
#[test]
fn coalesced_left_trim_keeps_press_mode_instead_of_moving_clip() {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(30);
    editor.press(press);
    editor.move_to(press + egui::vec2(10.0, 0.0));
    editor.release(press + egui::vec2(10.0, 0.0));
    let clip = editor.app.studio.project.find_clip("test-clip").unwrap().1;
    assert_eq!(clip.start, Frame(35));
    assert_eq!(clip.in_frame, crate::timeline::SourceFrame::integer(5));
    assert_eq!(clip.end().unwrap(), Frame(150));
    assert_eq!(clip.effects.offset, Frame(5));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn coalesced_body_move_includes_threshold_displacement() {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(75);
    editor.press(press);
    editor.move_to(press + egui::vec2(10.0, 0.0));
    editor.release(press + egui::vec2(10.0, 0.0));
    let clip = editor.app.studio.project.find_clip("test-clip").unwrap().1;
    assert_eq!(clip.start, Frame(35));
    assert_eq!(clip.in_frame, crate::timeline::SourceFrame::integer(0));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn narrow_clip_right_edge_remains_right_trim_after_fast_outward_motion() {
    let mut app = populated();
    app.timeline.zoom = 1.0;
    app.timeline.snapping = false;
    app.studio.edit(Edit::Trim {
        clip: "test-clip".into(),
        in_frame: crate::timeline::SourceFrame::integer(0),
        out_frame: crate::timeline::SourceFrame::integer(6),
        ripple: false,
    });
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(36);
    editor.press(press);
    editor.move_to(press + egui::vec2(10.0, 0.0));
    editor.release(press + egui::vec2(10.0, 0.0));
    let clip = editor.app.studio.project.find_clip("test-clip").unwrap().1;
    assert_eq!(clip.start, Frame(30));
    assert_eq!(clip.in_frame, crate::timeline::SourceFrame::integer(0));
    assert_eq!(clip.out_frame, crate::timeline::SourceFrame::integer(16));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn release_position_is_used_when_last_motion_and_release_are_coalesced() {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(75);
    editor.press(press);
    editor.move_to(press + egui::vec2(10.0, 0.0));
    let release = press + egui::vec2(20.0, 0.0);
    editor.frame(vec![
        egui::Event::PointerMoved(release),
        pointer_button(release, false),
    ]);
    assert_eq!(
        editor
            .app
            .studio
            .project
            .find_clip("test-clip")
            .unwrap()
            .1
            .start,
        Frame(40)
    );
}
fn adjacent_follower() -> DesktopApp {
    use crate::timeline::{Effects, SourceFrame};
    let mut app = populated();
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    app.studio.edit(Edit::Move {
        clip: "test-clip".into(),
        track: "track-1".into(),
        start: Frame(0),
    });
    app.studio.edit(Edit::Trim {
        clip: "test-clip".into(),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(60),
        ripple: false,
    });
    app.studio.edit(Edit::Split {
        clip: "test-clip".into(),
        at: Frame(30),
        right_id: "B".into(),
    });
    app.studio.edit(Edit::Remove {
        clip: "test-clip".into(),
        ripple: false,
    });
    let mut follower = app.studio.project.find_clip("B").unwrap().1.clone();
    follower.id = "C".into();
    follower.start = Frame(60);
    follower.in_frame = SourceFrame::integer(0);
    follower.out_frame = SourceFrame::integer(60);
    follower.effects = Effects::neutral(Frame(60));
    app.studio.edit(Edit::Insert {
        track: "track-1".into(),
        clip: follower,
    });
    app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "B".into(),
    }));
    let b = app.studio.selected_clip().unwrap();
    assert_eq!(
        (
            b.start,
            b.end().unwrap(),
            b.in_frame,
            b.out_frame,
            b.effects.offset
        ),
        (
            Frame(30),
            Frame(60),
            SourceFrame::integer(30),
            SourceFrame::integer(60),
            Frame(30)
        )
    );
    crate::timeline::validate(&app.studio.project).unwrap();
    app
}
#[test]
fn left_extension_beside_follower_keeps_right_edge_and_is_one_undo() {
    use crate::timeline::SourceFrame;
    let app = adjacent_follower();
    let before = app.studio.project.clone();
    let follower = before.find_clip("C").unwrap().1.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(30);
    let release = press - egui::vec2(10.0, 0.0);
    editor.press(press);
    editor.move_to(release);
    assert_eq!(editor.app.studio.project, before, "preview is not an edit");
    editor.release(release);
    let b = editor.app.studio.project.find_clip("B").unwrap().1;
    assert_eq!(
        b.start,
        Frame(25),
        "valid left extension beside C must commit: {}",
        editor.app.studio.status
    );
    assert_eq!(b.end().unwrap(), Frame(60));
    assert_eq!(b.in_frame, SourceFrame::integer(25));
    assert_eq!(b.out_frame, SourceFrame::integer(60));
    assert_eq!(b.effects.offset, Frame(25));
    assert_eq!(
        editor.app.studio.project.find_clip("C").unwrap().1,
        &follower
    );
    crate::timeline::validate(&editor.app.studio.project).unwrap();
    let extended = editor.app.studio.project.clone();
    editor.app.studio.undo();
    assert_eq!(
        editor.app.studio.project, before,
        "one undo must restore B and C exactly"
    );
    editor.app.studio.redo();
    assert_eq!(editor.app.studio.project, extended);
}
#[test]
fn left_contraction_beside_follower_also_keeps_right_edge_and_one_undo() {
    use crate::timeline::SourceFrame;
    let app = adjacent_follower();
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(30);
    let release = press + egui::vec2(10.0, 0.0);
    editor.press(press);
    editor.move_to(release);
    editor.release(release);
    let b = editor.app.studio.project.find_clip("B").unwrap().1;
    assert_eq!(b.start, Frame(35));
    assert_eq!(b.end().unwrap(), Frame(60));
    assert_eq!(b.in_frame, SourceFrame::integer(35));
    assert_eq!(b.effects.offset, Frame(35));
    assert_eq!(
        editor.app.studio.project.find_clip("C").unwrap().1,
        before.find_clip("C").unwrap().1
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn incident_clip_geometry_controls_are_disabled_before_domain_rejection() {
    let mut app = populated();
    app.studio
        .project
        .transitions
        .push(crate::timeline::Transition {
            id: "edge".into(),
            left_clip: "test-clip".into(),
            right_clip: "next".into(),
            duration: Frame(10),
            kind: crate::timeline::TransitionKind::Crossfade,
        });
    assert!(
        !app.selected_unlocked(),
        "split/lift/cut/speed and dragging must explain and reject incident geometry edits"
    );
}
#[test]
fn subtitle_track_and_crossfade_workflow_controls_are_real_widgets() {
    let app = populated();
    let editor = PointerEditor::new(app);
    for label in ["+ Subtitles", "Add crossfade…"] {
        assert!(
            find_shape(&editor.output, &|shape| match shape {
                egui::Shape::Text(text) if text.galley.text() == label =>
                    Some(text.galley.rect.translate(text.pos.to_vec2())),
                _ => None,
            })
            .is_some(),
            "missing actionable widget: {label}"
        );
    }
}
impl PointerEditor {
    fn label_rect(&self, label: &str) -> egui::Rect {
        find_shape(&self.output, &|shape| match shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing rendered label: {label}"))
    }
    fn click_label(&mut self, label: &str) {
        let pos = self.label_rect(label).center();
        self.press(pos);
        self.release(pos);
        self.frame(vec![]);
    }
}
fn subtitle_editor() -> PointerEditor {
    let mut app = populated();
    app.studio.add_subtitle_track();
    let track = app
        .studio
        .project
        .subtitle_tracks
        .last()
        .unwrap()
        .id
        .clone();
    app.studio.add_subtitle(&track);
    PointerEditor::new(app)
}
#[test]
fn subtitle_row_pointer_selects_caption_instead_of_media() {
    let mut editor = subtitle_editor();
    editor.app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "test-clip".into(),
    }));
    editor.frame(vec![]);
    let pos = editor.label_rect("Subtitle").center();
    editor.press(pos);
    editor.release(pos);
    assert!(editor.app.studio.selected_subtitle().is_some());
    assert!(editor.app.studio.selected_clip().is_none());
    assert!(editor.app.timeline.drag.is_none());
}
#[test]
fn caption_apply_text_timing_style_is_one_undo_and_focus_owns_shortcuts() {
    let mut editor = subtitle_editor();
    let before = editor.app.studio.project.clone();
    let pos = find_shape(&editor.output, &|shape| match shape {
        egui::Shape::Text(text) if text.galley.text() == "Subtitle" && text.pos.x > 950.0 => {
            Some(text.galley.rect.translate(text.pos.to_vec2()))
        }
        _ => None,
    })
    .expect("caption multiline text editor is rendered")
    .center();
    editor.press(pos);
    editor.release(pos);
    editor.frame(vec![]);
    assert!(
        editor.ctx.wants_keyboard_input(),
        "actual caption editor owns keyboard focus"
    );
    editor.frame(vec![egui::Event::Text(" safe caption".into())]);
    for key in [egui::Key::S, egui::Key::Delete] {
        editor.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }
    editor.frame(vec![egui::Event::Copy]);
    assert_eq!(
        editor.app.studio.project, before,
        "typing/clipboard must never edit media or auto-commit caption"
    );
    editor.click_label("Apply subtitle");
    assert_ne!(editor.app.studio.project, before);
    assert_eq!(editor.app.studio.project.tracks, before.tracks);
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before, "one Apply = one undo");
}
#[test]
fn transition_seam_press_owns_overlap_before_media_body() {
    let mut app = adjacent_follower();
    app.studio.add_crossfade(Frame(10));
    let edge = app.studio.project.transitions[0].id.clone();
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let press = editor.video_point(55);
    editor.press(press);
    assert!(
        editor.app.timeline.drag.is_none(),
        "seam press must not arm a media drag"
    );
    editor.release(press);
    assert_eq!(editor.app.studio.selected_transition().unwrap().id, edge);
    assert!(editor.app.studio.selected_clip().is_none());
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn crossfade_dialog_explains_shift_and_default_ten_then_one_undo() {
    let mut editor = PointerEditor::new(adjacent_follower());
    let before = editor.app.studio.project.clone();
    editor.click_label("Add crossfade…");
    editor.label_rect(
        "Right clip and same-track suffix shift earlier; other tracks and captions do not move.",
    );
    editor.click_label("Create crossfade");
    assert_eq!(editor.app.studio.project.transitions[0].duration, Frame(10));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn selected_caption_delete_and_split_shortcuts_never_target_media() {
    let mut editor = subtitle_editor();
    let media = editor.app.studio.project.tracks.clone();
    let cue = editor.app.studio.selected_subtitle().unwrap().1.clone();
    editor.app.studio.seek(cue.start.0 + 30);
    editor.frame(vec![egui::Event::Key {
        key: egui::Key::S,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert_eq!(editor.app.studio.project.subtitle_tracks[0].cues.len(), 2);
    assert_eq!(editor.app.studio.project.tracks, media);
    editor.app.studio.undo();
    editor.frame(vec![egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(editor.app.studio.project.subtitle_tracks[0].cues.is_empty());
    assert_eq!(editor.app.studio.project.tracks, media);
}
#[test]
fn subtitle_timing_and_style_pointer_edits_wait_for_one_apply() {
    let mut editor = subtitle_editor();
    let before = editor.app.studio.project.clone();
    for value in ["90", "36"] {
        let pos = find_shape(&editor.output, &|shape| match shape {
            egui::Shape::Text(text) if text.galley.text() == value && text.pos.x > 950.0 => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("actual caption numeric control {value}"))
        .center();
        editor.press(pos);
        editor.move_to(pos + egui::vec2(15.0, 0.0));
        editor.release(pos + egui::vec2(15.0, 0.0));
        editor.frame(vec![]);
    }
    assert_eq!(editor.app.studio.project, before);
    editor.click_label("Apply subtitle");
    let cue = editor.app.studio.selected_subtitle().unwrap().1;
    assert_ne!(cue.end, before.subtitle_tracks[0].cues[0].end);
    assert_ne!(
        cue.style.font_size,
        before.subtitle_tracks[0].cues[0].style.font_size
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn transition_inspector_duration_and_remove_are_real_pointer_workflows() {
    let mut app = adjacent_follower();
    let cut = app.studio.project.clone();
    app.studio.add_crossfade(Frame(10));
    let mut editor = PointerEditor::new(app);
    let before = editor.app.studio.project.clone();
    let pos = find_shape(&editor.output, &|shape| match shape {
        egui::Shape::Text(text) if text.galley.text() == "10" && text.pos.x > 950.0 => {
            Some(text.galley.rect.translate(text.pos.to_vec2()))
        }
        _ => None,
    })
    .expect("actual crossfade duration editor")
    .center();
    editor.press(pos);
    editor.move_to(pos + egui::vec2(10.0, 0.0));
    editor.release(pos + egui::vec2(10.0, 0.0));
    editor.frame(vec![]);
    editor.click_label("Apply duration");
    assert_ne!(editor.app.studio.project.transitions[0].duration, Frame(10));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
    editor.frame(vec![]);
    editor.click_label("Remove crossfade · restore cut");
    assert_eq!(editor.app.studio.project, cut);
}
#[test]
fn subtitle_menu_opens_bound_track_sidecar_dialogs_for_both_formats() {
    let mut editor = subtitle_editor();
    for label in [
        "Import SRT…",
        "Import WebVTT…",
        "Export SRT…",
        "Export WebVTT…",
    ] {
        editor.click_label("Subtitles");
        editor.click_label(label);
        let Some(Dialog::Subtitles {
            export,
            track,
            format,
            ..
        }) = &editor.app.dialog
        else {
            panic!("real sidecar dialog must open");
        };
        assert_eq!(*export, label.starts_with("Export"));
        assert_eq!(
            *format,
            if label.contains("SRT") {
                crate::subtitle_io::SubtitleFormat::Srt
            } else {
                crate::subtitle_io::SubtitleFormat::WebVtt
            }
        );
        assert_eq!(track, &editor.app.studio.project.subtitle_tracks[0].id);
        editor.app.dialog = None;
        editor.frame(vec![]);
    }
}

#[test]
fn review_i2_pointer_creates_valid_chained_crossfade_from_incoming_clip() {
    let mut app = adjacent_follower();
    let mut next = app.studio.project.find_clip("C").unwrap().1.clone();
    next.id = "D".into();
    next.start = Frame(120);
    app.studio.edit(Edit::Insert {
        track: "track-1".into(),
        clip: next,
    });
    let mut editor = PointerEditor::new(app);
    editor.click_label("Add crossfade…");
    editor.click_label("Create crossfade");
    let body = editor.video_point(85);
    editor.press(body);
    editor.release(body);
    editor.frame(vec![]);
    assert_eq!(editor.app.studio.selected_clip().unwrap().id, "C");
    editor.click_label("Add crossfade…");
    assert!(
        matches!(editor.app.dialog, Some(Dialog::Crossfade { .. })),
        "incoming transition must not disable adding an outgoing edge"
    );
    editor.click_label("Create crossfade");
    assert_eq!(editor.app.studio.project.transitions.len(), 2);
    crate::timeline::validate(&editor.app.studio.project).unwrap();
}

#[test]
fn review_m1_transition_field_preserves_draft_then_resyncs_same_id_after_undo() {
    let mut app = adjacent_follower();
    app.studio.add_crossfade(Frame(10));
    let mut editor = PointerEditor::new(app);
    let numeric = |output: &egui::FullOutput, value: &str| {
        find_shape(output, &|shape| match shape {
            egui::Shape::Text(text) if text.galley.text() == value && text.pos.x > 950.0 => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
    };
    let pos = numeric(&editor.output, "10").unwrap().center();
    editor.press(pos);
    editor.move_to(pos + egui::vec2(10.0, 0.0));
    editor.release(pos + egui::vec2(10.0, 0.0));
    editor.frame(vec![]);
    let draft = (2..30)
        .find(|value| *value != 10 && numeric(&editor.output, &value.to_string()).is_some())
        .expect("actual duration gesture changes numeric draft");
    editor.frame(vec![]);
    assert!(
        numeric(&editor.output, &draft.to_string()).is_some(),
        "unsaved duration draft survives a frame"
    );
    assert_eq!(
        editor.app.studio.selected_transition().unwrap().duration,
        Frame(10)
    );
    editor.click_label("Apply duration");
    assert_eq!(
        editor.app.studio.selected_transition().unwrap().duration,
        Frame(draft)
    );
    editor.app.studio.undo();
    editor.frame(vec![]);
    assert_eq!(
        editor.app.studio.selected_transition().unwrap().duration,
        Frame(10)
    );
    assert!(
        numeric(&editor.output, "10").is_some(),
        "rendered numeric field must reflect same-ID history restoration"
    );
    editor.app.studio.set_crossfade_duration(Frame(13));
    editor.frame(vec![]);
    assert!(
        numeric(&editor.output, "13").is_some(),
        "same-ID model updates also synchronize"
    );
}

#[test]
fn review_m2_generic_open_dialog_dispatches_exact_trailing_nbsp() {
    let app = populated();
    let exact = app.studio.base_dir.join("project.json\u{a0}");
    let mut editor = PointerEditor::new(app);
    editor.app.dialog = Some(Dialog::Path {
        kind: super::super::dialogs::PathKind::Open,
        path: exact.to_string_lossy().into_owned(),
        after: None,
        options: editor.app.studio.export_options.clone(),
    });
    editor.frame(vec![]);
    editor.frame(vec![]);
    let heading = editor.label_rect("Open project");
    let pos = find_shape(&editor.output, &|shape| match shape {
        egui::Shape::Text(text)
            if text.galley.text() == "Open project" && text.pos.y > heading.bottom() =>
        {
            Some(text.galley.rect.translate(text.pos.to_vec2()))
        }
        _ => None,
    })
    .expect("actual modal submit button")
    .center();
    editor.press(pos);
    editor.release(pos);
    let Some(Dialog::Confirm(Intent::Open(dispatched))) = &editor.app.dialog else {
        panic!("dirty document must capture Open intent before I/O");
    };
    assert_eq!(
        dispatched, &exact,
        "Unicode suffix is filename data, not padding"
    );
}

#[test]
fn review_m2_sidecar_dialog_import_and_export_preserve_exact_nbsp_filenames() {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    let dir = std::env::current_dir()
        .unwrap()
        .join(".agentteam/parity/gui-exact-sidecars");
    fs::create_dir_all(&dir).unwrap();
    let trimmed = dir.join("input.srt");
    let exact = dir.join("input.srt\u{a0}");
    let export = dir.join("output.vtt\u{a0}");
    fs::write(
        &trimmed,
        "1\n00:00:00,000 --> 00:00:01,000\nWRONG TRIMMED FILE\n",
    )
    .unwrap();
    fs::write(
        &exact,
        "1\n00:00:00,000 --> 00:00:01,000\nEXACT UNICODE FILE\n",
    )
    .unwrap();
    let mut editor = subtitle_editor();
    editor.app.studio.base_dir = dir.clone();
    let track = editor.app.studio.project.subtitle_tracks[0].id.clone();
    editor.app.dialog = Some(Dialog::Subtitles {
        export: false,
        track: track.clone(),
        format: crate::subtitle_io::SubtitleFormat::Srt,
        path: exact.to_string_lossy().into_owned(),
    });
    editor.frame(vec![]);
    editor.frame(vec![]);
    editor.click_label("Import sidecar");
    let deadline = Instant::now() + Duration::from_secs(3);
    while editor.app.studio.project.subtitle_tracks[0].cues.len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        editor.frame(vec![]);
    }
    let imported: Vec<_> = editor.app.studio.project.subtitle_tracks[0]
        .cues
        .iter()
        .map(|c| c.text.clone())
        .collect();
    editor.app.dialog = Some(Dialog::Subtitles {
        export: true,
        track,
        format: crate::subtitle_io::SubtitleFormat::WebVtt,
        path: export.to_string_lossy().into_owned(),
    });
    editor.frame(vec![]);
    editor.frame(vec![]);
    editor.click_label("Export sidecar");
    let deadline = Instant::now() + Duration::from_secs(3);
    while !export.exists() && !dir.join("output.vtt").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        editor.frame(vec![]);
    }
    let exact_export = export.exists();
    let wrong_export = dir.join("output.vtt").exists();
    let status = editor.app.studio.status.clone();
    drop(editor);
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        imported.iter().any(|text| text == "EXACT UNICODE FILE"),
        "dispatch must read exact suffix filename: {imported:?}"
    );
    assert!(
        exact_export && !wrong_export,
        "dispatch must publish exact suffix filename, never trimmed neighbor: {status}"
    );
}

#[cfg(windows)]
#[test]
fn canonical_open_default_sidecar_exports_and_generic_defaults_use_local_drive_paths() {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    struct FixtureDir(std::path::PathBuf);
    impl Drop for FixtureDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = std::env::current_dir().unwrap().join(".agentteam/parity");
    fs::create_dir_all(&root).unwrap();
    let fixture = loop {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let candidate = root.join(format!(
            "gui-canonical-defaults-{}-{nonce}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => break FixtureDir(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create canonical fixture: {error}"),
        }
    };
    let dir = fixture.0.clone();
    let doc = dir.join("cut.json");
    let mut initial = DesktopApp::new(None, dir.clone());
    initial.studio.add_subtitle_track();
    let track = initial.studio.project.subtitle_tracks[0].id.clone();
    initial.studio.add_subtitle(&track);
    crate::document_io::save_new(&doc, &initial.studio.project).unwrap();
    drop(initial);
    let mut editor = PointerEditor::new(DesktopApp::new(None, dir.clone()));
    editor.app.studio.open(doc);
    let deadline = Instant::now() + Duration::from_secs(3);
    while editor.app.studio.project.subtitle_tracks.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        editor.frame(vec![]);
    }
    let canonical_base = editor.app.studio.base_dir.to_string_lossy().into_owned();
    let mut generic = Vec::new();
    for kind in [
        super::super::dialogs::PathKind::Save,
        super::super::dialogs::PathKind::Export,
        super::super::dialogs::PathKind::Open,
        super::super::dialogs::PathKind::Import,
        super::super::dialogs::PathKind::Base,
    ] {
        editor.app.open_path_dialog(kind, None);
        let path = match editor.app.dialog.take() {
            Some(Dialog::ConfiguredExport { path, settings, .. })
                if kind == super::super::dialogs::PathKind::Export =>
            {
                assert_eq!(settings, editor.app.export_ui.last_settings);
                path
            }
            Some(Dialog::Path { path, .. }) if kind != super::super::dialogs::PathKind::Export => {
                path
            }
            _ => panic!("expected configured Export or generic path dialog"),
        };
        generic.push(path);
    }
    let mut outcomes = Vec::new();
    for (label, suffix) in [("Export SRT…", "srt"), ("Export WebVTT…", "vtt")] {
        editor.frame(vec![]);
        editor.click_label("Subtitles");
        editor.click_label(label);
        let Some(Dialog::Subtitles { path, .. }) = &editor.app.dialog else {
            panic!("subtitle dialog");
        };
        let presented = path.clone();
        editor.click_label("Export sidecar");
        let output = dir.join(format!("subtitles.{suffix}"));
        let deadline = Instant::now() + Duration::from_secs(3);
        while !output.exists()
            && !editor.app.studio.status.starts_with("Error:")
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
            editor.frame(vec![]);
        }
        outcomes.push((presented, output.exists(), editor.app.studio.status.clone()));
    }
    editor
        .app
        .open_path_dialog(super::super::dialogs::PathKind::Save, None);
    editor.frame(vec![]);
    editor.frame(vec![]);
    let save_heading = editor.label_rect("Save project as");
    let save_button = find_shape(&editor.output, &|shape| match shape {
        egui::Shape::Text(text)
            if text.galley.text() == "Save project as" && text.pos.y > save_heading.bottom() =>
        {
            Some(text.galley.rect.translate(text.pos.to_vec2()))
        }
        _ => None,
    })
    .expect("default Save dialog submit")
    .center();
    editor.press(save_button);
    editor.release(save_button);
    let deadline = Instant::now() + Duration::from_secs(3);
    while editor.app.studio.saving && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        editor.frame(vec![]);
    }
    let saved = dir.join("project.json").exists();
    let save_status = editor.app.studio.status.clone();
    drop(editor);
    assert!(saved, "default Save after Open must work: {save_status}");
    assert!(
        canonical_base.starts_with(r"\\?\"),
        "fixture must reproduce canonical Windows base: {canonical_base}"
    );
    assert!(
        outcomes.iter().all(|(_, success, _)| *success),
        "default menu export must work without manual path edits: {outcomes:?}"
    );
    assert!(
        generic
            .iter()
            .chain(outcomes.iter().map(|(p, _, _)| p))
            .all(|path| !path.starts_with(r"\\?\")),
        "generated drive defaults must be normal absolute paths: {generic:?}, {outcomes:?}"
    );
}

#[cfg(windows)]
#[test]
fn review_p2_generated_defaults_preserve_ambiguous_components() {
    use super::super::dialogs::generated_path_text;
    let cases = [
        r"\\?\D:\work.\project.json",
        r"\\?\D:\work \project.json",
        r"\\?\D:\work\.\project.json",
        r"\\?\D:\work\..\project.json",
        r"\\?\D:\work\\project.json",
        r"\\?\D:\work/file.json",
        r"\\?\D:\work\file:stream",
        "\\\\?\\D:\\work\\bad\u{7}name",
        r"\\?\D:\work\NUL.txt",
        r"\\?\D:\work\con",
        r"\\?\D:\work\PRN.log",
        r"\\?\D:\work\AUX",
        r"\\?\D:\work\COM1.log",
        r"\\?\D:\work\LPT9.txt",
        r"\\?\D:\work\COM¹.txt",
        r"\\?\D:\work\CONIN$",
        r"\\?\D:\work\CONOUT$",
        r"\\?\D:\work\NUL .txt",
    ];
    let changed: Vec<_> = cases
        .into_iter()
        .filter_map(|path| {
            let displayed = generated_path_text(std::path::Path::new(path));
            (displayed != path).then_some((path, displayed))
        })
        .collect();
    assert!(
        changed.is_empty(),
        "ambiguous verbatim spellings must not be retargeted: {changed:?}"
    );
    for path in [
        r"\\?\D:\",
        r"\\?\D:\ordinary\",
        r"\\?\D:\ordinary\file.json",
        "\\\\?\\D:\\ordinary\\file\u{a0}",
    ] {
        assert_eq!(generated_path_text(std::path::Path::new(path)), &path[4..]);
    }
}

#[cfg(windows)]
#[test]
fn review_p2_generated_workspace_save_never_publishes_in_normal_neighbor() {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&root).unwrap();
    let dir = root.join(format!("gui-p2-defaults-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let neighbor = dir.join("neighbor");
    fs::create_dir(&neighbor).unwrap();
    let canonical = fs::canonicalize(&dir).unwrap();
    let mut outcomes = Vec::new();
    for suffix in [".", " "] {
        let base = canonical.join(format!("neighbor{suffix}"));
        assert!(!base.exists(), "exact verbatim base must be missing");
        let mut editor = PointerEditor::new(DesktopApp::new(None, dir.clone()));
        editor.app.studio.set_base_dir(base.clone());
        editor
            .app
            .open_path_dialog(super::super::dialogs::PathKind::Save, None);
        let Some(Dialog::Path { path, .. }) = &editor.app.dialog else {
            panic!("Save dialog");
        };
        let presented = path.clone();
        editor.frame(vec![]);
        editor.frame(vec![]);
        let heading = editor.label_rect("Save project as");
        let button = find_shape(&editor.output, &|shape| match shape {
            egui::Shape::Text(text)
                if text.galley.text() == "Save project as" && text.pos.y > heading.bottom() =>
            {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("actual Save submit")
        .center();
        editor.press(button);
        editor.release(button);
        let deadline = Instant::now() + Duration::from_secs(3);
        while editor.app.studio.saving && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            editor.frame(vec![]);
        }
        let published = neighbor.join("project.json").exists();
        outcomes.push((presented, published, editor.app.studio.status.clone()));
        drop(editor);
        if published {
            fs::remove_file(neighbor.join("project.json")).unwrap();
        }
    }
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        outcomes
            .iter()
            .all(|(path, published, status)| path.starts_with(r"\\?\")
                && !published
                && status.starts_with("Error")),
        "generated defaults must preserve exact base and fail, not publish into normal neighbor: {outcomes:?}"
    );
}

#[cfg(windows)]
#[test]
fn generated_defaults_do_not_reinterpret_unc_or_device_prefixes() {
    for base in [
        r"\\?\UNC\server\share",
        r"\\.\C:\workspace",
        r"\\server\share",
        r"\\?\Volume{123}\workspace",
        r"\\?\D:relative",
    ] {
        let mut app = DesktopApp::new(None, PathBuf::from(base));
        app.open_path_dialog(super::super::dialogs::PathKind::Base, None);
        let Some(Dialog::Path { path, .. }) = app.dialog.take() else {
            panic!("base dialog");
        };
        assert_eq!(
            path, base,
            "only generated verbatim absolute local-drive paths may be normalized"
        );
    }
}
// Caption regressions use native ordered RawInput and the rendered ruler, not gesture internals.
fn caption_editor() -> PointerEditor {
    let mut app = populated();
    app.studio.add_subtitle_track();
    let track = app.studio.project.subtitle_tracks[0].id.clone();
    app.studio.add_subtitle(&track);
    let cue = &mut app.studio.project.subtitle_tracks[0].cues[0];
    cue.id = "cap".into();
    cue.start = Frame(30);
    cue.end = Frame(90);
    cue.text = "Caption transaction".into();
    cue.style.font_size = 41;
    app.timeline.zoom = 2.0;
    app.timeline.snapping = false;
    app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "test-clip".into(),
    }));
    PointerEditor::new(app)
}
impl PointerEditor {
    fn caption_point(&self, frame: i64) -> egui::Pos2 {
        egui::pos2(
            self.ruler().left() + frame as f32 * self.app.timeline.zoom,
            self.ruler().bottom() + 27.5,
        )
    }
}
fn caption_result(
    editor: &mut PointerEditor,
    before: &crate::timeline::Project,
    id: &str,
    start: i64,
    end: i64,
) {
    let mut expected = before.clone();
    let cue = expected
        .subtitle_tracks
        .iter_mut()
        .flat_map(|t| &mut t.cues)
        .find(|c| c.id == id)
        .unwrap();
    cue.start = Frame(start);
    cue.end = Frame(end);
    assert_eq!(
        editor.app.studio.project, expected,
        "only the captured caption bounds may change: {}",
        editor.app.studio.status
    );
    editor.frame(vec![]);
    assert_eq!(
        editor.app.studio.project, expected,
        "release must commit at most once"
    );
    if expected != *before {
        editor.app.studio.undo();
        assert_eq!(
            editor.app.studio.project, *before,
            "one undo restores the exact document"
        );
        editor.app.studio.redo();
        assert_eq!(editor.app.studio.project, expected);
    }
}
fn caption_gesture(editor: &mut PointerEditor, press: egui::Pos2, end: egui::Pos2) {
    let before = editor.app.studio.project.clone();
    editor.press(press);
    editor.move_to(end);
    assert_eq!(
        editor.app.studio.project, before,
        "motion is local preview, not an edit"
    );
    editor.release(end);
}
#[test]
fn caption_body_move_is_local_preview_and_one_undo() {
    let mut e = caption_editor();
    let before = e.app.studio.project.clone();
    let p = e.caption_point(60);
    e.press(p);
    e.move_to(e.caption_point(65));
    assert_eq!(e.app.studio.project, before);
    let end = e.caption_point(75) + egui::vec2(0.0, 55.0);
    e.move_to(end);
    assert_eq!(e.app.studio.project, before);
    e.release(end);
    assert_eq!(
        e.app.studio.selected_subtitle().map(|(_, c)| c.id.as_str()),
        Some("cap")
    );
    assert!(e.app.studio.selected_clip().is_none());
    caption_result(&mut e, &before, "cap", 45, 105);
}
#[test]
fn caption_left_press_edge_survives_threshold() {
    let mut e = caption_editor();
    let before = e.app.studio.project.clone();
    let (p, end) = (e.caption_point(30), e.caption_point(35));
    caption_gesture(&mut e, p, end);
    caption_result(&mut e, &before, "cap", 35, 90);
}
#[test]
fn caption_right_trim_uses_exclusive_end_and_full_press_delta() {
    let mut e = caption_editor();
    let before = e.app.studio.project.clone();
    let (p, end) = (e.caption_point(90), e.caption_point(95));
    caption_gesture(&mut e, p, end);
    caption_result(&mut e, &before, "cap", 30, 95);
}
#[test]
fn caption_release_event_owns_final_coordinates() {
    for batch in 0..3 {
        let mut e = caption_editor();
        let before = e.app.studio.project.clone();
        let (p, end) = (e.caption_point(60), e.caption_point(75));
        if batch == 2 {
            e.press(p);
            e.move_to(e.caption_point(65));
            e.frame(vec![pointer_button(end, false), egui::Event::PointerGone]);
        } else if batch == 1 {
            e.frame(vec![
                pointer_button(p, true),
                egui::Event::PointerMoved(end),
                pointer_button(end, false),
            ]);
        } else {
            e.press(p);
            e.move_to(e.caption_point(65));
            assert_eq!(e.app.studio.project, before);
            e.release(end); // release coordinate only; no PointerMoved
        }
        caption_result(&mut e, &before, "cap", 45, 105);
    }
    let mut e = caption_editor();
    let before = e.app.studio.project.clone();
    let p = e.caption_point(60);
    e.frame(vec![pointer_button(p, true), pointer_button(p, false)]);
    assert_eq!(e.app.studio.project, before, "click-only has no edit");
}
#[test]
fn caption_negative_motion_clamps_bounds_not_grab_offset() {
    for (press, end, expected) in [
        (60, -10, (0, 60)),
        (30, -10, (0, 90)),
        (90, 10, (30, 31)),
        (30, 100, (89, 90)),
    ] {
        let mut e = caption_editor();
        let before = e.app.studio.project.clone();
        let (p, end) = (e.caption_point(press), e.caption_point(end));
        caption_gesture(&mut e, p, end);
        caption_result(&mut e, &before, "cap", expected.0, expected.1);
    }
}
#[test]
fn caption_narrow_edges_are_nearest_and_overlap_order_is_stable() {
    for (offset, expected) in [(3.0, (30, 36)), (1.0, (30, 31)), (2.0, (30, 31))] {
        let mut e = caption_editor();
        e.app.studio.project.subtitle_tracks[0].cues[0].end = Frame(31);
        e.frame(vec![]);
        let before = e.app.studio.project.clone();
        let p = e.caption_point(30) + egui::vec2(offset, 0.0);
        caption_gesture(&mut e, p, p + egui::vec2(10.0, 0.0));
        caption_result(&mut e, &before, "cap", expected.0, expected.1);
    }
    for locked in [false, true] {
        let mut e = caption_editor();
        let track = &mut e.app.studio.project.subtitle_tracks[0];
        let mut a = track.cues[0].clone();
        a.id = "a".into();
        track.cues[0].id = "z".into();
        track.cues.push(a); // reversed storage order; sorted z must still be topmost
        track.locked = locked;
        let before = e.app.studio.project.clone();
        e.frame(vec![]);
        let (p, end) = (e.caption_point(60), e.caption_point(65));
        caption_gesture(&mut e, p, end);
        caption_result(
            &mut e,
            &before,
            "z",
            if locked { 30 } else { 35 },
            if locked { 90 } else { 95 },
        );
    }
}
#[test]
fn caption_snap_reuses_pixel_threshold_and_excludes_self() {
    for (candidate, markers, expected) in [
        (97, vec![100], 100),
        (95, vec![100], 95),
        (98, vec![96, 100], 96),
    ] {
        let mut e = caption_editor();
        e.app.timeline.snapping = true;
        e.app.studio.project.markers = markers
            .into_iter()
            .map(|at| crate::timeline::Marker {
                at: Frame(at),
                label: "target".into(),
            })
            .collect();
        let before = e.app.studio.project.clone();
        let (p, end) = (e.caption_point(90), e.caption_point(candidate));
        caption_gesture(&mut e, p, end);
        caption_result(&mut e, &before, "cap", 30, expected);
    }
    let mut e = caption_editor();
    e.app.timeline.snapping = true;
    // Keep the otherwise legitimate media-start target away from the self-exclusion assertion.
    e.app.studio.project.tracks[0].clips[0].start = Frame(200);
    let before = e.app.studio.project.clone();
    e.press(e.caption_point(60));
    e.move_to(e.caption_point(65));
    e.move_to(e.caption_point(61));
    e.release(e.caption_point(61));
    caption_result(&mut e, &before, "cap", 31, 91);
    let mut e = caption_editor();
    e.app.timeline.snapping = true;
    let mut other = e.app.studio.project.subtitle_tracks[0].cues[0].clone();
    other.id = "other".into();
    other.start = Frame(101);
    other.end = Frame(120);
    e.app.studio.project.subtitle_tracks[0].cues.push(other);
    let before = e.app.studio.project.clone();
    let (p, end) = (e.caption_point(90), e.caption_point(98));
    caption_gesture(&mut e, p, end);
    caption_result(&mut e, &before, "cap", 30, 101);
}
#[test]
fn caption_guards_capture_and_release_without_media_fallthrough() {
    for guard in 0..4 {
        let mut e = caption_editor();
        if guard == 0 {
            e.app.studio.project.subtitle_tracks[0].locked = true;
        }
        if guard == 1 {
            e.app.studio.saving = true;
        }
        let before = e.app.studio.project.clone();
        e.press(e.caption_point(60));
        e.move_to(e.caption_point(65));
        assert_eq!(e.app.studio.project, before);
        if guard == 2 {
            e.app.studio.saving = true;
        }
        if guard == 3 {
            e.app.studio.edit(Edit::SetSubtitleTrackFlags {
                track: before.subtitle_tracks[0].id.clone(),
                hidden: false,
                locked: true,
            });
        }
        let expected = e.app.studio.project.clone();
        let end = e.caption_point(75) + egui::vec2(0.0, 55.0);
        e.move_to(end);
        e.release(end);
        assert_eq!(e.app.studio.project, expected);
        assert_eq!(e.app.studio.project.tracks, before.tracks);
        assert!(e.app.timeline.drag.is_none());
    }
}
fn escape_event() -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}
#[test]
fn caption_escape_and_document_replacement_cancel_capture() {
    for cancel in 0..7 {
        let mut e = caption_editor();
        if cancel == 1 {
            let track = e.app.studio.project.subtitle_tracks[0].id.clone();
            e.app.studio.select_subtitle(&track, "cap");
            e.frame(vec![]);
            let pos = find_shape(&e.output, &|shape| match shape {
                egui::Shape::Text(t)
                    if t.galley.text() == "Caption transaction" && t.pos.x > 950.0 =>
                {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .unwrap()
            .center();
            e.press(pos);
            e.release(pos);
            assert!(e.ctx.wants_keyboard_input());
        }
        let before = e.app.studio.project.clone();
        e.press(e.caption_point(60));
        e.move_to(e.caption_point(65));
        match cancel {
            0 | 1 => e.frame(vec![escape_event()]),
            2 => {
                e.app.request_intent(Intent::New, &e.ctx);
            }
            3 => {
                e.app.studio.new_project();
            }
            4 => {
                e.app.dialog = Some(Dialog::Help);
                e.frame(vec![]);
            }
            5 => e.frame(vec![egui::Event::WindowFocused(false)]),
            _ => e.frame(vec![egui::Event::PointerGone]),
        }
        let expected = e.app.studio.project.clone();
        e.app.dialog = None;
        let end = e.caption_point(75) + egui::vec2(0.0, 55.0);
        e.move_to(end);
        e.release(end);
        assert_eq!(e.app.studio.project, expected, "cancel case {cancel}");
        if cancel != 3 {
            assert_eq!(expected, before);
        }
    }
}
#[test]
fn caption_provenance_rejects_history_aba_and_stale_content() {
    for mutation in 0..5 {
        let mut e = caption_editor();
        let before = e.app.studio.project.clone();
        e.press(e.caption_point(60));
        e.move_to(e.caption_point(65));
        match mutation {
            0 => {
                e.app.studio.edit(Edit::SetNotes {
                    notes: "ABA".into(),
                });
                e.app.studio.undo();
                assert_eq!(e.app.studio.project, before);
            }
            1 => {
                e.app.studio.undo();
                e.app.studio.redo();
                assert_eq!(e.app.studio.project, before);
            }
            2 => e.app.studio.project.subtitle_tracks[0].cues[0].text = "changed directly".into(),
            3 => {
                e.app.studio.new_project();
                e.app.studio.project = before.clone();
            }
            _ => {
                let mut other = before.subtitle_tracks[0].cues[0].clone();
                other.id = "other".into();
                // Selection only, after setting up the second cue before a new capture.
                e.release(e.caption_point(60));
                e.app.studio.project = before.clone();
                e.app.studio.project.subtitle_tracks[0].cues.push(other);
                e.frame(vec![]);
                // cap is painted below other, so use another nonoverlapping cue for selection.
                e.app.studio.project.subtitle_tracks[0].cues[1].start = Frame(150);
                e.app.studio.project.subtitle_tracks[0].cues[1].end = Frame(180);
                e.frame(vec![]);
                e.press(e.caption_point(60));
                e.move_to(e.caption_point(65));
                let track = e.app.studio.project.subtitle_tracks[0].id.clone();
                e.app.studio.select_subtitle(&track, "other");
            }
        }
        let expected = e.app.studio.project.clone();
        e.release(e.caption_point(75));
        if mutation == 4 {
            caption_result(&mut e, &expected, "cap", 45, 105);
        } else {
            assert_eq!(e.app.studio.project, expected, "provenance case {mutation}");
        }
        if mutation == 0 {
            e.app.studio.redo();
            assert_eq!(
                e.app.studio.project.notes, "ABA",
                "cancel must preserve redo"
            );
        }
    }
}

#[test]
fn caption_review_escape_respects_native_order_and_capture_ownership() {
    for focused in [false, true] {
        for preexisting in [false, true] {
            for order in 0..3 {
                let mut e = caption_editor();
                if focused {
                    let track = e.app.studio.project.subtitle_tracks[0].id.clone();
                    e.app.studio.select_subtitle(&track, "cap");
                    e.frame(vec![]);
                    let pos = find_shape(&e.output, &|shape| match shape {
                        egui::Shape::Text(t)
                            if t.galley.text() == "Caption transaction" && t.pos.x > 950.0 =>
                        {
                            Some(t.galley.rect.translate(t.pos.to_vec2()))
                        }
                        _ => None,
                    })
                    .unwrap()
                    .center();
                    e.press(pos);
                    e.release(pos);
                    assert!(e.ctx.wants_keyboard_input());
                }
                let before = e.app.studio.project.clone();
                let (p, end) = (e.caption_point(60), e.caption_point(75));
                let mut events = Vec::new();
                if preexisting {
                    e.press(p);
                    e.move_to(e.caption_point(65));
                }
                if order == 2 {
                    events.push(escape_event());
                }
                if !preexisting || order == 2 {
                    events.push(pointer_button(p, true));
                }
                events.push(egui::Event::PointerMoved(end));
                if order == 0 {
                    events.push(escape_event());
                }
                events.push(pointer_button(end, false));
                if order == 1 {
                    events.push(escape_event());
                }
                e.frame(events);
                if order == 0 {
                    assert_eq!(
                        e.app.studio.project, before,
                        "Escape before release must cancel: focus={focused}, existing={preexisting}"
                    );
                } else {
                    caption_result(&mut e, &before, "cap", 45, 105);
                }
            }
        }
    }
    let mut e = caption_editor();
    let before = e.app.studio.project.clone();
    e.app.studio.seek(10);
    let (p, end) = (e.caption_point(60), e.caption_point(75));
    e.frame(vec![
        pointer_button(p, true),
        egui::Event::PointerMoved(end),
        escape_event(),
    ]);
    let media = e.video_point(80);
    e.move_to(media);
    e.release(media);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(
        e.app.studio.playhead, 10,
        "cancelled capture cannot scrub on media release"
    );
    assert!(e.app.timeline.drag.is_none());
}

#[test]
fn caption_review_validated_maximum_endpoint_renders() {
    let mut e = caption_editor();
    e.app.studio.project.subtitle_tracks[0].cues[0].end = Frame(i64::MAX);
    crate::timeline::validate(&e.app.studio.project).expect("maximum endpoint is canonical-valid");
    let before = e.app.studio.project.clone();
    for zoom in [0.08, 2.0, 16.0] {
        e.app.timeline.zoom = zoom;
        e.frame(vec![]);
        assert!(!e.output.shapes.is_empty());
        assert_eq!(e.app.studio.project, before);
    }
}
