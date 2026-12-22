//! Persistent egui context tests using native secondary-button events.
use crate::timeline::{Edit, TrackKind};
use crate::ui::{DesktopApp, egui};

struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
}
impl Editor {
    fn new() -> Self {
        let mut app = crate::ui::tests::populated();
        app.studio.selected_track = "track-2".into();
        let mut e = Self {
            app,
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
        };
        e.frame(vec![]);
        e.frame(vec![]);
        e
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 1.0 / 60.0;
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
    }
    fn find(&self, predicate: impl Fn(&egui::Shape) -> Option<egui::Rect>) -> Option<egui::Rect> {
        fn visit(
            s: &egui::Shape,
            p: &impl Fn(&egui::Shape) -> Option<egui::Rect>,
        ) -> Option<egui::Rect> {
            p(s).or_else(|| {
                if let egui::Shape::Vec(v) = s {
                    v.iter().find_map(|s| visit(s, p))
                } else {
                    None
                }
            })
        }
        self.output
            .shapes
            .iter()
            .find_map(|s| visit(&s.shape, &predicate))
    }
    fn text(&self, label: &str) -> Option<egui::Rect> {
        self.find(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
    }
    fn point(&self, id: &str, header: bool, frame: i64) -> egui::Pos2 {
        let ruler = self
            .find(|s| match s {
                egui::Shape::Rect(r) if r.fill == crate::ui::PANEL && r.rect.height() == 27.0 => {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap();
        let row = self
            .app
            .studio
            .project
            .tracks
            .iter()
            .rev()
            .position(|t| t.id == id)
            .unwrap();
        egui::pos2(
            if header {
                ruler.left() - 110.0
            } else {
                ruler.left() + frame as f32 * self.app.timeline.zoom
            },
            ruler.bottom()
                + (row + self.app.studio.project.subtitle_tracks.len()) as f32 * 55.0
                + 15.0,
        )
    }
    fn button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }
    fn click(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        self.frame(vec![
            egui::Event::PointerMoved(pos),
            Self::button(pos, button, true),
        ]);
        self.frame(vec![Self::button(pos, button, false)]);
        self.frame(vec![]);
    }
    fn menu(&mut self, id: &str, header: bool) {
        self.click(self.point(id, header, 200), egui::PointerButton::Secondary);
    }
    fn activate(&mut self, label: &str) {
        let p = self
            .text(label)
            .unwrap_or_else(|| panic!("missing rendered action {label}"))
            .center();
        self.click(p, egui::PointerButton::Primary);
    }
}
fn escape() -> egui::Event {
    key(egui::Key::Escape)
}
fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn track_context_all_four_insert_positions_use_clicked_not_selected() {
    for (kind, label, above) in [
        (TrackKind::Video, "Insert Video Track Above", true),
        (TrackKind::Video, "Insert Video Track Below", false),
        (TrackKind::Audio, "Insert Audio Track Above", true),
        (TrackKind::Audio, "Insert Audio Track Below", false),
    ] {
        for header in [true, false] {
            let mut e = Editor::new();
            let before = e.app.studio.project.clone();
            let selected = e.app.studio.selected.clone();
            e.menu("track-1", header);
            assert_eq!(e.app.studio.selected, selected);
            assert_eq!(e.app.studio.selected_track, "track-2");
            assert!(e.app.timeline.drag.is_none());
            e.activate(label);
            let tracks = &e.app.studio.project.tracks;
            assert_eq!(tracks.len(), 3);
            let index = usize::from(above);
            assert_eq!(tracks[index].kind, kind);
            assert!(!before.tracks.iter().any(|t| t.id == tracks[index].id));
            assert_eq!(tracks[usize::from(!above)].id, "track-1");
            assert_eq!(tracks[2].id, "track-2");
            let new = e.point(&tracks[index].id, true, 0);
            let anchor = e.point("track-1", true, 0);
            assert_eq!(new.y < anchor.y, above);
            e.app.studio.undo();
            assert_eq!(e.app.studio.project, before);
        }
    }
}
#[test]
fn track_context_dismiss_and_clip_ruler_secondary_have_no_side_effects() {
    let mut e = Editor::new();
    let before = e.app.studio.project.clone();
    let selected = e.app.studio.selected.clone();
    let playhead = e.app.studio.playhead;
    e.menu("track-1", true);
    e.frame(vec![escape()]);
    assert!(e.text("Insert Video Track Above").is_none());
    e.click(
        e.point("track-1", false, 70),
        egui::PointerButton::Secondary,
    );
    assert!(e.text("Insert Video Track Above").is_none());
    let mut p = e.point("track-1", false, 70);
    p.y -= 80.0;
    e.click(p, egui::PointerButton::Secondary);
    assert!(e.text("Insert Video Track Above").is_none());
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.selected, selected);
    assert_eq!(e.app.studio.playhead, playhead);
    assert!(e.app.timeline.drag.is_none());
}
#[test]
fn track_context_populated_remove_requires_confirmation_cancel_and_undo() {
    for cancel in [true, false] {
        let mut e = Editor::new();
        let before = e.app.studio.project.clone();
        e.menu("track-1", true);
        e.activate("Remove Track…");
        assert!(e.app.dialog.is_some());
        assert_eq!(e.app.studio.project, before);
        assert!(
            e.text("1 clip(s) and their incident transitions will leave the timeline.")
                .is_some()
        );
        assert!(e.text("Media assets and source files are kept.").is_some());
        if cancel {
            e.activate("Cancel");
            assert_eq!(e.app.studio.project, before);
        } else {
            e.activate("Remove track");
            assert!(e.app.studio.project.track("track-1").is_none());
            assert_eq!(e.app.studio.project.assets, before.assets);
            e.app.studio.undo();
            assert_eq!(e.app.studio.project, before);
            e.app.studio.redo();
            assert!(e.app.studio.project.track("track-1").is_none());
        }
    }
}
#[test]
fn track_context_empty_removal_immediate_and_locked_rejected() {
    let mut e = Editor::new();
    e.menu("track-2", true);
    e.activate("Remove Track…");
    assert!(e.app.studio.project.track("track-2").is_none());
    assert!(e.app.dialog.is_none());
    e.app.studio.project.tracks[0].locked = true;
    e.frame(vec![]);
    let before = e.app.studio.project.clone();
    e.menu("track-1", true);
    e.activate("Remove Track…");
    assert_eq!(e.app.studio.project, before);
    assert!(e.app.dialog.is_none());
}
#[test]
fn track_context_menu_and_confirmation_reject_stale_stamp() {
    for confirmation in [false, true] {
        for change in 0..3 {
            let mut e = Editor::new();
            e.menu("track-1", true);
            if confirmation {
                e.activate("Remove Track…");
            }
            let original = e.app.studio.project.clone();
            match change {
                0 => e.app.studio.edit(Edit::SetNotes {
                    notes: "changed".into(),
                }),
                1 => {
                    e.app.studio.edit(Edit::SetNotes {
                        notes: "ABA".into(),
                    });
                    e.app.studio.undo();
                }
                _ => {
                    e.app.studio.new_project();
                    e.app.studio.project = original;
                }
            }
            let before = e.app.studio.project.clone();
            e.activate(if confirmation {
                "Remove track"
            } else {
                "Insert Video Track Above"
            });
            assert_eq!(e.app.studio.project, before);
        }
    }
}
#[test]
fn track_context_confirmation_blocks_background_inputs_and_escape_release() {
    let mut e = Editor::new();
    let background = e.point("track-1", false, 90);
    e.menu("track-1", true);
    e.activate("Remove Track…");
    let before = e.app.studio.project.clone();
    let selection = e.app.studio.selected.clone();
    let playhead = e.app.studio.playhead;
    e.frame(vec![key(egui::Key::Delete), key(egui::Key::Space)]);
    e.click(background, egui::PointerButton::Primary);
    e.frame(vec![
        egui::Event::PointerMoved(background),
        Editor::button(background, egui::PointerButton::Primary, true),
    ]);
    e.frame(vec![egui::Event::PointerMoved(
        background + egui::vec2(35.0, 0.0),
    )]);
    e.frame(vec![Editor::button(
        background + egui::vec2(35.0, 0.0),
        egui::PointerButton::Primary,
        false,
    )]);
    e.time += 1.0 / 60.0;
    e.output = e.ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            time: Some(e.time),
            dropped_files: vec![egui::DroppedFile {
                path: Some("C:/workspace/background.mp4".into()),
                ..Default::default()
            }],
            ..Default::default()
        },
        |ctx| e.app.show(ctx),
    );
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.selected, selection);
    assert_eq!(e.app.studio.playhead, playhead);
    assert!(!e.app.studio.playing);
    let confirm = e.text("Remove track").unwrap().center();
    e.frame(vec![
        egui::Event::PointerMoved(confirm),
        Editor::button(confirm, egui::PointerButton::Primary, true),
    ]);
    e.frame(vec![
        escape(),
        Editor::button(confirm, egui::PointerButton::Primary, false),
    ]);
    assert!(e.app.dialog.is_none());
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn track_context_guards_saving_modal_caption_and_payload() {
    for guard in 0..5 {
        let mut e = Editor::new();
        let before = e.app.studio.project.clone();
        match guard {
            0 => e.app.studio.saving = true,
            1 => e.app.dialog = Some(crate::ui::Dialog::Help),
            2 => e.app.timeline.caption_capture = true,
            3 => {
                e.app.pending_save = Some(crate::ui::actions::Intent::New);
                e.app.studio.saving = true;
            }
            _ => egui::DragAndDrop::set_payload(&e.ctx, 123_u32),
        }
        e.menu("track-1", true);
        assert!(
            e.text("Insert Video Track Above").is_none(),
            "guard {guard}"
        );
        assert_eq!(e.app.studio.project, before);
    }
}

#[test]
fn track_context_removes_final_media_track_without_replacement() {
    let mut e = Editor::new();
    e.menu("track-2", true);
    e.activate("Remove Track…");
    let before = e.app.studio.project.clone();
    e.menu("track-1", true);
    e.activate("Remove Track…");
    e.activate("Remove track");
    assert!(e.app.studio.project.tracks.is_empty());
    assert!(e.app.studio.selected.is_none());
    assert_eq!(e.app.studio.project.assets, before.assets);
    e.app.studio.undo();
    assert_eq!(e.app.studio.project, before);
}
