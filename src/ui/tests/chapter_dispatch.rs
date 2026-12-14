//! Supplementary native-widget chapter dispatch coverage. No production test hooks.
use super::markers::Editor;
use super::*;
use crate::timeline::{Marker, Project, SubtitleCue, SubtitleTrack};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam/markers")
            .join(format!(
                "chapter-dispatch-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&root).unwrap();
        assert!(root.is_absolute());
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn editor(base: &Fixture) -> Editor {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app = DesktopApp::new(None, base.0.clone());
    let mut track = SubtitleTrack::new("chapter-duration", "Duration");
    track.cues.push(SubtitleCue {
        id: "chapter-duration-cue".into(),
        start: Frame(0),
        end: Frame(120),
        text: "Valid duration without media tools".into(),
        style: Default::default(),
    });
    e.app
        .studio
        .edit(Edit::AddSubtitleTrack { index: 0, track });
    for (at, label) in [(60, "Second = part; #\\n"), (0, "Opening café")] {
        e.app.studio.edit(Edit::AddMarker {
            marker: Marker {
                at: Frame(at),
                label: label.into(),
            },
        });
    }
    // A nonempty redo branch makes accidental history edits observable too.
    e.app.studio.edit(Edit::SetNotes {
        notes: "temporary undo branch".into(),
    });
    e.app.studio.undo();
    crate::timeline::validate(&e.app.studio.project).unwrap();
    assert!(
        crate::chapter_io::encode(&e.app.studio.project).is_ok(),
        "chapter dispatch fixture must be representable before exercising widgets"
    );
    assert_eq!(e.app.studio.project.duration().unwrap(), Frame(120));
    assert!(e.app.studio.can_undo() && e.app.studio.can_redo());
    e.frame(vec![]);
    e.frame(vec![]);
    e
}
#[derive(Debug, PartialEq)]
struct Unchanged {
    project: Project,
    dirty: bool,
    stamp: (u64, u64),
    undo: bool,
    redo: bool,
    base: PathBuf,
    document: Option<PathBuf>,
}
fn snapshot(e: &Editor) -> Unchanged {
    Unchanged {
        project: e.app.studio.project.clone(),
        dirty: e.app.studio.dirty,
        stamp: e.app.studio.gesture_stamp(),
        undo: e.app.studio.can_undo(),
        redo: e.app.studio.can_redo(),
        base: e.app.studio.base_dir.clone(),
        document: e.app.studio.document_path.clone(),
    }
}
fn open_and_type(e: &mut Editor, path: &std::path::Path) {
    e.click("File");
    e.click("Export marker chapters...");
    let generated = super::super::dialogs::generated_path_text(
        &e.app.studio.base_dir.join("chapters.ffmetadata"),
    );
    assert!(
        e.rect(&generated).is_some(),
        "generated default must be shown exactly"
    );
    e.type_text(&generated, path.to_str().unwrap());
}

#[test]
fn actual_file_export_typed_spaces_nbsp_writes_exact_snapshot_without_tools() {
    let base = Fixture::new();
    let mut e = editor(&base);
    assert!(!e.app.tools_available);
    let path = base.0.join("typed interior space\u{a0}chapter.ffmetadata");
    assert!(!path.exists());
    let before = snapshot(&e);
    let bytes = crate::chapter_io::encode(&before.project).unwrap();
    open_and_type(&mut e, &path);
    assert_eq!(snapshot(&e), before, "typing is not a project edit");
    e.click("Export chapter sidecar");
    assert!(
        e.app.dialog.is_none(),
        "accepted actual button closes modal"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        e.app.studio.poll();
        if !e.app.studio.chapters_exporting()
            && e.app.studio.status.starts_with("Exported marker chapters ")
            && path.is_file()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "chapter worker did not finish: {}",
            e.app.studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    // The worker reports its canonical publication destination, not the typed
    // display spelling. Resolve only in this test after actual worker completion.
    let published_path = path
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
        .join(path.file_name().unwrap());
    assert_eq!(
        e.app.studio.status,
        format!("Exported marker chapters {}", published_path.display())
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        bytes,
        "raw bytes must match captured project encoding"
    );
    assert_eq!(
        snapshot(&e),
        before,
        "successful sidecar does not touch savepoint/history"
    );
    assert!(!e.app.studio.exporting && e.app.studio.jobs.is_empty());
    let names: Vec<_> = fs::read_dir(&base.0)
        .unwrap()
        .map(|p| p.unwrap().file_name())
        .collect();
    assert_eq!(
        names,
        vec![path.file_name().unwrap().to_os_string()],
        "typed path spelling preserved"
    );
}

#[test]
fn actual_stale_export_button_rejects_document_retarget_and_equal_project_aba() {
    let base = Fixture::new();
    for aba in [false, true] {
        let mut e = editor(&base);
        let path = base.0.join(if aba {
            "stale aba.ffmetadata"
        } else {
            "stale document.ffmetadata"
        });
        assert!(!path.exists());
        let original = snapshot(&e);
        open_and_type(&mut e, &path);
        assert_eq!(snapshot(&e), original);
        if aba {
            e.app.studio.edit(Edit::SetNotes {
                notes: "ABA".into(),
            });
            e.app.studio.undo();
            assert_eq!(e.app.studio.project, original.project);
            assert_ne!(e.app.studio.gesture_stamp(), original.stamp);
        } else {
            e.app.studio.document_path = Some(base.0.join("other document.json"));
        }
        let changed = snapshot(&e);
        e.click("Export chapter sidecar");
        assert!(matches!(e.app.dialog, Some(Dialog::ChapterExport(_))));
        assert!(
            e.rect("Project/document changed. Cancel and reopen Export marker chapters.")
                .is_some()
        );
        assert!(!e.app.studio.chapters_exporting());
        assert!(
            !path.exists(),
            "stale actual button must never enqueue output"
        );
        assert_eq!(snapshot(&e), changed);
        e.click("Cancel");
    }
}

// Render the real taken-modal widget without DesktopApp::show's poll/reconciliation.
// This keeps queued imports/reconnects logically pending even if physical work finishes.
fn taken_frame(
    e: &mut Editor,
    draft: &mut super::super::chapter_export::ChapterExportDraft,
    tick: &mut u32,
    events: Vec<egui::Event>,
) -> bool {
    *tick += 1;
    let mut keep = true;
    e.output = e.ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 760.0),
            )),
            time: Some(100.0 + f64::from(*tick) * 0.15),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::Modal::new(egui::Id::new("editor-modal")).show(ctx, |ui| {
                ui.set_width(600.0);
                keep = e.app.chapter_export_modal(ui, draft);
            });
        },
    );
    keep
}
#[test]
fn actual_taken_modal_export_button_respects_accessible_owners_and_pending_import() {
    let base = Fixture::new();
    for guard in [
        "saving",
        "exporting",
        "pending-ui-save",
        "help",
        "asset-drop",
        "caption-capture",
        "pending-import",
    ] {
        let mut e = editor(&base);
        let path = base.0.join(format!("guard {guard}.ffmetadata"));
        open_and_type(&mut e, &path);
        let Some(Dialog::ChapterExport(mut draft)) = e.app.dialog.take() else {
            panic!("chapter draft")
        };
        match guard {
            "saving" => e.app.studio.saving = true,
            "exporting" => e.app.studio.exporting = true,
            "pending-ui-save" => e.app.pending_save = Some(Intent::New),
            "help" => e.app.dialog = Some(Dialog::Help),
            "asset-drop" => egui::DragAndDrop::set_payload(
                &e.ctx,
                super::super::media_bin::AssetDrop(
                    crate::timeline::AssetId::new("pending-asset").unwrap(),
                ),
            ),
            "caption-capture" => e.app.timeline.caption_capture = true,
            "pending-import" => {
                e.app.studio.import(base.0.join("queued missing media.mp4"));
                assert_eq!(e.app.studio.status, "Importing media");
                assert!(!e.app.studio.can_export_chapters());
            }
            _ => unreachable!(),
        }
        let before = snapshot(&e);
        let mut tick = 0;
        for _ in 0..3 {
            assert!(taken_frame(&mut e, &mut draft, &mut tick, vec![]));
        }
        let pos = e
            .rect("Export chapter sidecar")
            .expect("actual export button")
            .center();
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![pointer(pos, true)],
            vec![pointer(pos, false)],
        ] {
            assert!(
                taken_frame(&mut e, &mut draft, &mut tick, events),
                "{guard} consumed modal"
            );
        }
        assert!(
            !e.app.studio.chapters_exporting(),
            "{guard} enqueued chapter export"
        );
        assert!(!path.exists(), "{guard} wrote chapter output");
        assert_eq!(snapshot(&e), before, "{guard} mutated canonical state");
        if guard == "help" {
            assert!(matches!(e.app.dialog, Some(Dialog::Help)));
        }
        egui::DragAndDrop::clear_payload(&e.ctx);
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
