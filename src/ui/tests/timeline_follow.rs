//! Persistent egui context tests: inspect actual ScrollArea output IDs and rendered translation.
use super::*;

struct View {
    app: DesktopApp,
    ctx: egui::Context,
    time: f64,
    output: egui::FullOutput,
}
impl View {
    fn new() -> Self {
        let mut app = crate::ui::tests::populated();
        app.studio.edit(Edit::Move {
            clip: "test-clip".into(),
            track: "track-1".into(),
            start: Frame(4000),
        });
        app.timeline.zoom = 2.0;
        for _ in 0..6 {
            app.studio.add_track(TrackKind::Video);
        }
        let mut v = Self {
            app,
            ctx: egui::Context::default(),
            time: 0.0,
            output: Default::default(),
        };
        v.frame(vec![]);
        v.frame(vec![]);
        v
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 1.0 / 60.0;
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 260.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| {
                self.app.shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| self.app.timeline_ui(ui));
            },
        );
    }
    fn ruler(&self) -> egui::Rect {
        self.output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == crate::ui::PANEL && r.rect.height() == 27.0 => {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("painted timeline ruler")
    }
    fn offset(&self) -> egui::Vec2 {
        self.app.timeline.follow.measured.unwrap().offset
    }
    fn position(&mut self, x: f32, y: f32) {
        let m = self.app.timeline.follow.measured.unwrap();
        let mut state = egui::scroll_area::State::load(&self.ctx, m.id).unwrap();
        state.offset = egui::vec2(x, y);
        state.store(&self.ctx, m.id);
        self.frame(vec![]);
    }
}
fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
#[test]
fn playback_pages_real_persistent_scroll_without_editing() {
    let mut v = View::new();
    v.position(0.0, 70.0);
    let project = v.app.studio.project.clone();
    let history = v.app.studio.gesture_stamp();
    let before = v.ruler().left();
    let y = v.offset().y;
    v.app.studio.playhead = 2000;
    v.app.studio.playing = true;
    v.frame(vec![]);
    v.frame(vec![]);
    assert!(
        v.ruler().left() < before - 1000.0,
        "playback must reveal the offscreen head"
    );
    let stable = v.offset();
    v.frame(vec![]);
    assert_eq!(
        v.offset(),
        stable,
        "hysteresis must not chase a stationary head"
    );
    assert_eq!(v.offset().y, y);
    assert_eq!(v.app.studio.playhead, 2000);
    assert!(v.app.studio.playing);
    assert_eq!(v.app.timeline.zoom, 2.0);
    assert_eq!(v.app.studio.project, project);
    assert_eq!(v.app.studio.gesture_stamp(), history);
}
#[test]
fn paused_idle_follow_off_and_explicit_seek_next_frame() {
    let mut v = View::new();
    v.app.studio.playhead = 2000;
    v.frame(vec![]);
    assert_eq!(v.offset().x, 0.0);
    v.app.timeline.follow.enabled = false;
    v.app.studio.playing = true;
    v.app.seek_ui(2000);
    assert!(
        !v.app.studio.playing,
        "seek must retain Studio pause semantics"
    );
    v.frame(vec![]);
    assert_eq!(v.offset().x, 0.0);
    v.app.timeline.follow.enabled = true;
    v.app.seek_ui(2000); // Same-frame target still constitutes explicit navigation.
    v.frame(vec![]);
    assert!(v.offset().x > 2000.0);
    let x = v.offset().x;
    v.app.studio.playhead = 0; // Ended/poll/undo is NOT seek intent.
    v.frame(vec![]);
    assert_eq!(v.offset().x, x);
}
#[test]
fn manual_horizontal_wheel_suspends_until_explicit_navigation() {
    let mut v = View::new();
    v.app.studio.playing = true;
    v.frame(vec![]);
    let pos = v.app.timeline.follow.measured.unwrap().viewport.center();
    v.frame(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-140.0, 0.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(v.app.timeline.follow.suspended);
    v.app.studio.playhead = 3000;
    for _ in 0..20 {
        v.frame(vec![]);
    }
    let manual = v.offset().x;
    v.frame(vec![]);
    assert_eq!(v.offset().x, manual);
    assert!(manual < 1000.0);
    v.app.seek_ui(3000);
    v.frame(vec![]);
    assert!(v.offset().x > 4000.0);
}
#[test]
fn press_before_drag_threshold_and_release_freeze_center() {
    let mut v = View::new();
    let pos = v.app.timeline.follow.measured.unwrap().viewport.center();
    v.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    v.app.studio.playhead = 2000;
    v.app.center_playhead_ui();
    v.frame(vec![egui::Event::PointerMoved(pos + egui::vec2(1.0, 0.0))]);
    assert_eq!(v.offset().x, 0.0);
    v.frame(vec![button(pos, false)]);
    assert_eq!(
        v.offset().x,
        0.0,
        "release frame must retain captured geometry"
    );
    // The click itself may seek; restore a head without introducing another intent.
    v.app.studio.playhead = 2000;
    v.frame(vec![]);
    assert!(v.offset().x > 2000.0);
}
#[test]
fn center_works_with_follow_off_and_preserves_vertical_offset() {
    let mut v = View::new();
    v.position(0.0, 70.0);
    let y = v.offset().y;
    v.app.timeline.follow.enabled = false;
    v.app.studio.playhead = 2000;
    v.app.center_playhead_ui();
    v.frame(vec![]);
    let m = v.app.timeline.follow.measured.unwrap();
    let expected = HEADER + 4000.0 - m.viewport.width() * 0.5;
    assert!((m.offset.x - expected).abs() < 1.0);
    assert_eq!(m.offset.y, y);
    v.frame(vec![]);
    assert_eq!(v.offset(), m.offset);
}
#[test]
fn finite_bounded_math_handles_threshold_end_tiny_negative_and_short_content() {
    assert_eq!(reveal_x(0.0, 500.0, 2000.0, 20, 2.0, false), 0.0);
    assert_eq!(reveal_x(0.0, 500.0, 2000.0, 152, 2.0, false), 277.0);
    assert_eq!(reveal_x(800.0, 500.0, 2000.0, 0, 2.0, false), 0.0);
    assert_eq!(reveal_x(400.0, 500.0, 200.0, i64::MAX, 16.0, true), 0.0);
    for width in [0.0, 1.0, 20.0, 500.0] {
        for frame in [i64::MIN, -1, 0, i64::MAX] {
            let x = reveal_x(-10.0, width, 10000.0, frame, 16.0, true);
            assert!(x.is_finite() && x >= 0.0 && x <= 10000.0 - width);
        }
    }
    assert!(
        reveal_x(
            f32::NAN,
            f32::NAN,
            f32::INFINITY,
            i64::MAX,
            f32::INFINITY,
            false
        )
        .is_finite()
    );
}
#[test]
fn native_end_and_center_shortcuts_reveal_without_editing_or_y_scroll() {
    let mut v = View::new();
    v.position(0.0, 70.0);
    let y = v.offset().y;
    let project = v.app.studio.project.clone();
    let history = v.app.studio.gesture_stamp();
    let key = |key| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    v.frame(vec![key(egui::Key::End)]);
    assert_eq!(v.app.studio.playhead, v.app.total() - 1);
    assert!(!v.app.studio.playing);
    assert!(v.offset().x > 4000.0);
    assert_eq!(v.offset().y, y);
    v.app.timeline.follow.enabled = false;
    v.position(0.0, y);
    v.frame(vec![key(egui::Key::F)]);
    assert!(v.offset().x > 4000.0);
    assert_eq!(v.offset().y, y);
    assert_eq!(v.app.studio.project, project);
    assert_eq!(v.app.studio.gesture_stamp(), history);
}
#[test]
fn native_zoom_and_fit_preserve_y_and_fit_clears_pending_reveal() {
    let mut v = View::new();
    v.position(1500.0, 70.0);
    let y = v.offset().y;
    let label = |v: &View, name: &str| {
        v.output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("rendered viewport control")
    };
    let old_zoom = v.app.timeline.zoom;
    let old_x = v.offset().x;
    let zoom = label(&v, "Zoom");
    let slider = egui::pos2(zoom.right() + 65.0, zoom.center().y);
    v.frame(vec![
        egui::Event::PointerMoved(slider),
        button(slider, true),
    ]);
    v.frame(vec![button(slider, false)]);
    assert_ne!(v.app.timeline.zoom, old_zoom, "native slider changes zoom");
    let expected = (HEADER + (old_x - HEADER) / old_zoom * v.app.timeline.zoom).max(0.0);
    let m = v.app.timeline.follow.measured.unwrap();
    let bounded = expected.min((m.content.x - m.viewport.width()).max(0.0));
    assert!(
        (v.offset().x - bounded).abs() < 2.0,
        "zoom rebases the left content frame"
    );
    assert_eq!(v.offset().y, y);
    let fit = label(&v, "Fit").center();
    v.frame(vec![egui::Event::PointerMoved(fit), button(fit, true)]);
    v.app.studio.playhead = 4000;
    v.app.studio.playing = true;
    v.app.center_playhead_ui();
    v.frame(vec![button(fit, false)]);
    assert_eq!(
        v.offset().x,
        0.0,
        "Fit wins over queued follow/Center in its frame"
    );
    assert_eq!(v.offset().y, y);
    assert!(!v.app.timeline.follow.reveal);
    assert!(!v.app.timeline.follow.center);
}
impl View {
    fn label(&self, name: &str) -> egui::Rect {
        self.output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("rendered label")
    }
    fn click(&mut self, pos: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        self.frame(vec![button(pos, false)]);
    }
    fn repaint_delay(&self) -> std::time::Duration {
        self.output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }
}
#[test]
fn review_header_flag_clicks_commit_once_without_viewport_motion() {
    let mut v = View::new();
    for label in ["M", "H", "L"] {
        let before = v.app.studio.project.clone();
        let offset = v.offset();
        let pos = v.label(label).center();
        v.click(pos);
        assert_ne!(
            v.app.studio.project, before,
            "header {label} click must commit"
        );
        assert_eq!(v.offset(), offset);
        v.app.studio.undo();
        assert_eq!(v.app.studio.project, before, "one undo per header click");
        v.frame(vec![]);
    }
}
#[test]
fn review_empty_track_remove_is_not_disabled_by_its_own_press() {
    let mut v = View::new();
    let before = v.app.studio.project.clone();
    let lock = v.label("L");
    let remove = v
        .output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.pos.x > lock.right() && (t.pos.y - lock.top()).abs() < 5.0 =>
            {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
        .expect("remove empty track widget");
    v.click(remove);
    assert_eq!(v.app.studio.project.tracks.len(), before.tracks.len() - 1);
    v.app.studio.undo();
    assert_eq!(v.app.studio.project, before);
}
#[test]
fn review_follow_off_seek_discards_intent_and_settles() {
    let mut v = View::new();
    v.app.timeline.follow.enabled = false;
    v.app.seek_ui(3000);
    for _ in 0..10 {
        v.frame(vec![]);
    }
    assert!(
        !v.app.timeline.follow.reveal,
        "disabled reveal must be discarded"
    );
    assert_eq!(v.offset().x, 0.0);
    assert!(!v.app.studio.playing);
    assert!(v.repaint_delay() > std::time::Duration::ZERO);
}
#[test]
fn review_modal_and_capture_deferred_center_do_not_repaint_spin() {
    let mut v = View::new();
    v.app
        .open_path_dialog(crate::ui::dialogs::PathKind::Save, None);
    v.app.studio.playhead = 3000;
    v.app.center_playhead_ui();
    for _ in 0..10 {
        v.frame(vec![]);
    }
    assert_eq!(v.offset().x, 0.0);
    assert!(
        v.repaint_delay() > std::time::Duration::ZERO,
        "modal-deferred intent cannot progress"
    );
    v.app.dialog = None;
    v.frame(vec![]);
    assert!(v.offset().x > 4000.0);
    let stable = v.offset();
    v.frame(vec![]);
    assert_eq!(v.offset(), stable);
    v.position(0.0, 0.0);
    let pos = v.ruler().center();
    v.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    v.app.center_playhead_ui();
    for _ in 0..10 {
        v.frame(vec![]);
    }
    assert!(
        v.repaint_delay() > std::time::Duration::ZERO,
        "held capture cannot progress"
    );
}
#[test]
fn review_coalesced_ruler_press_move_out_and_release_freezes_before_geometry() {
    for release in [false, true] {
        let mut v = View::new();
        let press = v.ruler().left_center() + egui::vec2(100.0, 0.0);
        let outside = egui::pos2(1100.0, 10.0);
        v.app.studio.playhead = 3000;
        v.app.center_playhead_ui();
        let mut events = vec![
            egui::Event::PointerMoved(press),
            button(press, true),
            egui::Event::PointerMoved(outside),
        ];
        if release {
            events.push(button(outside, false));
        }
        v.frame(events);
        assert_eq!(
            v.offset().x,
            0.0,
            "native ruler press must freeze before adjustment, release={release}"
        );
    }
}
#[test]
fn review_coalesced_caption_press_move_out_freezes_original_anchor() {
    for end in [None, Some(false), Some(true)] {
        let mut v = View::new();
        v.app.studio.playhead = 0;
        v.app.studio.add_subtitle_track();
        let track = v.app.studio.project.subtitle_tracks[0].id.clone();
        v.app.studio.add_subtitle(&track);
        v.frame(vec![]);
        let cue = v.app.studio.project.subtitle_tracks[0].cues[0].clone();
        let press = egui::pos2(v.ruler().left() + 40.0, v.ruler().bottom() + 20.0);
        let outside = egui::pos2(1100.0, 10.0);
        v.app.studio.playhead = 3000;
        v.app.center_playhead_ui();
        let mut events = vec![
            egui::Event::PointerMoved(press),
            button(press, true),
            egui::Event::PointerMoved(outside),
        ];
        if let Some(cancel) = end {
            if cancel {
                events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            events.push(button(outside, false));
        }
        v.frame(events);
        assert_eq!(
            v.offset().x,
            0.0,
            "capture must protect the entire native event batch"
        );
        assert_eq!(v.app.timeline.caption_capture, end.is_none());
        assert_eq!(v.app.studio.selected_subtitle().unwrap().1.id, cue.id);
        if end == Some(true) {
            assert_eq!(
                v.app.studio.project.subtitle_tracks[0].cues[0], cue,
                "Escape cancels without an edit"
            );
        }
    }
}
#[test]
fn review_enter_during_smooth_horizontal_tail_suspends_before_follow() {
    let mut v = View::new();
    v.frame(vec![
        egui::Event::PointerMoved(egui::pos2(995.0, 2.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(-8.0, 0.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(!v.app.timeline.follow.suspended);
    let enter = v.app.timeline.follow.measured.unwrap().viewport.center();
    v.app.studio.playhead = 3000;
    v.app.studio.playing = true;
    v.frame(vec![egui::Event::PointerMoved(enter)]);
    assert!(
        v.app.timeline.follow.suspended,
        "smooth-only input over timeline is manual navigation"
    );
    assert!(v.offset().x < 1000.0);
    for _ in 0..20 {
        v.frame(vec![]);
    }
    assert!(v.offset().x < 1000.0);
}
#[test]
fn review_document_reset_preserves_preference_clears_transients_and_real_scroll_state() {
    let mut v = View::new();
    v.position(2300.0, 70.0);
    let id = v.app.timeline.follow.measured.unwrap().id;
    v.app.timeline.follow.enabled = false;
    v.app.timeline.follow.suspended = true;
    v.app.timeline.follow.reveal = true;
    v.app.timeline.follow.center = true;
    v.app.timeline.follow.was_playing = true;
    v.app.timeline.follow.pointer_capture = true;
    v.app.timeline.caption_capture = true;
    let zoom = v.app.timeline.zoom;
    v.app.reset_timeline_view_ui(&v.ctx);
    assert!(!v.app.timeline.follow.enabled);
    assert!(!v.app.timeline.follow.suspended);
    assert!(!v.app.timeline.follow.reveal);
    assert!(!v.app.timeline.follow.center);
    assert!(!v.app.timeline.follow.was_playing);
    assert!(!v.app.timeline.follow.pointer_capture);
    assert!(!v.app.timeline.caption_capture);
    assert!(v.app.timeline.follow.measured.is_none());
    assert_eq!(
        egui::scroll_area::State::load(&v.ctx, id).unwrap().offset,
        egui::Vec2::ZERO
    );
    assert_eq!(v.app.timeline.zoom, zoom);
    v.frame(vec![]);
    assert_eq!(v.offset(), egui::Vec2::ZERO);
    // Lost measurements must not prevent resetting the subsequently resolved actual ID.
    v.position(1700.0, 50.0);
    v.app.timeline.follow.measured = None;
    v.app.reset_timeline_view_ui(&v.ctx);
    v.frame(vec![]);
    assert_eq!(v.offset(), egui::Vec2::ZERO);
}
#[test]
fn review_different_caption_capture_blocks_header_edits() {
    let mut v = View::new();
    let pos = v.label("M").center();
    let before = v.app.studio.project.clone();
    v.app.timeline.caption_capture = true;
    v.click(pos);
    assert_eq!(v.app.studio.project, before);
}
#[test]
fn stationary_clip_drag_extends_short_timeline_and_commits_last_preview() {
    let mut v = View::new();
    v.app = crate::ui::tests::populated();
    v.app.timeline.zoom = 1.0;
    v.app.timeline.snapping = false;
    v.frame(vec![]);
    v.frame(vec![]);
    let before = v.app.studio.project.clone();
    let row = before
        .tracks
        .iter()
        .rev()
        .position(|t| t.id == "track-1")
        .unwrap();
    let press = egui::pos2(
        v.ruler().left() + 70.0,
        v.ruler().bottom() + (row as f32 + 0.5) * ROW,
    );
    let viewport = v.app.timeline.follow.measured.unwrap().viewport;
    let edge = egui::pos2(viewport.right() - 5.0, press.y);
    v.frame(vec![egui::Event::PointerMoved(press), button(press, true)]);
    v.frame(vec![egui::Event::PointerMoved(edge)]);
    for _ in 0..120 {
        v.frame(vec![]);
    }
    assert!(v.offset().x > viewport.width());
    assert!(v.repaint_delay().is_zero());
    assert_eq!(v.app.studio.project, before);
    let right = v.offset().x;
    let left = egui::pos2(viewport.left() + 5.0, press.y);
    v.frame(vec![egui::Event::PointerMoved(left)]);
    for _ in 0..5 {
        v.frame(vec![]);
    }
    assert!(v.offset().x < right);
    v.frame(vec![egui::Event::PointerMoved(edge)]);
    let offset = v.offset();
    let preview = v.app.timeline.drag.as_ref().unwrap().delta + 30;
    assert!(preview > 1000);
    v.frame(vec![button(edge, false)]);
    assert!(v.app.timeline.drag.is_none());
    assert_eq!(v.offset(), offset);
    assert_eq!(
        v.app.studio.project.find_clip("test-clip").unwrap().1.start,
        Frame(preview)
    );
    for _ in 0..10 {
        v.frame(vec![]);
    }
    assert_eq!(v.offset(), offset);
    v.app.studio.undo();
    assert_eq!(v.app.studio.project, before);
}
#[test]
fn drag_edge_scroll_stops_at_origin_and_away_from_edges() {
    let m = View::new().app.timeline.follow.measured.unwrap();
    assert_eq!(follow::drag_scroll_x(m, m.viewport.left(), 0.02), None);
    assert_eq!(follow::drag_scroll_x(m, m.viewport.center().x, 0.02), None);
    let right = m.viewport.right();
    let near = follow::drag_scroll_x(m, right - 20.0, 0.02).unwrap();
    let far = follow::drag_scroll_x(m, right, 0.02).unwrap();
    assert!(far > near);
    assert!(near > 0.0);
}
