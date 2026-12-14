use super::*;
struct SourceEditor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
    size: egui::Vec2,
}
impl SourceEditor {
    fn new(size: egui::Vec2) -> Self {
        let mut editor = Self {
            app: populated(),
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            size,
        };
        editor.frame(vec![]);
        editor.frame(vec![]);
        editor.click("VID  clip.mp4");
        editor.frame(vec![]);
        editor
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 0.02;
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
    }
    fn rect(&self, label: &str) -> egui::Rect {
        fn find(shape: &egui::Shape, label: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        self.output
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, label))
            .unwrap_or_else(|| panic!("real source widget {label:?} must be rendered"))
    }
    fn click(&mut self, label: &str) {
        let pos = self.rect(label).center();
        self.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        self.frame(vec![button(pos, false)]);
        self.frame(vec![]); // Let layout changes settle before locating the next widget.
    }
}
fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}
#[test]
fn source_controls_real_clicks_are_reachable_at_supported_sizes_without_mutating_on_selection() {
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut editor = SourceEditor::new(size);
        let before = editor.app.studio.project.clone();
        editor.click("Set In");
        editor.click("Set Out");
        editor.rect("Apply range");
        editor.rect("Reset range");
        assert_eq!(
            editor.app.studio.project, before,
            "draft buttons never edit the project"
        );
    }
}
use crate::timeline::{AssetId, SourceFrame, SourceRange};
fn range(editor: &SourceEditor) -> SourceRange {
    editor
        .app
        .studio
        .project
        .source_range(&AssetId::new("source-1").unwrap())
        .unwrap()
}
#[test]
fn source_apply_reset_and_add_are_real_clicks_with_one_undo_each() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    let before = editor.app.studio.project.clone();
    editor.click("Set Out");
    assert_eq!(editor.app.studio.project, before);
    editor.click("Apply range");
    assert_eq!(range(&editor).out_frame, SourceFrame::integer(1));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
    editor.frame(vec![]);
    editor.click("Set Out");
    editor.click("Apply range");
    let trimmed = editor.app.studio.project.clone();
    editor.click("+ Add to selected track");
    let track = editor.app.studio.project.track("track-1").unwrap();
    assert_eq!(
        track.clips.last().unwrap().out_frame,
        SourceFrame::integer(1)
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, trimmed);
    editor.frame(vec![]);
    editor.click("Reset range");
    assert_eq!(range(&editor).out_frame, SourceFrame::integer(300));
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, trimmed);
}
#[test]
fn source_fractional_bounds_render_exact_and_require_explicit_integer_replacement() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    let id = AssetId::new("source-1").unwrap();
    let fractional = SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(91, 2).unwrap(),
    };
    editor
        .app
        .studio
        .set_source_range(id.clone(), Some(fractional));
    editor.frame(vec![]);
    editor.rect("In 1/2; Out 91/2 (exclusive)");
    let before = editor.app.studio.project.clone();
    editor.click("Apply range");
    assert_eq!(editor.app.studio.project, before);
    editor.click("Replace with integer bounds");
    assert_eq!(editor.app.studio.project, before);
    editor.click("Apply range");
    assert_eq!(
        range(&editor),
        SourceRange {
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(300)
        }
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn source_stale_draft_is_discarded_after_history_aba_and_same_id_replacement() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    editor.click("Set Out");
    editor.app.studio.edit(Edit::SetNotes {
        notes: "revision".into(),
    });
    editor.app.studio.undo();
    editor.frame(vec![]);
    editor.click("Apply range");
    assert_eq!(range(&editor).out_frame, SourceFrame::integer(300));
    editor.click("Set Out");
    let id = AssetId::new("source-1").unwrap();
    editor.app.studio.project.assets.get_mut(&id).unwrap().path = "replacement.mp4".into();
    editor.frame(vec![]);
    editor.click("Apply range");
    assert_eq!(range(&editor).out_frame, SourceFrame::integer(300));
}
#[test]
fn source_mutation_buttons_are_disabled_during_save_modal_and_asset_drag() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    editor.click("Set Out");
    let before = editor.app.studio.project.clone();
    editor.app.studio.saving = true;
    editor.frame(vec![]);
    editor.click("Apply range");
    editor.click("Reset range");
    editor.click("+ Add to selected track");
    assert_eq!(editor.app.studio.project, before);
    editor.app.studio.saving = false;
    editor.app.dialog = Some(Dialog::Help);
    editor.frame(vec![]);
    editor.click("Apply range");
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn source_cursor_text_owns_delete_and_selects_project_grid_bounds() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    // The numeric TextEdit sits immediately after its actual rendered Cursor label.
    let label = editor.rect("Cursor");
    let pos = egui::pos2(label.right() + 30.0, label.center().y);
    editor.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    editor.frame(vec![button(pos, false)]);
    let before = editor.app.studio.project.clone();
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    editor.frame(vec![
        key(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text("24".into()),
    ]);
    editor.frame(vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
    assert_eq!(
        editor.app.studio.project, before,
        "focused numeric edit must not delete selected timeline clip"
    );
    // Replace the complete text again using actual key/text input, then click Set In/Out.
    editor.frame(vec![
        key(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text("24".into()),
    ]);
    editor.click("Set In");
    editor.click("Set Out");
    editor.click("Apply range");
    assert_eq!(
        range(&editor),
        SourceRange {
            in_frame: SourceFrame::integer(24),
            out_frame: SourceFrame::integer(25)
        }
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}
#[test]
fn switching_source_discards_unapplied_draft_and_asset_drag_disables_apply() {
    let mut editor = SourceEditor::new(egui::vec2(1280.0, 900.0));
    editor.click("Set Out");
    let id = AssetId::new("second").unwrap();
    let mut asset = editor
        .app
        .studio
        .project
        .assets
        .values()
        .next()
        .unwrap()
        .clone();
    asset.path = "other.mp4".into();
    editor.app.studio.project.assets.insert(id.clone(), asset);
    editor.frame(vec![]);
    editor.click("VID  other.mp4");
    editor.click("Apply range");
    assert_eq!(
        editor
            .app
            .studio
            .project
            .source_range(&id)
            .unwrap()
            .out_frame,
        SourceFrame::integer(300)
    );
    editor.click("Set Out");
    let before = editor.app.studio.project.clone();
    let pos = editor.rect("VID  other.mp4").center();
    editor.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    editor.frame(vec![egui::Event::PointerMoved(pos + egui::vec2(15.0, 0.0))]);
    assert!(
        egui::DragAndDrop::has_payload_of_type::<media_bin::AssetDrop>(&editor.ctx),
        "real media row owns drag payload"
    );
    let apply = editor.rect("Apply range").center();
    editor.frame(vec![egui::Event::PointerMoved(apply), button(apply, false)]);
    assert_eq!(
        editor.app.studio.project, before,
        "asset drag release over Apply is not a range edit"
    );
}
