use super::markers::Editor;
use super::*;
#[test]
fn actual_file_menu_opens_chapter_modal() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.click("File");
    e.click("Export marker chapters...");
    assert!(e.rect("Export marker chapters").is_some());
    e.click("Cancel");
    assert!(e.app.dialog.is_none());
}
#[test]
fn chapter_escape_and_stale_detached_submit_are_noops() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.click("File");
    e.click("Export marker chapters...");
    let default = super::super::dialogs::generated_path_text(
        &e.app.studio.base_dir.join("chapters.ffmetadata"),
    );
    assert!(e.rect(&default).is_some());
    let Some(Dialog::ChapterExport(draft)) = e.app.dialog.take() else {
        panic!("chapter dialog")
    };
    e.app.dialog = Some(Dialog::Help);
    assert!(!e.app.submit_chapter_export(&e.ctx, &draft));
    assert!(!e.app.studio.chapters_exporting());
    e.app.dialog = None;
    e.app.studio.document_path = Some(PathBuf::from("C:/workspace/another.json"));
    assert!(!e.app.submit_chapter_export(&e.ctx, &draft));
    assert!(!e.app.studio.chapters_exporting());
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
    e.app.open_chapter_export(&e.ctx);
    e.frame(vec![]);
    e.frame(vec![]);
    e.frame(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(e.app.dialog.is_none());
    assert!(!e.app.studio.chapters_exporting());
}
