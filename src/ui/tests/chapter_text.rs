//! Task C's initial tests-only slice: actual widgets, existing APIs, no hooks.
use super::{markers::Editor, *};
use crate::timeline::{Marker, Project, SubtitleCue, SubtitleTrack};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
const FF: &str = "FFmetadata (.ffmetadata)";
const TEXT: &str = "YouTube chapter text (.txt)";
const SUBMIT: &str = "Export chapter sidecar";
const GOLDEN: &str = "00:00 Intro café\n00:10 A=B;C#D\n00:20 Fin 🙂\\\n";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam/chapter-text")
            .join(format!(
                "widget-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn editor(base: &Fixture, size: egui::Vec2) -> Editor {
    let mut e = Editor::new(size);
    e.app = DesktopApp::new(None, base.0.clone());
    let mut track = SubtitleTrack::new("text-duration", "Chapter duration");
    track.cues.push(SubtitleCue {
        id: "text-duration-cue".into(),
        start: Frame(0),
        end: Frame(900),
        text: "Duration without media tools".into(),
        style: Default::default(),
    });
    e.app
        .studio
        .edit(Edit::AddSubtitleTrack { index: 0, track });
    // Intentionally unsorted; the independently written golden is chronological.
    for (at, label) in [(600, "Fin 🙂\\"), (0, "Intro café"), (300, "A=B;C#D")] {
        e.app.studio.edit(Edit::AddMarker {
            marker: Marker {
                at: Frame(at),
                label: label.into(),
            },
        });
    }
    e.app.studio.edit(Edit::SetNotes {
        notes: "redo branch".into(),
    });
    e.app.studio.undo();
    crate::timeline::validate(&e.app.studio.project).expect("valid existing timeline fixture");
    assert_eq!(
        crate::chapter_io::encode(&e.app.studio.project)
            .expect_err("legacy FFmetadata intentionally rejects this text-policy fixture"),
        crate::chapter_io::Error::Marker {
            index: 0,
            frame: 600,
            message: "terminal literal backslash is unsupported in an LF-terminated title",
        }
    );
    assert_eq!(e.app.studio.project.duration().unwrap(), Frame(900));
    assert_eq!(
        e.app.studio.project.profile.frame_rate,
        crate::timeline::Rate { num: 30, den: 1 }
    );
    assert!(e.app.studio.can_undo() && e.app.studio.can_redo());
    assert!(!e.app.tools_available);
    settle(&mut e);
    e
}
fn small(base: &Fixture) -> Editor {
    editor(base, egui::vec2(1000.0, 760.0))
}
fn settle(e: &mut Editor) {
    for _ in 0..3 {
        e.frame(vec![]);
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
fn path_id() -> egui::Id {
    egui::Id::new("chapter-export-path")
}
fn focus_path(e: &mut Editor) {
    // Measure the exact TextEdit response AFTER modal geometry settles. Never
    // click a matching galley (the prior caption-query defect), including empty.
    settle(e);
    let rect = e
        .ctx
        .read_response(path_id())
        .expect("actual chapter-export-path TextEdit")
        .rect;
    assert!(rect.is_positive());
    let pos = rect.center();
    e.frame(vec![egui::Event::PointerMoved(pos)]);
    e.frame(vec![pointer(pos, true)]);
    e.frame(vec![pointer(pos, false)]);
    assert!(
        e.ctx.memory(|m| m.has_focus(path_id())),
        "exact path TextEdit did not acquire focus"
    );
}
fn path_text(e: &mut Editor) -> String {
    focus_path(e);
    // egui's public TextEditState exposes a clone of its undoer, not the current
    // buffer. Stabilize its current snapshot, then read ONLY that cloned state.
    // This neither edits the draft nor installs a production accessor/hook.
    for _ in 0..10 {
        e.frame(vec![]);
    }
    let state = egui::TextEdit::load_state(&e.ctx, path_id()).expect("exact path TextEdit state");
    let mut undoer = state.undoer();
    assert!(!undoer.is_in_flux(), "path TextEdit state failed to settle");
    let sentinel = (
        egui::text::CCursorRange::default(),
        "\0not-a-path-state".to_owned(),
    );
    undoer
        .undo(&sentinel)
        .expect("stabilized current path snapshot")
        .1
        .clone()
}
fn type_path(e: &mut Editor, text: &str) {
    focus_path(e);
    e.frame(vec![key(egui::Key::A, egui::Modifiers::COMMAND)]);
    e.frame(if text.is_empty() {
        vec![key(egui::Key::Backspace, egui::Modifiers::NONE)]
    } else {
        vec![egui::Event::Text(text.into())]
    });
    assert_eq!(
        path_text(e),
        text,
        "actual TextEdit must retain exact typed spelling"
    );
}
fn generated(e: &Editor, name: &str) -> String {
    super::super::dialogs::generated_path_text(&e.app.studio.base_dir.join(name))
}
fn open(e: &mut Editor) {
    e.click("File");
    e.click("Export marker chapters...");
    assert!(e.rect("Export marker chapters").is_some());
    // Initial legacy source must fail HERE, before path/codec/source assertions.
    assert!(
        e.rect(FF).is_some(),
        "actual exact format radio {FF:?} absent"
    );
    assert!(
        e.rect(TEXT).is_some(),
        "actual exact format radio {TEXT:?} absent"
    );
}
fn text_path(e: &mut Editor, path: &std::path::Path) {
    open(e);
    e.click(TEXT);
    type_path(e, path.to_str().unwrap());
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
    jobs: Vec<crate::studio::JobRecord>,
    exporting: bool,
    saving: bool,
    chapters: bool,
    relinking: bool,
    preview_revision: u64,
    playhead: i64,
    clipboard: bool,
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
        jobs: e.app.studio.jobs.clone(),
        exporting: e.app.studio.exporting,
        saving: e.app.studio.saving,
        chapters: e.app.studio.chapters_exporting(),
        relinking: e.app.studio.relinking(),
        preview_revision: e.app.studio.preview_revision,
        playhead: e.app.studio.playhead,
        clipboard: e.app.studio.can_paste(),
    }
}
fn take(e: &mut Editor) -> Box<super::super::chapter_export::ChapterExportDraft> {
    let Some(Dialog::ChapterExport(draft)) = e.app.dialog.take() else {
        panic!("chapter draft")
    };
    draft
}
fn no_output(e: &Editor, path: &std::path::Path, before: &Unchanged) {
    assert!(
        !e.app.studio.chapters_exporting(),
        "rejected action enqueued chapter work"
    );
    assert!(!path.exists(), "rejected action published output");
    assert_eq!(&snapshot(e), before);
}
#[test]
fn actual_picker_roundtrip_defaults_reset_and_no_edit() {
    let base = Fixture::new();
    for size in [egui::vec2(1000.0, 760.0), egui::vec2(1280.0, 900.0)] {
        let mut e = editor(&base, size);
        let before = snapshot(&e);
        open(&mut e);
        let ff = generated(&e, "chapters.ffmetadata");
        let txt = generated(&e, "chapters.txt");
        assert_eq!(path_text(&mut e), ff);
        for (radio, path) in [(TEXT, &txt), (FF, &ff), (TEXT, &txt)] {
            e.click(radio);
            assert_eq!(&path_text(&mut e), path);
            assert_eq!(snapshot(&e), before, "format choice is not an edit");
        }
        e.click("Cancel");
        open(&mut e);
        assert_eq!(
            path_text(&mut e),
            ff,
            "reopened picker resets generated default"
        );
        e.click("Cancel");
        assert_eq!(snapshot(&e), before);
        assert_eq!(fs::read_dir(&base.0).unwrap().count(), 0);
    }
}
#[test]
fn actual_edited_paths_keep_custom_spaces_nbsp_and_suffix_mismatch() {
    let base = Fixture::new();
    for name in [
        "custom.ffmetadata",
        "interior space\u{a0}chapter.other",
        "  leading and trailing \u{a0}",
    ] {
        let mut e = small(&base);
        let before = snapshot(&e);
        let typed = base.0.join(name).to_str().unwrap().to_owned();
        open(&mut e);
        type_path(&mut e, &typed);
        for radio in [TEXT, FF, TEXT] {
            e.click(radio);
            assert_eq!(
                path_text(&mut e),
                typed,
                "format switch rewrote user intent"
            );
        }
        e.click("Cancel");
        assert_eq!(snapshot(&e), before);
        assert_eq!(fs::read_dir(&base.0).unwrap().count(), 0);
    }
}
#[test]
fn actual_empty_path_stays_empty_through_both_switches_and_disables_export() {
    let base = Fixture::new();
    let mut e = small(&base);
    let before = snapshot(&e);
    open(&mut e);
    type_path(&mut e, "");
    for radio in [TEXT, FF, TEXT] {
        e.click(radio);
        assert_eq!(path_text(&mut e), "");
        e.click(SUBMIT);
        assert!(matches!(e.app.dialog, Some(Dialog::ChapterExport(_))));
        assert_eq!(snapshot(&e), before, "empty path must not enqueue work");
    }
    e.click("Cancel");
    assert_eq!(fs::read_dir(&base.0).unwrap().count(), 0);
}
#[test]
fn actual_retyped_default_latches_user_intent_even_when_equal_to_generated() {
    let base = Fixture::new();
    let mut e = small(&base);
    let before = snapshot(&e);
    open(&mut e);
    let original = generated(&e, "chapters.ffmetadata");
    type_path(&mut e, "");
    type_path(&mut e, &original);
    for radio in [TEXT, FF, TEXT] {
        e.click(radio);
        assert_eq!(
            path_text(&mut e),
            original,
            "retyped default is not an untouched generated path"
        );
    }
    e.click("Cancel");
    assert_eq!(snapshot(&e), before);
}
#[test]
fn actual_text_submit_writes_literal_utf8_with_mismatched_suffix_without_tools_or_edits() {
    let base = Fixture::new();
    let mut e = small(&base);
    let before = snapshot(&e);
    let path = base.0.join("literal space\u{a0}chapters.ffmetadata");
    text_path(&mut e, &path);
    assert_eq!(snapshot(&e), before);
    e.click(SUBMIT);
    assert!(
        e.app.dialog.is_none(),
        "accepted actual button closes modal"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        e.app.studio.poll();
        if !e.app.studio.chapters_exporting() && path.is_file() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "chapter worker did not publish: {}",
            e.app.studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        fs::read(&path).unwrap(),
        GOLDEN.as_bytes(),
        "format is explicit, never inferred from suffix"
    );
    assert!(e.app.studio.status.starts_with("Exported marker chapters "));
    assert!(!e.app.tools_available);
    assert_eq!(
        snapshot(&e),
        before,
        "sidecar does not alter project/history/savepoint/video jobs"
    );
    let names: Vec<_> = fs::read_dir(&base.0)
        .unwrap()
        .map(|x| x.unwrap().file_name())
        .collect();
    assert_eq!(
        names,
        vec![path.file_name().unwrap().to_os_string()],
        "exact typed filename and no staging artifacts"
    );
}
#[test]
fn actual_text_submit_rejects_base_document_and_equal_project_aba_staleness() {
    let base = Fixture::new();
    for change in ["base", "document", "aba"] {
        let mut e = small(&base);
        let path = base.0.join(format!("stale-{change}.txt"));
        text_path(&mut e, &path);
        let original = snapshot(&e);
        match change {
            "base" => e.app.studio.base_dir = base.0.join("different-base"),
            "document" => e.app.studio.document_path = Some(base.0.join("different.json")),
            "aba" => {
                e.app.studio.edit(Edit::SetNotes {
                    notes: "ABA".into(),
                });
                e.app.studio.undo();
                assert_eq!(e.app.studio.project, original.project);
                assert_ne!(e.app.studio.gesture_stamp(), original.stamp);
            }
            _ => unreachable!(),
        }
        let changed = snapshot(&e);
        e.click(SUBMIT);
        assert!(matches!(e.app.dialog, Some(Dialog::ChapterExport(_))));
        assert!(
            e.rect("Project/document changed. Cancel and reopen Export marker chapters.")
                .is_some()
        );
        no_output(&e, &path, &changed);
        let draft = take(&mut e);
        assert!(!e.app.submit_chapter_export(&e.ctx, &draft));
        no_output(&e, &path, &changed);
    }
}
// Real taken-modal widgets without DesktopApp::show/poll, preserving physically
// completed but logically pending owners. No private controller fields are used.
type AfterModal<'a> = Option<&'a mut dyn FnMut(&DesktopApp, &egui::Context)>;
fn taken_frame(
    e: &mut Editor,
    draft: &mut super::super::chapter_export::ChapterExportDraft,
    tick: &mut u32,
    events: Vec<egui::Event>,
    mut after_modal: AfterModal<'_>,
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
            // Observe before egui's end-pass physical-release cleanup.
            if let Some(observe) = after_modal.as_mut() {
                observe(&e.app, ctx);
            }
        },
    );
    keep
}
#[test]
fn actual_taken_text_button_and_detached_submit_preserve_occupied_owners() {
    let base = Fixture::new();
    for owner in [
        "saving",
        "exporting",
        "pending-save",
        "help",
        "asset-drop",
        "caption-capture",
        "pending-import",
        "pending-subtitles",
        "pending-chapters",
        "relinking",
    ] {
        let mut e = small(&base);
        if owner == "relinking" {
            let project = e.app.studio.project.clone();
            e.app = DesktopApp::new(
                Some(Toolchain {
                    ffmpeg: "unused-text-guard-ffmpeg".into(),
                    ffprobe: "unused-text-guard-ffprobe".into(),
                }),
                base.0.clone(),
            );
            e.app.studio.project = project;
            // Empty asset map means the real missing-search owner needs no tools.
        }
        let path = base.0.join(format!("owned-{owner}.txt"));
        text_path(&mut e, &path);
        let mut draft = take(&mut e);
        match owner {
            "saving" => e.app.studio.saving = true,
            "exporting" => e.app.studio.exporting = true,
            "pending-save" => e.app.pending_save = Some(Intent::New),
            "help" => e.app.dialog = Some(Dialog::Help),
            "asset-drop" => egui::DragAndDrop::set_payload(
                &e.ctx,
                super::super::media_bin::AssetDrop(
                    crate::timeline::AssetId::new("owner-asset").unwrap(),
                ),
            ),
            "caption-capture" => e.app.timeline.caption_capture = true,
            "pending-import" => e.app.studio.import(base.0.join("absent-media.mp4")),
            "pending-subtitles" => e.app.studio.import_subtitles(
                base.0.join("absent.srt"),
                crate::subtitle_io::SubtitleFormat::Srt,
                "text-duration".into(),
            ),
            "pending-chapters" => e
                .app
                .studio
                .export_chapters(base.0.join("other-owner.ffmetadata")),
            "relinking" => e.app.studio.relink_missing(base.0.clone()),
            _ => unreachable!(),
        }
        assert!(
            !e.app.marker_ui_available(&e.ctx) || !e.app.studio.can_export_chapters(),
            "owner was not acquired: {owner}"
        );
        let before = snapshot(&e);
        let mut saw_asset_release = false;
        let mut observe_owner = |app: &DesktopApp, ctx: &egui::Context| {
            if owner == "asset-drop" {
                assert!(
                    egui::DragAndDrop::has_payload_of_type::<super::super::media_bin::AssetDrop>(
                        ctx
                    ),
                    "chapter callback cleared AssetDrop"
                );
                assert!(
                    !app.marker_ui_available(ctx),
                    "AssetDrop guard must stay disabled"
                );
                saw_asset_release |= ctx.input(|input| input.pointer.primary_released());
            }
        };
        observe_owner(&e.app, &e.ctx);
        assert!(
            !e.app.submit_chapter_export(&e.ctx, &draft),
            "detached owner bypass: {owner}"
        );
        observe_owner(&e.app, &e.ctx);
        e.app.open_chapter_export(&e.ctx);
        observe_owner(&e.app, &e.ctx);
        if owner == "help" {
            assert!(matches!(e.app.dialog, Some(Dialog::Help)));
        } else {
            assert!(e.app.dialog.is_none(), "open bypassed {owner}");
        }
        let mut tick = 0;
        for _ in 0..3 {
            assert!(taken_frame(
                &mut e,
                &mut draft,
                &mut tick,
                vec![],
                Some(&mut observe_owner)
            ));
        }
        let pos = e
            .rect(SUBMIT)
            .expect("actual disabled export button")
            .center();
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![pointer(pos, true)],
            vec![pointer(pos, false)],
        ] {
            assert!(
                taken_frame(
                    &mut e,
                    &mut draft,
                    &mut tick,
                    events,
                    Some(&mut observe_owner)
                ),
                "owner consumed modal: {owner}"
            );
        }
        assert_eq!(
            snapshot(&e),
            before,
            "owner/canonical state changed: {owner}"
        );
        assert!(!path.exists(), "owner bypass published: {owner}");
        assert!(e.app.pending_save.is_some() == (owner == "pending-save"));
        if owner == "help" {
            assert!(matches!(e.app.dialog, Some(Dialog::Help)));
        }
        if owner == "asset-drop" {
            assert!(
                saw_asset_release,
                "release-frame observation was not reached"
            );
            assert!(e.ctx.input(|input| input.pointer.primary_released()));
            // Payload survived the handler; egui ends its lifetime after that callback.
            assert!(!egui::DragAndDrop::has_payload_of_type::<
                super::super::media_bin::AssetDrop,
            >(&e.ctx));
        } else {
            assert!(
                !e.app.marker_ui_available(&e.ctx) || !e.app.studio.can_export_chapters(),
                "owner cleared: {owner}"
            );
        }
        if owner == "caption-capture" {
            assert!(e.app.timeline.caption_capture);
        }
        egui::DragAndDrop::clear_payload(&e.ctx);
    }
}
fn ruler(e: &Editor) -> egui::Rect {
    fn find(shape: &egui::Shape) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Rect(r) if r.fill == crate::ui::PANEL && r.rect.height() == 27.0 => {
                Some(r.rect)
            }
            egui::Shape::Vec(v) => v.iter().find_map(find),
            _ => None,
        }
    }
    e.output
        .shapes
        .iter()
        .find_map(|s| find(&s.shape))
        .expect("actual timeline ruler")
}
#[test]
fn actual_clip_and_caption_press_owners_block_text_open_and_detached_submit() {
    let base = Fixture::new();
    for caption in [false, true] {
        let mut e = editor(&base, egui::vec2(1280.0, 900.0));
        let media = populated();
        e.app.studio.project.assets = media.studio.project.assets.clone();
        e.app.studio.project.tracks = media.studio.project.tracks.clone();
        e.app.show_bin = false;
        e.app.show_inspector = false;
        settle(&mut e);
        let path = base.0.join(format!("gesture-{caption}.txt"));
        text_path(&mut e, &path);
        let draft = take(&mut e);
        settle(&mut e);
        let ruler = ruler(&e);
        // One subtitle row precedes the two reversed media rows; track-1 is last.
        let row = if caption { 0.0 } else { 2.0 };
        let pos = egui::pos2(
            ruler.left() + 75.0 * e.app.timeline.zoom,
            ruler.bottom() + row * 55.0 + 27.5,
        );
        e.frame(vec![egui::Event::PointerMoved(pos)]);
        e.frame(vec![pointer(pos, true)]);
        if caption {
            assert!(e.app.timeline.caption_drag.is_some() && e.app.timeline.caption_capture);
        } else {
            assert!(e.app.timeline.drag.is_some());
        }
        let before = snapshot(&e);
        assert!(!e.app.submit_chapter_export(&e.ctx, &draft));
        e.app.open_chapter_export(&e.ctx);
        assert!(e.app.dialog.is_none());
        no_output(&e, &path, &before);
        if caption {
            assert!(e.app.timeline.caption_drag.is_some() && e.app.timeline.caption_capture);
        } else {
            assert!(e.app.timeline.drag.is_some());
        }
        e.app.cancel_timeline_gestures();
        // Drain teardown input without dispatching an unrelated timeline click.
        let _ = e.ctx.run(
            egui::RawInput {
                events: vec![pointer(pos, false)],
                ..Default::default()
            },
            |_| {},
        );
        assert!(e.ctx.input(|input| input.pointer.primary_released()));
        assert!(!e.ctx.input(|input| input.pointer.primary_down()));
        no_output(&e, &path, &before);
    }
}
#[test]
fn actual_cancel_and_escape_preempt_same_batch_export_pointer_release() {
    let base = Fixture::new();
    for mode in ["cancel", "escape", "release-first", "escape-first"] {
        let mut e = small(&base);
        let before = snapshot(&e);
        let path = base.0.join(format!("dismiss-{mode}.txt"));
        text_path(&mut e, &path);
        match mode {
            "cancel" => e.click("Cancel"),
            "escape" => e.frame(vec![key(egui::Key::Escape, egui::Modifiers::NONE)]),
            _ => {
                settle(&mut e);
                let pos = e
                    .rect(SUBMIT)
                    .expect("actual enabled export button")
                    .center();
                e.frame(vec![egui::Event::PointerMoved(pos)]);
                e.frame(vec![pointer(pos, true)]);
                assert!(
                    !e.app.studio.chapters_exporting(),
                    "press alone must not submit"
                );
                let escape = key(egui::Key::Escape, egui::Modifiers::NONE);
                e.frame(if mode == "release-first" {
                    vec![pointer(pos, false), escape]
                } else {
                    vec![escape, pointer(pos, false)]
                });
            }
        }
        // Inspect immediately: no subsequent show/poll can hide an enqueue.
        assert!(e.app.dialog.is_none(), "dismissal failed: {mode}");
        no_output(&e, &path, &before);
        settle(&mut e);
        no_output(&e, &path, &before);
    }
}
#[test]
fn detached_text_submit_in_escape_input_context_is_a_noop() {
    let base = Fixture::new();
    let mut e = small(&base);
    let path = base.0.join("detached-escape.txt");
    text_path(&mut e, &path);
    let draft = take(&mut e);
    let before = snapshot(&e);
    let ctx = e.ctx.clone();
    let mut accepted = false;
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ctx| {
            accepted = e.app.submit_chapter_export(ctx, &draft);
        },
    );
    assert!(
        !accepted,
        "detached callback must honor Escape before enqueue"
    );
    no_output(&e, &path, &before);
}
