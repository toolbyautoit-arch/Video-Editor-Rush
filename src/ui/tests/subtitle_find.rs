//! Initial test-first acceptance slice: real widgets and RawInput, no production hooks.
use super::{markers::Editor, *};
use crate::timeline::{Project, SubtitleCue, SubtitleTrack};

const VISIBLE: &str = "find-visible";
const HIDDEN: &str = "find-hidden-locked";
const FIRST: &str = "find-cue-first";
const SECOND: &str = "find-cue-second";
const LOCKED: &str = "find-cue-locked";
const LATE: &str = "find-cue-late";
const ORIGINAL: &str = "find-cue-original";
const DRAFT_NOTICE: &str = "Apply or discard the subtitle draft before navigating.";

fn cue(id: &str, start: i64, end: i64, text: &str) -> SubtitleCue {
    SubtitleCue {
        id: id.into(),
        start: Frame(start),
        end: Frame(end),
        text: text.into(),
        style: Default::default(),
    }
}

fn fixture(size: egui::Vec2) -> Editor {
    let mut e = Editor::new(size);
    let mut visible = SubtitleTrack::new(VISIBLE, "Visible captions");
    // Deliberately unsorted, with coincident duplicate text. IDs are not time keys.
    visible.cues = vec![
        cue(LATE, 80, 100, "Needle \u{03a9} \u{1f642}\nline\t  spaces "),
        cue(FIRST, 10, 24, "needle"),
        cue(SECOND, 10, 24, "needle"),
        cue(ORIGINAL, 40, 60, "committed original"),
    ];
    let mut hidden = SubtitleTrack::new(HIDDEN, "Hidden and locked captions");
    hidden.hidden = true;
    hidden.locked = true;
    hidden.cues = vec![cue(LOCKED, 10, 24, "needle")];
    for (index, track) in [visible, hidden].into_iter().enumerate() {
        e.app.studio.edit(Edit::AddSubtitleTrack { index, track });
    }
    crate::timeline::validate(&e.app.studio.project).expect("valid committed caption fixture");
    assert_eq!(e.app.studio.project.subtitle_tracks.len(), 2);
    // A query/navigation edit must not silently destroy an existing redo branch.
    e.app.studio.edit(Edit::SetNotes {
        notes: "temporary redo branch".into(),
    });
    e.app.studio.undo();
    e.app.studio.select_subtitle(VISIBLE, ORIGINAL);
    e.app.studio.seek(3);
    assert!(e.app.studio.can_undo() && e.app.studio.can_redo());
    assert!(!e.app.tools_available);
    assert!(!e.app.studio.can_paste());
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
    clipboard_available: bool,
    jobs: Vec<crate::studio::JobRecord>,
    saving: bool,
    exporting: bool,
    chapters_exporting: bool,
    relinking: bool,
    missing_searching: bool,
    missing: Vec<PathBuf>,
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
        clipboard_available: e.app.studio.can_paste(),
        jobs: e.app.studio.jobs.clone(),
        saving: e.app.studio.saving,
        exporting: e.app.studio.exporting,
        chapters_exporting: e.app.studio.chapters_exporting(),
        relinking: e.app.studio.relinking(),
        missing_searching: e.app.studio.missing_searching(),
        missing: e.app.studio.missing.clone(),
    }
}

fn selected(e: &Editor) -> Option<(String, String)> {
    e.app
        .studio
        .selected_subtitle()
        .map(|(track, cue)| (track.id.clone(), cue.id.clone()))
}

fn open_find(e: &mut Editor) {
    e.click("Subtitles");
    e.click("Find captions...");
    assert!(
        e.rect("Find captions").is_some(),
        "actual Find captions modal absent"
    );
    assert!(e.app.dialog.is_some());
}

fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}

fn type_query(e: &mut Editor, text: &str) {
    // The query's ID is binding; its empty hint/galley and row punctuation are not.
    e.frame(vec![]);
    let response = e
        .ctx
        .read_response(egui::Id::new("caption-find-query"))
        .expect("actual caption-find-query TextEdit response");
    let pos = response.rect.center();
    e.frame(vec![egui::Event::PointerMoved(pos)]);
    e.frame(vec![button(pos, true)]);
    e.frame(vec![button(pos, false)]);
    e.frame(vec![
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text(text.into()),
    ]);
    e.frame(vec![]);
}

// Match the rendered identity fields, never a bare cue ID also shown in Query.
// Track names/previews are deliberately not copied from the production builder.
fn result_row_identity(e: &Editor, cue_id: &str) -> Option<String> {
    let track = e
        .app
        .studio
        .project
        .subtitle_tracks
        .iter()
        .find(|track| track.cues.iter().any(|cue| cue.id == cue_id))?;
    Some(format!("[{}] | {cue_id} |", track.id))
}
fn result_label(e: &Editor, cue_id: &str) -> Option<String> {
    let identity = result_row_identity(e, cue_id)?;
    fn find(shape: &egui::Shape, identity: &str) -> Option<(String, egui::Rect)> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(identity) => Some((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(children) => children.iter().find_map(|s| find(s, identity)),
            _ => None,
        }
    }
    e.output.shapes.iter().find_map(|shape| {
        let (label, rect) = find(&shape.shape, &identity)?;
        shape.clip_rect.contains(rect.center()).then_some(label)
    })
}

