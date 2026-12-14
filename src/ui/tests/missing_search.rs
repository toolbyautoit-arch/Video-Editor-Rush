//! RawInput regression for the File-menu opener. Kept separate from widget internals so
//! the initial RED proves the user-visible action is missing, not merely a private enum.
use super::*;

struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
    size: egui::Vec2,
}
impl Editor {
    fn new(size: egui::Vec2) -> Self {
        let mut e = Self {
            app: DesktopApp::new(
                Some(Toolchain {
                    ffmpeg: "unused-ffmpeg".into(),
                    ffprobe: "unused-ffprobe".into(),
                }),
                PathBuf::from("C:/workspace"),
            ),
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            size,
        };
        e.frame(vec![]);
        e.frame(vec![]);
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
            |ctx| self.app.show(ctx),
        );
    }
    fn rect(&self, text: &str) -> Option<egui::Rect> {
        fn find(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                egui::Shape::Vec(children) => children.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        self.output
            .shapes
            .iter()
            .rev()
            .find_map(|s| find(&s.shape, text))
    }
    fn click(&mut self, text: &str) {
        let rect = self
            .rect(text)
            .unwrap_or_else(|| panic!("actual widget {text:?} absent"));
        let pos = rect.center();
        self.frame(vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        self.frame(vec![]);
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

#[test]
fn file_menu_rawinput_opens_missing_search_draft() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.click("File");
    // This assertion intentionally targets the actual menu action. It must fail before
    // implementation because the current File menu has no missing-search opener.
    e.click("Search missing media...");
    assert!(
        e.rect("Search missing media").is_some(),
        "actual missing-search modal heading absent"
    );
    assert!(e.app.dialog.is_some());
}
impl Editor {
    fn open(&mut self) {
        self.click("File");
        self.click("Search missing media...");
    }
    fn root(&self) -> &str {
        let Some(Dialog::MissingSearch(draft)) = &self.app.dialog else {
            panic!("missing-search draft absent")
        };
        &draft.root
    }
    fn type_root(&mut self, text: &str) {
        let pos = self
            .rect(self.root())
            .expect("actual root TextEdit")
            .center();
        self.frame(vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        self.frame(vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(text.into()),
        ]);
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
fn modal_cancel_and_escape_are_document_noops() {
    for escape in [false, true] {
        let mut e = Editor::new(egui::vec2(1000.0, 760.0));
        let before = e.app.studio.project.clone();
        let stamp = e.app.studio.gesture_stamp();
        let dirty = e.app.studio.dirty;
        e.open();
        assert_eq!(
            e.root(),
            super::super::dialogs::generated_path_text(&e.app.studio.base_dir)
        );
        if escape {
            e.frame(vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
        } else {
            e.click("Cancel");
        }
        assert!(e.app.dialog.is_none());
        assert!(!e.app.studio.relinking());
        assert!(!e.app.studio.missing_searching());
        assert_eq!(e.app.studio.project, before);
        assert_eq!(e.app.studio.gesture_stamp(), stamp);
        assert_eq!(e.app.studio.dirty, dirty);
    }
}
#[test]
fn relative_and_empty_root_disable_submission_and_text_owns_keys() {
    let mut e = Editor::new(egui::vec2(1280.0, 900.0));
    e.open();
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.type_root("relative folder\u{a0} ");
    assert_eq!(e.root(), "relative folder\u{a0} ");
    assert!(e.ctx.wants_keyboard_input());
    e.frame(vec![
        key(egui::Key::S, egui::Modifiers::NONE),
        key(egui::Key::Enter, egui::Modifiers::NONE),
    ]);
    e.click("Search and reconnect");
    assert!(matches!(e.app.dialog, Some(Dialog::MissingSearch(_))));
    assert!(!e.app.studio.missing_searching());
    e.type_root("");
    e.frame(vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
    assert_eq!(e.root(), "");
    e.click("Search and reconnect");
    assert!(e.app.dialog.is_some());
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
}
#[test]
fn full_project_base_stamp_and_document_staleness_disable_actual_submit() {
    for kind in 0..4 {
        let mut e = Editor::new(egui::vec2(1000.0, 760.0));
        e.open();
        match kind {
            0 => {
                e.app.studio.edit(Edit::SetNotes {
                    notes: "ABA".into(),
                });
                e.app.studio.undo();
            }
            1 => e.app.studio.project.notes = "direct full-project change".into(),
            2 => e.app.studio.base_dir = "C:/other-workspace".into(),
            _ => e.app.studio.document_path = Some("C:/workspace/other.json".into()),
        }
        let before = e.app.studio.project.clone();
        e.frame(vec![]);
        e.click("Search and reconnect");
        assert!(
            matches!(e.app.dialog, Some(Dialog::MissingSearch(_))),
            "stale kind={kind}"
        );
        assert!(!e.app.studio.missing_searching());
        assert_eq!(e.app.studio.project, before);
        assert_eq!(
            e.app.studio.status,
            "Document/workspace changed. Reopen Search missing media."
        );
    }
}
#[test]
fn actual_other_modal_blocks_detached_draft_dispatch() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.open();
    let Some(Dialog::MissingSearch(mut draft)) = e.app.dialog.take() else {
        panic!("missing draft")
    };
    e.app.dialog = Some(Dialog::Help);
    let before = e.app.studio.project.clone();
    let mut keep = true;
    for events in [vec![], vec![]] {
        e.output = e.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, e.size)),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    keep = e.app.missing_search_modal(ui, &mut draft);
                });
            },
        );
    }
    let pos = e
        .rect("Search and reconnect")
        .expect("actual submit button")
        .center();
    for events in [
        vec![egui::Event::PointerMoved(pos), pointer(pos, true)],
        vec![pointer(pos, false)],
    ] {
        e.output = e.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, e.size)),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    keep = e.app.missing_search_modal(ui, &mut draft);
                });
            },
        );
    }
    assert!(keep);
    assert!(matches!(e.app.dialog, Some(Dialog::Help)));
    assert!(!e.app.studio.missing_searching());
    assert_eq!(e.app.studio.project, before);
}
