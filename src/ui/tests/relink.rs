//! Selected-source reconnect: real RawInput and canonical provenance regressions.
use super::*;
use crate::timeline::{AssetId, SourceFrame, SourceRange};
struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
    size: egui::Vec2,
    isolated: bool,
    render_dialog: bool,
}
impl Editor {
    fn new(size: egui::Vec2) -> Self {
        let mut app = populated();
        let project = app.studio.project.clone();
        app.studio = Studio::new(
            Some(Toolchain {
                ffmpeg: "unused-ffmpeg".into(),
                ffprobe: "unused-ffprobe".into(),
            }),
            app.studio.base_dir.clone(),
        );
        app.studio.project = project;
        app.tools_available = true;
        let mut e = Self {
            app,
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            size,
            isolated: false,
            render_dialog: true,
        };
        e.frame(vec![]);
        e.frame(vec![]);
        e.click("VID  clip.mp4");
        e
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
                if self.isolated {
                    egui::CentralPanel::default().show(ctx, |ui| self.app.media_bin(ui));
                    if self.render_dialog {
                        self.app.dialogs(ctx);
                    }
                } else {
                    self.app.show(ctx);
                }
            },
        );
    }
    fn located(&self, label: &str) -> Option<(egui::Rect, egui::Rect)> {
        fn find(s: &egui::Shape, label: &str) -> Option<egui::Rect> {
            match s {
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
            .find_map(|s| find(&s.shape, label).map(|r| (r, s.clip_rect)))
    }
    fn rect(&self, label: &str) -> egui::Rect {
        self.located(label)
            .unwrap_or_else(|| panic!("actual reconnect widget {label:?} absent"))
            .0
    }
    fn click_at(&mut self, pos: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        self.frame(vec![]);
    }
    fn reach(&mut self, label: &str) -> egui::Rect {
        for _ in 0..20 {
            if let Some((rect, clip)) = self.located(label)
                && clip.contains(rect.center())
            {
                return rect;
            }
            self.frame(vec![
                egui::Event::PointerMoved(egui::pos2(100.0, 350.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -100.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        panic!("widget {label:?} not reachable after actual scroll");
    }
    fn click(&mut self, label: &str) {
        let rect = self.reach(label);
        self.click_at(rect.center());
    }
    fn open(&mut self) {
        self.click("Source metadata");
        self.click("Reconnect source...");
    }
    fn path(&self) -> &str {
        match self.app.dialog.as_ref().expect("relink modal") {
            Dialog::Relink(d) => &d.path,
            _ => panic!("wrong modal"),
        }
    }
    fn type_path(&mut self, text: &str) {
        let path = self.path().to_owned();
        self.click_at(self.rect(&path).center());
        self.frame(vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(text.into()),
        ]);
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
fn id() -> AssetId {
    AssetId::new("source-1").unwrap()
}
#[test]
fn reconnect_actual_metadata_action_opens_and_cancel_preserves_document() {
    let mut e = Editor::new(egui::vec2(1280.0, 900.0));
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.open();
    e.rect("Reconnect source");
    e.rect("Current source");
    e.rect("Replacement file");
    e.click("Cancel");
    assert!(e.app.dialog.is_none());
    assert!(!e.app.studio.relinking());
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
}
#[test]
fn reconnect_relative_empty_text_ownership_and_escape() {
    let mut e = Editor::new(egui::vec2(1280.0, 900.0));
    e.open();
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.type_path("relative path\u{a0}.mp4");
    assert_eq!(e.path(), "relative path\u{a0}.mp4");
    assert!(e.ctx.wants_keyboard_input());
    e.frame(vec![
        key(egui::Key::S, egui::Modifiers::NONE),
        key(egui::Key::Z, egui::Modifiers::COMMAND),
    ]);
    assert_eq!(e.app.studio.project, before);
    // Ctrl+Z belongs to TextEdit and can restore its absolute generated seed.
    // Re-enter the relative draft before checking disabled submission.
    let current = e.path().to_owned();
    e.click_at(e.rect(&current).center());
    e.frame(vec![
        key(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text("relative.mp4".into()),
    ]);
    e.click("Reconnect");
    assert!(e.app.dialog.is_some());
    assert!(!e.app.studio.relinking());
    e.type_path("");
    e.frame(vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
    assert_eq!(e.path(), "");
    e.click("Reconnect");
    assert!(e.app.dialog.is_some());
    e.frame(vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(e.app.dialog.is_none());
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
}
#[test]
fn reconnect_sensitive_absolute_text_dispatches_without_modal_open_predicate() {
    let mut e = Editor::new(egui::vec2(1280.0, 900.0));
    e.open();
    e.isolated = true;
    let typed = "C:\\workspace\\ leading\u{a0} space.mp4 ";
    e.type_path(typed);
    assert_eq!(e.path(), typed);
    let before = e.app.studio.project.clone();
    e.click("Reconnect");
    assert!(e.app.dialog.is_none());
    assert!(e.app.studio.relinking());
    assert_eq!(e.app.studio.project, before);
}
#[test]
fn reconnect_stale_provenance_never_retargets_or_enqueues() {
    for kind in 0..7 {
        let mut e = Editor::new(egui::vec2(1280.0, 900.0));
        e.open();
        e.isolated = true;
        match kind {
            0 => {
                let second = AssetId::new("source-2").unwrap();
                let a = e.app.studio.project.assets[&id()].clone();
                e.app.studio.project.assets.insert(second.clone(), a);
                e.app.selected_asset = Some(second);
            }
            1 => {
                e.app.studio.edit(Edit::SetNotes {
                    notes: "ABA".into(),
                });
                e.app.studio.undo();
            }
            2 => e.app.studio.project.assets.get_mut(&id()).unwrap().path = "changed.mp4".into(),
            3 => e.app.studio.base_dir = "C:/elsewhere".into(),
            4 => e.app.studio.project.profile.width = 1920,
            5 => {
                e.app.studio.project.source_ranges.insert(
                    id(),
                    SourceRange {
                        in_frame: SourceFrame::integer(0),
                        out_frame: SourceFrame::integer(240),
                    },
                );
            }
            _ => {
                e.app.studio.project.assets.remove(&id());
            }
        }
        let before = e.app.studio.project.clone();
        e.frame(vec![]);
        e.click("Reconnect");
        assert!(!e.app.studio.relinking(), "stale case {kind}");
        assert_eq!(e.app.studio.project, before);
        assert_eq!(
            e.app.studio.status,
            "Source/document changed. Reopen Reconnect source."
        );
    }
}
#[test]
fn reconnect_open_and_final_submit_guard_matrix() {
    for submit in [false, true] {
        for kind in 0..7 {
            let mut e = Editor::new(egui::vec2(1280.0, 900.0));
            if submit {
                e.open();
                e.isolated = true;
            } else {
                e.isolated = true;
                e.frame(vec![]);
                e.frame(vec![]);
                e.click("Source metadata");
            }
            match kind {
                0 => e.app.tools_available = false,
                1 => e.app.studio.saving = true,
                2 => e.app.studio.exporting = true,
                3 => e.app.pending_save = Some(Intent::New),
                4 => {
                    egui::DragAndDrop::set_payload(&e.ctx, super::super::media_bin::AssetDrop(id()))
                }
                5 => {
                    if submit {
                        // Retain this pinned modal while an explicit controller
                        // request is pending; it must not enqueue a duplicate.
                        e.app.studio.relink(id(), "C:/workspace/pending.mp4".into());
                    } else {
                        e.app.dialog = Some(Dialog::Help);
                        e.render_dialog = false;
                    }
                }
                _ => e.app.studio.relink(id(), "C:/workspace/pending.mp4".into()),
            }
            let pending_before = e.app.studio.relinking();
            let before = e.app.studio.project.clone();
            e.frame(vec![]);
            e.click(if submit {
                "Reconnect"
            } else {
                "Reconnect source..."
            });
            assert_eq!(
                e.app.studio.relinking(),
                pending_before,
                "submit={submit}, guard={kind}"
            );
            assert_eq!(e.app.studio.project, before);
            assert_eq!(e.app.dialog.is_some(), submit || kind == 5);
        }
    }
}
#[test]
fn reconnect_missing_hidden_and_small_window_preserve_source_reachability() {
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut e = Editor::new(size);
        let before = e.app.studio.project.clone();
        e.app.studio.missing = vec![e.app.studio.base_dir.join("clip.mp4")];
        e.click("Set In");
        e.click("Set Out");
        e.reach("Apply range");
        e.reach("+ Add to selected track");
        e.app.search = "hidden".into();
        e.frame(vec![]);
        assert_eq!(e.app.selected_asset, Some(id()));
        e.open();
        assert!(matches!(e.app.dialog, Some(Dialog::Relink(_))));
        assert_eq!(e.app.studio.project, before);
    }
}