fn click_result(e: &mut Editor, cue_id: &str) {
    // Discover the actual visible row by its required stable identity, not copy.
    let label = result_label(e, cue_id)
        .unwrap_or_else(|| panic!("actual visible result for cue {cue_id:?} absent"));
    e.click(&label);
}

fn assert_activated(e: &Editor, track: &str, cue: &str, start: i64, before: &Unchanged) {
    assert_eq!(selected(e), Some((track.into(), cue.into())));
    assert_eq!(e.app.studio.playhead, start, "seek exactly to cue start");
    assert_eq!(
        e.app.subtitles.track, track,
        "remember exact subtitle track"
    );
    assert!(e.app.show_inspector);
    assert!(e.app.inspector_tab == InspectorTab::Properties);
    assert_eq!(
        &snapshot(e),
        before,
        "navigation is not a document/history/job edit"
    );
}

#[test]
fn actual_subtitles_menu_opens_find_at_both_supported_sizes() {
    // Catches a missing/selected-track-only menu hook and an unreachable close action.
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut e = Editor::new(size);
        assert!(e.app.studio.project.subtitle_tracks.is_empty());
        let before = snapshot(&e);
        open_find(&mut e);
        assert!(e.rect("Query").is_some());
        e.click("Done");
        assert!(
            e.app.dialog.is_none(),
            "actual Done must close Find captions"
        );
        assert_eq!(snapshot(&e), before);
    }
}

#[test]
fn actual_committed_all_track_rows_are_local_until_explicit_stable_id_navigation() {
    // Catches auto-activation, visible/unlocked-only filtering, time-key deduplication,
    // canonical-vector reordering, incorrect tie order, inexact seeking and no wrap.
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut e = fixture(size);
        e.app.show_inspector = false;
        e.app.inspector_tab = InspectorTab::Notes;
        let before = snapshot(&e);
        let original_selection = selected(&e);
        open_find(&mut e);
        type_query(&mut e, "needle");
        for id in [FIRST, SECOND, LOCKED, LATE] {
            assert!(
                result_label(&e, id).is_some(),
                "missing committed match {id}"
            );
        }
        assert!(result_label(&e, ORIGINAL).is_none());
        assert_eq!(selected(&e), original_selection, "query must not select");
        assert_eq!(e.app.studio.playhead, 3, "query must not seek");
        assert_eq!(snapshot(&e), before);

        e.click("Match case");
        assert!(
            result_label(&e, LATE).is_none(),
            "case ON excludes capital Needle"
        );
        e.click("Match case");
        assert!(
            result_label(&e, LATE).is_some(),
            "case OFF includes capital Needle"
        );
        click_result(&mut e, SECOND);
        assert_eq!(
            selected(&e),
            original_selection,
            "row click is a local cursor only"
        );
        assert_eq!(e.app.studio.playhead, 3, "row click must not seek");
        assert!(
            !e.app.show_inspector,
            "row click must not reveal the inspector"
        );
        assert!(e.app.inspector_tab == InspectorTab::Notes);
        assert_eq!(snapshot(&e), before);

        e.click("Go to caption");
        assert_activated(&e, VISIBLE, SECOND, 10, &before);
        // Hand-derived (start, track-vector, cue-vector) order: FIRST, SECOND,
        // LOCKED, LATE. Equal start/text never substitutes a different identity.
        for (action, track, id, start) in [
            ("Next match", HIDDEN, LOCKED, 10),
            ("Next match", VISIBLE, LATE, 80),
            ("Next match", VISIBLE, FIRST, 10),
            ("Next match", VISIBLE, SECOND, 10),
            ("Previous match", VISIBLE, FIRST, 10),
            ("Previous match", VISIBLE, LATE, 80),
            ("Previous match", HIDDEN, LOCKED, 10),
            ("Previous match", VISIBLE, SECOND, 10),
        ] {
            e.click(action);
            assert_activated(&e, track, id, start, &before);
        }
        e.click("Done");
        assert!(e.app.dialog.is_none());
        assert_eq!(snapshot(&e), before);
    }
}

