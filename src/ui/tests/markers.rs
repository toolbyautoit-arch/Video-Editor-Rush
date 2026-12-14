use super::*;

pub(super) struct Editor {
    pub app: DesktopApp,
    pub ctx: egui::Context,
    pub output: egui::FullOutput,
    time: f64,
    size: egui::Vec2,
}
impl Editor {
    pub fn new(size: egui::Vec2) -> Self {
        let mut e = Self {
            app: DesktopApp::new(None, PathBuf::from("C:/workspace")),
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            size,
        };
        e.frame(vec![]);
        e.frame(vec![]);
        e
    }
    pub fn frame(&mut self, events: Vec<egui::Event>) {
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
    pub fn rect(&self, text: &str) -> Option<egui::Rect> {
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
            .filter_map(|s| find(&s.shape, text).filter(|rect| s.clip_rect.contains(rect.center())))
            .min_by(|a, b| a.top().total_cmp(&b.top()))
    }
    pub fn click(&mut self, text: &str) {
        self.frame(vec![]);
        self.frame(vec![]);
        let rect = self
            .rect(text)
            .unwrap_or_else(|| panic!("actual widget {text:?} absent"));
        let pos = rect.center();
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![pointer(pos, true)]);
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
fn actual_timeline_menu_opens_marker_modal() {
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut e = Editor::new(size);
        e.click("Timeline");
        e.click("Manage markers...");
        assert!(e.rect("Markers").is_some(), "actual Markers modal absent");
        e.click("Done");
        assert!(e.app.dialog.is_none());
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
impl Editor {
    pub fn type_text(&mut self, current: &str, text: &str) {
        self.click(current);
        self.frame(vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(text.into()),
        ]);
        self.frame(vec![]);
    }
    fn open_markers(&mut self) {
        self.click("Timeline");
        self.click("Manage markers...");
    }
}
#[test]
fn actual_apply_add_remove_and_escape_keep_drafts_out_of_history() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app.studio.edit(Edit::AddMarker {
        marker: crate::timeline::Marker {
            at: Frame(10),
            label: "Original".into(),
        },
    });
    let before = e.app.studio.project.clone();
    e.open_markers();
    e.click("#0 | 10 f | Original");
    e.type_text("Original", "Edited");
    assert_eq!(e.app.studio.project, before);
    e.click("Apply marker");
    assert_eq!(e.app.studio.project.markers[0].label, "Edited");
    let applied = e.app.studio.gesture_stamp();
    e.frame(vec![]);
    e.frame(vec![]);
    assert_eq!(e.app.studio.gesture_stamp(), applied);
    e.click("Add at playhead");
    assert_eq!(e.app.studio.project.markers.len(), 2);
    assert_eq!(e.app.studio.project.markers[1].label, "Marker 2");
    e.click("Remove marker");
    assert_eq!(e.app.studio.project.markers.len(), 1);
    e.click("Done");
    assert!(
        e.app.dialog.is_none(),
        "Done did not close modal; rect {:?}",
        e.rect("Done")
    );
    e.app.studio.undo();
    assert_eq!(e.app.studio.project.markers.len(), 2);
    e.app.studio.redo();
    assert_eq!(e.app.studio.project.markers.len(), 1);
    e.frame(vec![]);
    e.open_markers();
    e.click("#0 | 10 f | Edited");
    e.type_text("Edited", "Discarded");
    let committed = e.app.studio.project.clone();
    e.frame(vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(e.app.dialog.is_none());
    assert_eq!(e.app.studio.project, committed);
}
#[test]
fn actual_navigation_is_strict_and_does_not_edit() {
    let mut e = Editor::new(egui::vec2(1280.0, 900.0));
    e.app = populated();
    for at in [20, 0, 10, 10] {
        e.app.studio.edit(Edit::AddMarker {
            marker: crate::timeline::Marker {
                at: Frame(at),
                label: format!("At {at}"),
            },
        });
    }
    e.app.studio.seek(10);
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.open_markers();
    e.click("Previous marker");
    assert_eq!(e.app.studio.playhead, 0);
    e.click("Previous marker");
    assert_eq!(e.app.studio.playhead, 0);
    e.click("Next marker");
    assert_eq!(e.app.studio.playhead, 10);
    e.click("Next marker");
    assert_eq!(e.app.studio.playhead, 20);
    e.click("Next marker");
    assert_eq!(e.app.studio.playhead, 20);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
}

#[test]
fn stale_taken_modal_never_retargets() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app.studio.edit(Edit::AddMarker {
        marker: crate::timeline::Marker {
            at: Frame(10),
            label: "Original".into(),
        },
    });
    e.open_markers();
    e.click("#0 | 10 f | Original");
    e.type_text("Original", "Draft");
    let Some(Dialog::Markers(mut draft)) = e.app.dialog.take() else {
        panic!("marker dialog")
    };
    let original = e.app.studio.project.clone();
    e.app.studio.edit(Edit::SetNotes {
        notes: "ABA".into(),
    });
    e.app.studio.undo();
    assert_eq!(e.app.studio.project, original);
    let stamp = e.app.studio.gesture_stamp();
    e.app.marker_dispatch(
        &e.ctx,
        &mut draft,
        super::super::markers::MarkerAction::Apply,
    );
    assert_eq!(e.app.studio.project, original);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
    e.app.marker_dispatch(
        &e.ctx,
        &mut draft,
        super::super::markers::MarkerAction::Remove,
    );
    assert_eq!(
        e.app.studio.project, original,
        "stale selection was cleared, not retargeted"
    );
    e.app.dialog = Some(Dialog::Markers(draft));
    e.frame(vec![]);
    assert!(
        e.rect("Project/document changed. Selection and drafts cleared; select a marker again.")
            .is_some()
    );
}
#[test]
fn detached_submit_respects_owners() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.open_markers();
    let Some(Dialog::Markers(mut draft)) = e.app.dialog.take() else {
        panic!("marker dialog")
    };
    let before = e.app.studio.project.clone();
    e.app.dialog = Some(Dialog::Help);
    e.app
        .marker_dispatch(&e.ctx, &mut draft, super::super::markers::MarkerAction::Add);
    e.app.add_marker(&e.ctx);
    assert_eq!(e.app.studio.project, before);
    assert!(matches!(e.app.dialog, Some(Dialog::Help)));
    e.app.dialog = None;
    e.app.timeline.caption_capture = true;
    e.app
        .marker_dispatch(&e.ctx, &mut draft, super::super::markers::MarkerAction::Add);
    e.app.open_markers(&e.ctx);
    assert!(e.app.dialog.is_none());
    assert_eq!(e.app.studio.project, before);
}
