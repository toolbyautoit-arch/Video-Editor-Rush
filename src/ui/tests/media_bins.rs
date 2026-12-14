//! Real RawInput named-bin widget regressions.
use super::super::media_bin::named_bins::BinFilter;
use super::*;
use crate::timeline::{AssetId, MediaBin};
struct BinEditor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
    size: egui::Vec2,
    controls_only: bool,
}
impl BinEditor {
    fn new() -> Self {
        let mut editor = Self {
            app: populated(),
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            size: egui::vec2(1280.0, 900.0),
            controls_only: false,
        };
        editor.frame(vec![]);
        editor.frame(vec![]);
        editor
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 0.15;
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| {
                if self.controls_only {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        self.app.media_bin(ui);
                    });
                } else {
                    self.app.show(ctx);
                }
            },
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
            .rev()
            .find_map(|s| find(&s.shape, label))
            .unwrap_or_else(|| panic!("actual named-bin widget {label:?} absent"))
    }
    fn click_at(&mut self, p: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(p), pointer(p, true)]);
        self.frame(vec![pointer(p, false)]);
        self.frame(vec![]);
    }
    fn click(&mut self, label: &str) {
        self.click_at(self.rect(label).center());
    }
    fn text_at(&mut self, p: egui::Pos2, value: &str) {
        self.click_at(p);
        self.frame(vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(value.into()),
        ]);
    }
    fn create(&mut self, name: &str) -> String {
        self.click("Manage bins");
        self.text_at(self.rect("New bin name").center(), name);
        self.click("Create bin");
        self.app
            .studio
            .project
            .media_bins
            .last()
            .unwrap_or_else(|| panic!("create failed: {}", self.app.studio.status))
            .id
            .clone()
    }
}
fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}
fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
#[test]
fn media_bins_create_rename_unfile_sources_one_undo() {
    let mut e = BinEditor::new();
    e.rect("1/1 source files");
    let before = e.app.studio.project.clone();
    let id = e.create("  News  ");
    assert_eq!(e.app.named_bins.filter, BinFilter::Named(id.clone()));
    assert_eq!(e.app.studio.project.media_bin(&id).unwrap().name, "News");
    let label = e.rect("Bin name");
    e.text_at(
        egui::pos2(label.right() + 30.0, label.center().y),
        " Renamed ",
    );
    e.click("Rename bin");
    assert_eq!(e.app.studio.project.media_bin(&id).unwrap().name, "Renamed");
    e.app.studio.undo();
    e.frame(vec![]);
    assert_eq!(e.app.studio.project.media_bin(&id).unwrap().name, "News");
    e.click("Unfile sources");
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.named_bins.filter, BinFilter::All);
    e.app.studio.undo();
    assert_eq!(e.app.studio.project.media_bin(&id).unwrap().name, "News");
}
#[test]
fn media_bins_move_requires_explicit_apply_and_labels_hidden_source() {
    let mut e = BinEditor::new();
    e.click("VID  clip.mp4");
    let selected = e.app.selected_asset.clone();
    let id = e.create("News");
    e.rect("0/1 source files");
    e.rect("Selected source is hidden by the current bin/search filter: clip.mp4");
    let before = e.app.studio.project.clone();
    e.click("Unfiled");
    e.click("News");
    assert_eq!(e.app.studio.project, before, "destination is only a draft");
    e.click("Apply");
    assert_eq!(
        e.app
            .studio
            .project
            .asset_bins
            .get(selected.as_ref().unwrap()),
        Some(&id)
    );
    assert_eq!(e.app.selected_asset, selected);
    e.app.studio.undo();
    assert_eq!(e.app.studio.project, before);
}
#[test]
fn media_bins_filter_search_counts_and_typed_labels() {
    let mut e = BinEditor::new();
    e.app.studio.project.media_bins = vec![
        MediaBin {
            id: "all-bin".into(),
            name: "All".into(),
        },
        MediaBin {
            id: "empty".into(),
            name: "Empty".into(),
        },
    ];
    e.frame(vec![]);
    e.click("All");
    e.click("Empty");
    assert_eq!(e.app.named_bins.filter, BinFilter::Named("empty".into()));
    e.rect("0/1 source files");
    e.click("Manage bins"); // Rename TextEdit now also displays "Empty".
    // Locate the filter by its stable adjacent label, not the identical
    // selected label / rename TextEdit / popup option text.
    let label = e.rect("Bin:");
    e.click_at(egui::pos2(label.right() + 40.0, label.center().y));
    e.click("Unfiled");
    assert_eq!(e.app.named_bins.filter, BinFilter::Unfiled);
    e.rect("1/1 source files");
    e.text_at(e.rect("Search media...").center(), "CLIP");
    e.rect("1/1 source files");
    let p = e.rect("CLIP").center();
    e.text_at(p, "no-match");
    e.rect("0/1 source files");
}
#[test]
fn media_bins_drafts_reload_for_snapshot_history_and_selected_identity() {
    let mut e = BinEditor::new();
    let id = e.create("News");
    e.app.studio.project.media_bins[0].name = "External".into();
    e.frame(vec![]);
    e.rect("Bins/source changed: drafts reloaded.");
    e.click("Rename bin");
    assert_eq!(
        e.app.studio.project.media_bin(&id).unwrap().name,
        "External"
    );
    e.app.studio.edit(Edit::SetNotes {
        notes: "ABA".into(),
    });
    e.app.studio.undo();
    e.frame(vec![]);
    e.rect("Bins/source changed: drafts reloaded.");
    e.app.studio.project.media_bins.clear();
    e.frame(vec![]);
    assert_eq!(e.app.named_bins.filter, BinFilter::All);
    e.app.show_bin = false;
    e.app.studio.new_project();
    e.frame(vec![]);
    assert_eq!(e.app.named_bins.filter, BinFilter::All);
}
#[test]
fn media_bins_save_guard_and_name_text_focus() {
    let mut e = BinEditor::new();
    e.click("Manage bins");
    e.text_at(e.rect("New bin name").center(), "Draft");
    let before = e.app.studio.project.clone();
    e.frame(vec![
        key(egui::Key::Delete, egui::Modifiers::NONE),
        key(egui::Key::S, egui::Modifiers::NONE),
    ]);
    assert_eq!(e.app.studio.project, before);
    e.app.studio.saving = true;
    e.frame(vec![]);
    e.click("Create bin");
    assert_eq!(e.app.studio.project, before);
}
#[test]
fn media_bins_selected_asset_identity_is_not_retargeted_by_search() {
    let mut e = BinEditor::new();
    e.click("VID  clip.mp4");
    e.text_at(e.rect("Search media...").center(), "hidden");
    assert_eq!(
        e.app.selected_asset,
        Some(AssetId::new("source-1").unwrap())
    );
    e.rect("Selected source is hidden by the current bin/search filter: clip.mp4");
}