#[test]
fn actual_pending_inspector_text_draft_blocks_navigation_without_applying_or_discarding() {
    // Catches searching transient inspector text, auto-Apply/discard and any of the
    // three actual navigation buttons bypassing the pending-draft gate.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    let before = snapshot(&e);
    let original_selection = selected(&e);
    e.type_text("committed original", "needle draft");
    assert_eq!(snapshot(&e), before, "inspector typing must remain a draft");
    open_find(&mut e);
    type_query(&mut e, "needle");
    assert!(
        result_label(&e, ORIGINAL).is_none(),
        "search committed text, not inspector draft"
    );
    e.click("Match case");
    e.click("Match case");
    click_result(&mut e, LOCKED);
    assert_eq!(selected(&e), original_selection);
    assert_eq!(e.app.studio.playhead, 3);
    assert_eq!(snapshot(&e), before);
    for action in ["Go to caption", "Next match", "Previous match"] {
        e.click(action);
        assert_eq!(
            selected(&e),
            original_selection,
            "{action} must not retarget a pending draft"
        );
        assert_eq!(
            e.app.studio.playhead, 3,
            "{action} must not seek with a pending draft"
        );
        assert_eq!(snapshot(&e), before);
        assert!(
            e.rect(DRAFT_NOTICE).is_some(),
            "actual pending-draft notice absent"
        );
    }
    e.click("Done");
    assert!(e.app.dialog.is_none());
    assert_eq!(snapshot(&e), before);
    assert!(
        e.rect("needle draft").is_some(),
        "pending inspector text was discarded"
    );

    // An explicit actual inspector Apply after closing proves the valid draft
    // survived; no private draft mutation or new pending-check interface is used.
    e.click("Apply subtitle");
    let mut expected = before.project.clone();
    expected.subtitle_tracks[0].cues[3].text = "needle draft".into();
    assert_eq!(e.app.studio.project, expected);
    assert_eq!(
        e.app.studio.gesture_stamp(),
        (before.stamp.0, before.stamp.1 + 1)
    );
    assert!(
        !e.app.studio.can_redo(),
        "only explicit Apply should clear redo"
    );
    e.app.studio.undo();
    assert_eq!(e.app.studio.project, before.project);
}

// Expanded acceptance uses only genuine UI interfaces and observable effects.
use super::super::subtitle_find::{SubtitleFindAction, SubtitleFindDraft};

const STALE_NOTICE: &str = "Project/document changed. Close and reopen Find captions.";

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn click_at(e: &mut Editor, pos: egui::Pos2) {
    e.frame(vec![egui::Event::PointerMoved(pos)]);
    e.frame(vec![button(pos, true)]);
    e.frame(vec![button(pos, false)]);
    e.frame(vec![]);
}

fn focus_query(e: &mut Editor) {
    // Match the working type_query/shared click sequence: a centered Modal uses
    // the previous Area size, so settle once before measuring click geometry.
    // This is one bounded idle frame, not a focus/state mutation or retry loop.
    e.frame(vec![]);
    let id = egui::Id::new("caption-find-query");
    let response = e.ctx.read_response(id).expect("real query TextEdit");
    // Long TextEdit content can extend beyond its bounded scroll region. Click
    // only the visible band between the binding Query/Match case controls.
    let top = e.rect("Query").expect("visible Query label").bottom() + 2.0;
    let bottom = e
        .rect("Match case")
        .expect("visible Match case label")
        .top()
        - 2.0;
    let visible = response.rect.intersect(egui::Rect::from_min_max(
        egui::pos2(response.rect.left(), top),
        egui::pos2(response.rect.right(), bottom),
    ));
    assert!(
        visible.is_positive(),
        "query must have a clickable visible region"
    );
    let pos = visible.center();
    click_at(e, pos);
    let after = e.ctx.read_response(id).expect("query response after click");
    if after.enabled() {
        // Disabled stale-query attempts deliberately do not gain focus. Enabled
        // attempts must really focus this TextEdit before any keyboard input.
        assert!(
            e.ctx.memory(|memory| memory.has_focus(id)),
            "query click did not focus TextEdit: pos={pos:?}, measured={:?}, current={:?}, interact={:?}, focused={:?}",
            response.rect,
            after.rect,
            after.interact_rect,
            e.ctx.memory(|memory| memory.focused()),
        );
    }
}

fn paste_query(e: &mut Editor, text: &str) {
    focus_query(e);
    let id = egui::Id::new("caption-find-query");
    let enabled = e
        .ctx
        .read_response(id)
        .expect("query before Paste")
        .enabled();
    // egui 0.33.3 handles these in order. Backspace is required for the empty
    // replacement because Event::Paste("") is a no-op; keep that coverage.
    e.frame(vec![
        key_event(egui::Key::A, egui::Modifiers::COMMAND),
        key_event(egui::Key::Backspace, egui::Modifiers::NONE),
        egui::Event::Paste(text.into()),
    ]);
    if enabled {
        // TextEdit emits its complete current value even when its galley is
        // clipped. Observe that real UI output, never private Find draft data.
        let actual = e
            .output
            .platform_output
            .events
            .iter()
            .rev()
            .find_map(|event| {
                let info = event.widget_info();
                (info.typ == egui::WidgetType::TextEdit)
                    .then_some(info.current_text_value.as_deref())
                    .flatten()
            });
        assert_eq!(
            actual,
            Some(text),
            "query Paste was not delivered exactly: focused={:?}, query_response={:?}, widget_events={:?}",
            e.ctx.memory(|memory| memory.focused()),
            e.ctx.read_response(id).map(|response| response.rect),
            e.output.platform_output.events,
        );
    }
    e.frame(vec![]);
}

fn painted_text(e: &Editor, wanted: &str) -> bool {
    fn contains(shape: &egui::Shape, wanted: &str) -> bool {
        match shape {
            egui::Shape::Text(t) => t.galley.text() == wanted,
            egui::Shape::Vec(children) => children.iter().any(|s| contains(s, wanted)),
            _ => false,
        }
    }
    e.output.shapes.iter().any(|s| contains(&s.shape, wanted))
}

fn take_find(e: &mut Editor) -> Box<SubtitleFindDraft> {
    let Some(Dialog::SubtitleFind(draft)) = e.app.dialog.take() else {
        panic!("actual Find dialog expected")
    };
    draft
}

fn assert_no_navigation(
    e: &Editor,
    selection: &Option<(String, String)>,
    at: i64,
    before: &Unchanged,
) {
    assert_eq!(&selected(e), selection);
    assert_eq!(e.app.studio.playhead, at);
    assert_eq!(&snapshot(e), before);
}

#[test]
fn actual_query_cursor_retention_removal_zero_one_and_reopen_defaults() {
    // Catches cursor auto-selection, stale local identity and missing no-cursor rules.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    let before = snapshot(&e);
    open_find(&mut e);
    paste_query(&mut e, "needle");
    e.click("Next match");
    assert_activated(&e, VISIBLE, FIRST, 10, &before);
    click_result(&mut e, SECOND);
    paste_query(&mut e, "needl");
    e.click("Match case");
    e.click("Go to caption");
    assert_activated(&e, VISIBLE, SECOND, 10, &before);
    paste_query(&mut e, "Needle \u{03a9}");
    let selection = selected(&e);
    e.click("Go to caption"); // Old SECOND identity no longer matches.
    assert_no_navigation(&e, &selection, 10, &before);
    for action in ["Next match", "Next match", "Previous match"] {
        e.click(action);
        assert_activated(&e, VISIBLE, LATE, 80, &before);
    }
    for query in ["does not occur", ""] {
        paste_query(&mut e, query);
        let selection = selected(&e);
        for action in ["Go to caption", "Next match", "Previous match"] {
            e.click(action);
            assert_no_navigation(&e, &selection, 80, &before);
        }
        for id in [FIRST, SECOND, LOCKED, LATE, ORIGINAL] {
            assert!(result_label(&e, id).is_none());
        }
    }
    e.click("Done");
    open_find(&mut e);
    for id in [FIRST, SECOND, LOCKED, LATE] {
        assert!(result_label(&e, id).is_none(), "reopen query must be empty");
    }
    paste_query(&mut e, "needle");
    assert!(result_label(&e, LATE).is_some(), "reopen case defaults OFF");
    e.click("Previous match");
    assert_activated(&e, VISIBLE, LATE, 80, &before);
    e.click("Done");
}

#[test]
fn actual_literal_multiline_case_unicode_and_scalar_query_limit() {
    // Catches byte limits, truncation, normalization, regex and whitespace rewriting.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    e.app.studio.project.subtitle_tracks[0].cues.extend([
        cue(
            "literal-unicode",
            110,
            120,
            "Stra\u{00df}e \u{00e9} \u{0130} [a.*]",
        ),
        cue("scalar-limit", 120, 130, &"\u{1f642}".repeat(1025)),
    ]);
    crate::timeline::validate(&e.app.studio.project).unwrap();
    e.frame(vec![]);
    let before = snapshot(&e);
    let original = selected(&e);
    open_find(&mut e);
    for (query, id, matches) in [
        ("\nline\t  spaces ", LATE, true),
        ("\nline\t spaces ", LATE, false),
        ("needle \u{03c9}", LATE, true),
        ("STRASSE", "literal-unicode", false),
        ("e\u{301}", "literal-unicode", false),
        ("i\u{307}", "literal-unicode", true),
        ("[a.*]", "literal-unicode", true),
        ("a.+", "literal-unicode", false),
        ("Visible captions", FIRST, false),
        (FIRST, FIRST, false),
    ] {
        paste_query(&mut e, query);
        assert_eq!(
            result_label(&e, id).is_some(),
            matches,
            "literal query {query:?}"
        );
        assert_no_navigation(&e, &original, 3, &before);
    }
    paste_query(&mut e, "needle \u{03c9}");
    e.click("Match case");
    assert!(result_label(&e, LATE).is_none());
    e.click("Match case");
    assert!(result_label(&e, LATE).is_some());

    let valid = "\u{1f642}".repeat(1024);
    paste_query(&mut e, &valid);
    assert!(
        result_label(&e, "scalar-limit").is_some(),
        "1024 non-ASCII scalars accepted"
    );
    let invalid = "\u{1f642}".repeat(1025);
    paste_query(&mut e, &invalid);
    assert!(
        painted_text(&e, &invalid),
        "over-limit text must be retained/displayed, not truncated"
    );
    assert!(e.rect("Query exceeds 1024 Unicode characters.").is_some());
    assert!(result_label(&e, "scalar-limit").is_none());
    for action in ["Go to caption", "Next match", "Previous match"] {
        e.click(action);
        assert_no_navigation(&e, &original, 3, &before);
    }
    paste_query(&mut e, &valid);
    assert!(
        result_label(&e, "scalar-limit").is_some(),
        "valid query recovers without reopen"
    );
    e.click("Done");
}