#[test]
fn media_bins_management_disclosure_preserves_small_window_source_controls() {
    let mut e = BinEditor::new();
    e.size = egui::vec2(1000.0, 760.0);
    e.frame(vec![]);
    e.click("VID  clip.mp4");
    e.rect("Apply range");
    e.click("Manage bins");
    e.rect("Create bin");
    // Opening management grows the outer panel and repositions its viewport.
    // The header remains reachable with an ordinary wheel up.
    e.frame(vec![
        egui::Event::PointerMoved(egui::pos2(180.0, 350.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 1000.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..5 {
        e.frame(vec![]);
    }
    e.click("Manage bins");
    e.frame(vec![
        egui::Event::PointerMoved(egui::pos2(180.0, 350.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1000.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..5 {
        e.frame(vec![]);
    }
    e.rect("Apply range");
    e.rect("+ Add to selected track");
}

#[test]
fn media_bins_modal_pending_save_and_asset_drop_block_real_mutation_clicks() {
    for guard in 0..3 {
        let mut e = BinEditor::new();
        e.click("VID  clip.mp4");
        e.create("News");
        // Render production controls without show() consuming pending_save or
        // drawing a modal over them: this isolates the final dispatch guard.
        e.controls_only = true;
        e.frame(vec![]);
        e.text_at(e.rect("New bin name").center(), "Blocked");
        e.click("Unfiled");
        e.click("News");
        let before = e.app.studio.project.clone();
        match guard {
            0 => e.app.dialog = Some(Dialog::Help),
            1 => e.app.pending_save = Some(Intent::New),
            _ => egui::DragAndDrop::set_payload(
                &e.ctx,
                media_bin::AssetDrop(e.app.selected_asset.clone().unwrap()),
            ),
        }
        e.frame(vec![]);
        for action in ["Create bin", "Rename bin", "Unfile sources", "Apply"] {
            if guard == 2 {
                egui::DragAndDrop::set_payload(
                    &e.ctx,
                    media_bin::AssetDrop(e.app.selected_asset.clone().unwrap()),
                );
            }
            e.click(action);
            assert_eq!(e.app.studio.project, before, "guard {guard}: {action}");
        }
    }
}