#[test]
fn actual_modal_query_owns_clipboard_enter_and_timeline_keys() {
    // Catches forwarding query cut/paste, Delete, S, Space or arrows to the timeline.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    let before = snapshot(&e);
    let original = selected(&e);
    open_find(&mut e);
    paste_query(&mut e, "needle");
    click_result(&mut e, SECOND);
    focus_query(&mut e);
    e.frame(vec![
        key_event(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Copy,
    ]);
    assert!(
        e.output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == "needle")
        }),
        "query Copy should export the selected query text"
    );
    e.frame(vec![egui::Event::Cut]);
    assert!(
        e.output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == "needle")
        }),
        "query Cut should export text without cutting a timeline caption"
    );
    e.frame(vec![egui::Event::Paste("needle".into())]);
    e.frame(vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)]);
    assert_no_navigation(&e, &original, 3, &before);
    for key in [
        egui::Key::S,
        egui::Key::Delete,
        egui::Key::Space,
        egui::Key::ArrowLeft,
        egui::Key::ArrowRight,
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::F3,
    ] {
        e.frame(vec![key_event(key, egui::Modifiers::NONE)]);
        assert_no_navigation(&e, &original, 3, &before);
        assert!(!e.app.studio.playing);
        assert!(matches!(e.app.dialog, Some(Dialog::SubtitleFind(_))));
    }
    e.frame(vec![key_event(egui::Key::F, egui::Modifiers::COMMAND)]);
    assert_no_navigation(&e, &original, 3, &before);
    e.click("Done");
}

#[test]
fn actual_escape_beats_pointer_release_and_detached_activation() {
    // Catches checking Escape only after an already-armed navigation button runs.
    for label in ["Go to caption", "Next match", "Previous match"] {
        let mut e = fixture(egui::vec2(1000.0, 760.0));
        let before = snapshot(&e);
        let original = selected(&e);
        open_find(&mut e);
        paste_query(&mut e, "needle");
        click_result(&mut e, SECOND);
        let pos = e.rect(label).expect("actual navigation button").center();
        e.frame(vec![egui::Event::PointerMoved(pos)]);
        e.frame(vec![button(pos, true)]);
        e.frame(vec![
            button(pos, false),
            key_event(egui::Key::Escape, egui::Modifiers::NONE),
        ]);
        assert!(e.app.dialog.is_none(), "Escape must close before {label}");
        assert_no_navigation(&e, &original, 3, &before);
    }
    for action in [
        SubtitleFindAction::Go,
        SubtitleFindAction::Next,
        SubtitleFindAction::Previous,
    ] {
        let mut e = fixture(egui::vec2(1000.0, 760.0));
        let before = snapshot(&e);
        let original = selected(&e);
        open_find(&mut e);
        paste_query(&mut e, "needle");
        click_result(&mut e, SECOND);
        let mut draft = take_find(&mut e);
        let ctx = e.ctx.clone();
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
                ..Default::default()
            },
            |ctx| e.app.subtitle_find_dispatch(ctx, &mut draft, action),
        );
        assert_no_navigation(&e, &original, 3, &before);
    }
}

#[test]
fn detached_owner_guards_reject_open_and_dispatch_without_advancing_cursor() {
    // Catches dispatch-only ownership holes, clearing foreign owners and blocked cursor motion.
    use super::super::media_bin::AssetDrop;
    for owner in [
        "saving",
        "pending-save",
        "foreign-modal",
        "asset-drop",
        "caption-capture",
    ] {
        let mut e = fixture(egui::vec2(1000.0, 760.0));
        open_find(&mut e);
        paste_query(&mut e, "needle");
        click_result(&mut e, SECOND);
        let mut draft = take_find(&mut e);
        match owner {
            "saving" => e.app.studio.saving = true,
            "pending-save" => e.app.pending_save = Some(Intent::New),
            "foreign-modal" => e.app.dialog = Some(Dialog::Help),
            "asset-drop" => egui::DragAndDrop::set_payload(
                &e.ctx,
                AssetDrop(crate::timeline::AssetId::new("find-payload").unwrap()),
            ),
            "caption-capture" => e.app.timeline.caption_capture = true,
            _ => unreachable!(),
        }
        let before = snapshot(&e);
        let original = selected(&e);
        for action in [
            SubtitleFindAction::Go,
            SubtitleFindAction::Next,
            SubtitleFindAction::Previous,
        ] {
            e.app.subtitle_find_dispatch(&e.ctx, &mut draft, action);
            assert_no_navigation(&e, &original, 3, &before);
        }
        e.app.open_subtitle_find(&e.ctx);
        if owner == "foreign-modal" {
            assert!(
                matches!(e.app.dialog, Some(Dialog::Help)),
                "preserve foreign modal"
            );
        } else {
            assert!(e.app.dialog.is_none(), "{owner} must block opener");
        }
        if owner == "asset-drop" {
            let payload =
                egui::DragAndDrop::payload::<AssetDrop>(&e.ctx).expect("preserve payload");
            assert_eq!(payload.0.as_str(), "find-payload");
        }
        if owner == "caption-capture" {
            assert!(e.app.timeline.caption_capture);
        }
        if owner == "pending-save" {
            assert!(matches!(e.app.pending_save, Some(Intent::New)));
        }
        assert_no_navigation(&e, &original, 3, &before);
        // Remove only the test-installed owner; no UI frame may auto-complete it.
        e.app.studio.saving = false;
        e.app.pending_save = None;
        e.app.dialog = None;
        e.app.timeline.caption_capture = false;
        egui::DragAndDrop::clear_payload(&e.ctx);
        let released = snapshot(&e);
        e.app
            .subtitle_find_dispatch(&e.ctx, &mut draft, SubtitleFindAction::Go);
        assert_activated(&e, VISIBLE, SECOND, 10, &released);
        e.app
            .subtitle_find_dispatch(&e.ctx, &mut draft, SubtitleFindAction::Next);
        assert_activated(&e, HIDDEN, LOCKED, 10, &released);
    }
}

#[test]
fn actual_and_detached_stale_latch_never_revives_after_source_restoration() {
    // Catches refresh-on-stale, direct same-ID retargeting and ABA stamp blindness.
    for detached in [false, true] {
        for change in ["project", "same-id", "base", "document", "undo-aba"] {
            let mut e = fixture(egui::vec2(1000.0, 760.0));
            open_find(&mut e);
            paste_query(&mut e, "needle");
            click_result(&mut e, SECOND);
            let source = snapshot(&e);
            let original = selected(&e);
            let mut draft = detached.then(|| take_find(&mut e));
            match change {
                "project" => e.app.studio.project.notes = "direct changed notes".into(),
                "same-id" => e.app.studio.project.subtitle_tracks[0].cues[2].start = Frame(11),
                "base" => e.app.studio.base_dir = source.base.join("different-base"),
                "document" => e.app.studio.document_path = Some(source.base.join("different.json")),
                "undo-aba" => {
                    e.app.studio.edit(Edit::SetNotes {
                        notes: "ABA".into(),
                    });
                    e.app.studio.undo();
                    assert_eq!(e.app.studio.project, source.project);
                    assert_ne!(e.app.studio.gesture_stamp(), source.stamp);
                }
                _ => unreachable!(),
            }
            let changed = snapshot(&e);
            if let Some(draft) = draft.as_mut() {
                e.app
                    .subtitle_find_dispatch(&e.ctx, draft, SubtitleFindAction::Next);
            } else {
                e.click("Next match");
            }
            assert_no_navigation(&e, &original, 3, &changed);
            e.app.studio.project = source.project.clone();
            e.app.studio.base_dir = source.base.clone();
            e.app.studio.document_path = source.document.clone();
            let restored = snapshot(&e);
            if let Some(mut draft) = draft {
                for action in [
                    SubtitleFindAction::Go,
                    SubtitleFindAction::Next,
                    SubtitleFindAction::Previous,
                ] {
                    e.app.subtitle_find_dispatch(&e.ctx, &mut draft, action);
                    assert_no_navigation(&e, &original, 3, &restored);
                }
                e.app.dialog = Some(Dialog::SubtitleFind(draft));
            }
            e.frame(vec![]);
            e.frame(vec![]);
            assert!(
                e.rect(STALE_NOTICE).is_some(),
                "permanent stale notice: {change}, detached={detached}"
            );
            for id in [FIRST, SECOND, LOCKED, LATE] {
                assert!(result_label(&e, id).is_none());
            }
            for action in ["Go to caption", "Next match", "Previous match"] {
                e.click(action);
                assert_no_navigation(&e, &original, 3, &restored);
            }
            paste_query(&mut e, "committed original");
            assert!(
                result_label(&e, ORIGINAL).is_none(),
                "stale query must not revive rows"
            );
            assert!(e.rect(STALE_NOTICE).is_some());
            e.click("Done");
            assert!(e.app.dialog.is_none());
            open_find(&mut e);
            paste_query(&mut e, "needle");
            e.click("Next match");
            assert_activated(&e, VISIBLE, FIRST, 10, &restored);
            e.click("Done");
        }
    }
}

#[test]
fn actual_pending_draft_escape_and_detached_guards_preserve_local_cursor() {
    // Catches detached bypass of pending state and cursor motion on rejection.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    let before = snapshot(&e);
    let original = selected(&e);
    e.type_text("committed original", "needle unsaved");
    open_find(&mut e);
    paste_query(&mut e, "needle");
    click_result(&mut e, SECOND);
    let mut draft = take_find(&mut e);
    for action in [
        SubtitleFindAction::Go,
        SubtitleFindAction::Next,
        SubtitleFindAction::Previous,
    ] {
        e.app.subtitle_find_dispatch(&e.ctx, &mut draft, action);
        assert_no_navigation(&e, &original, 3, &before);
    }
    // Genuine selection synchronization drops only an orphan from another cue.
    // No private draft data is inspected or rewritten by the test.
    e.app.studio.select_subtitle(VISIBLE, FIRST);
    e.app
        .subtitle_find_dispatch(&e.ctx, &mut draft, SubtitleFindAction::Go);
    assert_activated(&e, VISIBLE, SECOND, 10, &before);
    e.app.dialog = Some(Dialog::SubtitleFind(draft));
    e.frame(vec![]);
    e.frame(vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(e.app.dialog.is_none());
    assert_eq!(snapshot(&e), before);

    let mut e = fixture(egui::vec2(1000.0, 760.0));
    e.type_text("committed original", "needle escape draft");
    let before = snapshot(&e);
    let original = selected(&e);
    open_find(&mut e);
    paste_query(&mut e, "needle");
    click_result(&mut e, SECOND);
    e.frame(vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(e.app.dialog.is_none());
    e.frame(vec![]);
    assert!(e.rect("needle escape draft").is_some());
    assert_no_navigation(&e, &original, 3, &before);
}

fn timeline_ruler(e: &Editor) -> egui::Rect {
    fn find(shape: &egui::Shape) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Rect(rect)
                if rect.fill == crate::ui::PANEL && rect.rect.height() == 27.0 =>
            {
                Some(rect.rect)
            }
            egui::Shape::Vec(children) => children.iter().find_map(find),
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
fn actual_clip_and_caption_press_sessions_guard_detached_dispatch_and_open() {
    // Constructors are private: acquire real sessions through native pointer input.
    // This tests guarding an existing physical gesture, not synthetic session fields.
    for caption in [false, true] {
        let mut e = fixture(egui::vec2(1280.0, 900.0));
        let subtitle_tracks = e.app.studio.project.subtitle_tracks.clone();
        e.app = populated();
        e.app.studio.project.subtitle_tracks = subtitle_tracks;
        e.app.show_bin = false;
        e.app.show_inspector = false;
        e.app.studio.copy(); // Only observable clipboard availability is asserted.
        assert!(e.app.studio.can_paste());
        e.app.studio.edit(Edit::SetNotes {
            notes: "drag guard redo".into(),
        });
        e.app.studio.undo();
        e.frame(vec![]);
        open_find(&mut e);
        paste_query(&mut e, "needle");
        click_result(&mut e, SECOND);
        let mut draft = take_find(&mut e);
        e.frame(vec![]);
        e.frame(vec![]);
        let ruler = timeline_ruler(&e);
        // Visible captions are the second reversed subtitle row; video track-1
        // is the second reversed media row, after the two subtitle rows.
        let (frame, row) = if caption { (50.0, 1.0) } else { (75.0, 3.0) };
        let pos = egui::pos2(
            ruler.left() + frame * e.app.timeline.zoom,
            ruler.bottom() + row * 55.0 + 27.5,
        );
        e.frame(vec![egui::Event::PointerMoved(pos)]);
        e.frame(vec![button(pos, true)]);
        if caption {
            assert!(
                e.app.timeline.caption_drag.is_some(),
                "actual caption press created session"
            );
            assert!(e.app.timeline.caption_capture);
        } else {
            assert!(
                e.app.timeline.drag.is_some(),
                "actual clip press created session"
            );
        }
        let before = snapshot(&e);
        let original = selected(&e);
        let at = e.app.studio.playhead;
        for action in [
            SubtitleFindAction::Go,
            SubtitleFindAction::Next,
            SubtitleFindAction::Previous,
        ] {
            e.app.subtitle_find_dispatch(&e.ctx, &mut draft, action);
            assert_no_navigation(&e, &original, at, &before);
        }
        e.app.open_subtitle_find(&e.ctx);
        assert!(e.app.dialog.is_none());
        if caption {
            assert!(e.app.timeline.caption_drag.is_some());
            assert!(e.app.timeline.caption_capture);
        } else {
            assert!(e.app.timeline.drag.is_some());
        }
        assert_no_navigation(&e, &original, at, &before);
        e.app.cancel_timeline_gestures();
        e.frame(vec![button(pos, false)]);
        assert_eq!(snapshot(&e), before);
    }
}

#[test]
fn detached_real_pending_relink_search_blocks_open_and_navigation() {
    // Real queued search owns Studio until cancellation/poll; do not fake private
    // PendingRelink state or frame the app and accidentally consume its reply.
    let mut e = fixture(egui::vec2(1000.0, 760.0));
    let project = e.app.studio.project.clone();
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    e.app = DesktopApp::new(
        Some(Toolchain {
            ffmpeg: "unused-find-guard-ffmpeg".into(),
            ffprobe: "unused-find-guard-ffprobe".into(),
        }),
        base.clone(),
    );
    e.app.studio.project = project;
    e.app.studio.edit(Edit::SetNotes {
        notes: "relink redo".into(),
    });
    e.app.studio.undo();
    e.app.studio.select_subtitle(VISIBLE, ORIGINAL);
    e.app.studio.seek(3);
    e.frame(vec![]);
    open_find(&mut e);
    paste_query(&mut e, "needle");
    click_result(&mut e, SECOND);
    let mut draft = take_find(&mut e);
    e.app
        .studio
        .relink_missing(base.join(".agentteam/caption-find/nonexistent-relink-search-root"));
    assert!(
        e.app.studio.relinking(),
        "real search queued pending ownership"
    );
    let before = snapshot(&e);
    let original = selected(&e);
    for action in [
        SubtitleFindAction::Go,
        SubtitleFindAction::Next,
        SubtitleFindAction::Previous,
    ] {
        e.app.subtitle_find_dispatch(&e.ctx, &mut draft, action);
        assert_no_navigation(&e, &original, 3, &before);
        assert!(e.app.studio.relinking());
    }
    e.app.open_subtitle_find(&e.ctx);
    assert!(e.app.dialog.is_none());
    assert!(
        e.app.studio.relinking(),
        "opener must not cancel foreign work"
    );
    e.app.studio.cancel_missing_search();
    assert!(!e.app.studio.relinking());
    let released = snapshot(&e);
    e.app
        .subtitle_find_dispatch(&e.ctx, &mut draft, SubtitleFindAction::Go);
    assert_activated(&e, VISIBLE, SECOND, 10, &released);
}

fn visible_result(e: &Editor, cue_id: &str) -> Option<(egui::Rect, egui::Rect)> {
    let identity = result_row_identity(e, cue_id)?;
    fn find(shape: &egui::Shape, identity: &str) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(identity) => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            egui::Shape::Vec(children) => children.iter().find_map(|s| find(s, identity)),
            _ => None,
        }
    }
    e.output.shapes.iter().find_map(|shape| {
        let rect = find(&shape.shape, &identity)?;
        shape
            .clip_rect
            .contains(rect.center())
            .then_some((rect, shape.clip_rect))
    })
}

fn assert_done_on_screen(e: &Editor, size: egui::Vec2) {
    let done = e
        .rect("Done")
        .expect("Done remains visible during bounded result scrolling");
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(done));
}

#[test]
fn actual_4096_unicode_results_last_identity_and_done_are_finitely_reachable() {
    // Catches unbounded modal height, non-scalar preview slicing and unreachable last rows.
    const COUNT: usize = 4096;
    const MAX_SCROLLS: usize = 128;
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut e = Editor::new(size);
        let mut track = SubtitleTrack::new("many-track", "Many Unicode captions");
        let text = format!("needle {}", "\u{754c}\u{1f642}e\u{301}".repeat(48));
        assert!(text.len() * COUNT < 4 * 1024 * 1024);
        track.cues = (0..COUNT)
            .rev()
            .map(|i| {
                cue(
                    &format!("many-{i:04}"),
                    i as i64 * 10,
                    i as i64 * 10 + 5,
                    &text,
                )
            })
            .collect();
        e.app
            .studio
            .edit(Edit::AddSubtitleTrack { index: 0, track });
        e.app.studio.edit(Edit::SetNotes {
            notes: "large redo branch".into(),
        });
        e.app.studio.undo();
        crate::timeline::validate(&e.app.studio.project).unwrap();
        let before = snapshot(&e);
        let original = selected(&e);
        open_find(&mut e);
        paste_query(&mut e, "needle");
        assert_done_on_screen(&e, size);
        assert!(
            visible_result(&e, "many-4095").is_none(),
            "must require real scrolling"
        );
        let (first, _) =
            visible_result(&e, "many-0000").expect("first chronological match visible");
        let pointer = first.center();
        let mut scrolls = 0;
        while visible_result(&e, "many-4095").is_none() && scrolls < MAX_SCROLLS {
            e.frame(vec![
                egui::Event::PointerMoved(pointer),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -8192.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            e.frame(vec![]);
            assert_done_on_screen(&e, size);
            scrolls += 1;
        }
        for _ in 0..4 {
            e.frame(vec![]);
        }
        let (last, _) = visible_result(&e, "many-4095").unwrap_or_else(|| {
            panic!(
                "last identity inaccessible after {scrolls}/{MAX_SCROLLS} wheel inputs at {size:?}"
            )
        });
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(last.center()));
        click_at(&mut e, last.center());
        assert_no_navigation(&e, &original, 0, &before);
        e.click("Go to caption");
        assert_activated(&e, "many-track", "many-4095", 40950, &before);
        e.click("Next match");
        assert_activated(&e, "many-track", "many-0000", 0, &before);
        assert_done_on_screen(&e, size);
        e.click("Done");
        assert!(e.app.dialog.is_none());
        assert_eq!(snapshot(&e), before);
    }
}

#[test]
fn actual_subtitle_only_no_tools_near_i64_max_seeks_exact_start() {
    // Catches rounding, start+duration overflow and accidental dependency on media/tools.
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    let mut track = SubtitleTrack::new("near-max-track", "Near max");
    track.cues = vec![cue(
        "near-max-cue",
        i64::MAX - 10,
        i64::MAX - 1,
        "needle near max",
    )];
    e.app
        .studio
        .edit(Edit::AddSubtitleTrack { index: 0, track });
    e.app.studio.edit(Edit::SetNotes {
        notes: "near max redo".into(),
    });
    e.app.studio.undo();
    crate::timeline::validate(&e.app.studio.project).unwrap();
    assert!(e.app.studio.project.assets.is_empty());
    assert!(!e.app.tools_available);
    let before = snapshot(&e);
    open_find(&mut e);
    paste_query(&mut e, "needle");
    e.click("Next match");
    assert_activated(&e, "near-max-track", "near-max-cue", i64::MAX - 10, &before);
    e.click("Previous match");
    assert_activated(&e, "near-max-track", "near-max-cue", i64::MAX - 10, &before);
    e.click("Done");
}
