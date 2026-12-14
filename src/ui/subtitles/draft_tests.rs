use super::{DesktopApp, SubtitleCue, TextAnchor, egui};
use crate::timeline::{Edit, Frame, Project, SubtitleTrack, TextStyle};
use std::path::PathBuf;

struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
}

impl Editor {
    fn new() -> Self {
        let base = PathBuf::from("draft-test-base");
        let mut app = DesktopApp::new(None, base.clone());
        let cue = SubtitleCue {
            id: "cue-a".into(),
            start: Frame(20),
            end: Frame(80),
            text: "Canonical caption\nsecond line".into(),
            style: TextStyle::default(),
        };
        let mut other = cue.clone();
        other.id = "cue-b".into();
        let mut track = SubtitleTrack::new("captions-a", "First track");
        track.cues = vec![cue, other];
        app.studio.project.subtitle_tracks =
            vec![track, SubtitleTrack::new("captions-b", "Second track")];
        app.studio.document_path = Some(base.join("original.json"));
        app.studio.select_subtitle("captions-a", "cue-a");
        app.studio.edit(Edit::SetNotes {
            notes: "history baseline".into(),
        });
        crate::timeline::validate(&app.studio.project).expect("valid subtitle-only fixture");
        assert!(app.studio.can_undo());
        Self {
            app,
            ctx: egui::Context::default(),
        }
    }

    fn canonical(&self) -> SubtitleCue {
        self.app
            .studio
            .selected_subtitle()
            .expect("selected canonical cue")
            .1
            .clone()
    }

    fn inspector(&mut self) -> bool {
        let mut shown = false;
        let _ = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    shown = self.app.subtitle_inspector(ui);
                });
            },
        );
        shown
    }

    fn document_state(&self) -> (Project, (u64, u64), bool, bool, bool) {
        (
            self.app.studio.project.clone(),
            self.app.studio.gesture_stamp(),
            self.app.studio.dirty,
            self.app.studio.can_undo(),
            self.app.studio.can_redo(),
        )
    }

    fn pending_draft(&mut self) -> SubtitleCue {
        assert!(self.inspector());
        let before = self.document_state();
        // Mutate the genuine transient inspector buffer, not a canonical cue or mock gate.
        let draft = self.app.subtitles.draft.as_mut().expect("inspector draft");
        draft.text = " \tunsaved caption\r\n第二行 😀  \r".into();
        draft.start = Frame(23);
        draft.end = Frame(91);
        draft.style.font_size = 51;
        draft.style.color = [11, 22, 33, 144];
        draft.style.outline_color = [55, 66, 77, 188];
        draft.style.outline_width = 7;
        draft.style.anchor = TextAnchor::TopCenter;
        draft.style.margin = 83;
        let draft = draft.clone();
        assert_ne!(draft, self.canonical());
        assert!(self.app.subtitle_draft_pending());
        assert_eq!(self.app.subtitles.draft.as_ref(), Some(&draft));
        assert_eq!(self.document_state(), before);
        draft
    }

    fn assert_reset(&mut self, pending_first: bool) {
        let canonical = self.canonical();
        let before = self.document_state();
        if pending_first {
            assert!(!self.app.subtitle_draft_pending());
        } else {
            assert!(self.inspector());
        }
        // Check the inspector path before calling the gate: the gate alone must not fix it.
        assert_eq!(self.app.subtitles.draft.as_ref(), Some(&canonical));
        assert!(!self.app.subtitle_draft_pending());
        assert_eq!(self.document_state(), before);
    }
}

#[test]
fn same_origin_preserves_pending_draft() {
    let mut e = Editor::new();
    let pending = e.pending_draft();
    let before = e.document_state();
    for _ in 0..3 {
        assert!(e.app.subtitle_draft_pending());
        assert!(e.inspector());
        assert_eq!(e.app.subtitles.draft.as_ref(), Some(&pending));
        assert_eq!(e.document_state(), before);
    }

    // Provenance is deliberately narrower than the whole Project. Unstamped,
    // unrelated metadata is not a reason to discard a selected cue's valid draft.
    e.app.studio.project.subtitle_tracks[1].name = "Renamed unrelated track".into();
    let before = e.document_state();
    assert!(e.inspector());
    assert!(e.app.subtitle_draft_pending());
    assert_eq!(e.app.subtitles.draft.as_ref(), Some(&pending));
    assert_eq!(e.document_state(), before);

    // Reverting the entire transient cue is no longer pending; nothing is applied.
    e.app.subtitles.draft = Some(e.canonical());
    assert!(!e.app.subtitle_draft_pending());
    assert_eq!(e.document_state(), before);
}

#[test]
fn pending_check_detects_each_text_style_and_timing_change() {
    for change in 0..9 {
        let mut e = Editor::new();
        assert!(e.inspector());
        let canonical = e.canonical();
        let before = e.document_state();
        assert!(!e.app.subtitle_draft_pending());
        let draft = e.app.subtitles.draft.as_mut().expect("inspector draft");
        match change {
            0 => draft.text = "text-only draft".into(),
            1 => draft.start = Frame(21),
            2 => draft.end = Frame(81),
            3 => draft.style.font_size = 52,
            4 => draft.style.color = [1, 2, 3, 4],
            5 => draft.style.outline_color = [5, 6, 7, 8],
            6 => draft.style.outline_width = 6,
            7 => draft.style.anchor = TextAnchor::Center,
            8 => draft.style.margin = 75,
            _ => unreachable!(),
        }
        let draft = draft.clone();
        assert!(e.app.subtitle_draft_pending(), "field change {change}");
        assert_eq!(e.app.subtitles.draft.as_ref(), Some(&draft));
        assert_eq!(e.canonical(), canonical);
        assert_eq!(e.document_state(), before);
    }
}

#[test]
fn track_or_cue_or_base_or_document_change_resets_draft() {
    for pending_first in [false, true] {
        for change in 0..4 {
            let mut e = Editor::new();
            e.pending_draft();
            let canonical = e.canonical();
            let stamp = e.app.studio.gesture_stamp();
            match change {
                0 => {
                    // Move, rather than duplicate, the exact full cue: only the selected
                    // track's identity changes and all canonical IDs remain unique.
                    let cue = e.app.studio.project.subtitle_tracks[0].cues.remove(0);
                    e.app.studio.project.subtitle_tracks[1].cues.push(cue);
                    e.app.studio.select_subtitle("captions-b", "cue-a");
                    assert_eq!(e.canonical(), canonical);
                }
                1 => e.app.studio.select_subtitle("captions-a", "cue-b"),
                2 => e.app.studio.base_dir = PathBuf::from("other-draft-test-base"),
                3 => {
                    e.app.studio.document_path =
                        Some(e.app.studio.base_dir.join("other-document.json"));
                }
                _ => unreachable!(),
            }
            assert_eq!(e.app.studio.gesture_stamp(), stamp);
            crate::timeline::validate(&e.app.studio.project).expect("valid changed source");
            e.assert_reset(pending_first);
        }
    }
}

#[test]
fn same_id_stamp_aba_resets_draft() {
    for pending_first in [false, true] {
        for change in 0..4 {
            let mut e = Editor::new();
            e.pending_draft();
            let project = e.app.studio.project.clone();
            let canonical = e.canonical();
            let document = e.app.studio.document_path.clone();
            let stamp = e.app.studio.gesture_stamp();
            match change {
                0 => e.app.studio.edit(Edit::SetNotes {
                    notes: "stamp changes without changing selected cue".into(),
                }),
                1 => {
                    e.app.studio.edit(Edit::SetNotes {
                        notes: "edit then undo ABA".into(),
                    });
                    e.app.studio.undo();
                    assert!(e.app.studio.can_redo());
                }
                2 => {
                    e.app.studio.undo();
                    e.app.studio.redo();
                }
                3 => {
                    e.app.studio.new_project();
                    e.app.studio.project = project.clone();
                    e.app.studio.document_path = document;
                    e.app.studio.select_subtitle("captions-a", "cue-a");
                }
                _ => unreachable!(),
            }
            if change != 0 {
                assert_eq!(
                    e.app.studio.project, project,
                    "ABA restored the full Project"
                );
            }
            assert_eq!(e.canonical(), canonical);
            assert_ne!(e.app.studio.gesture_stamp(), stamp);
            e.assert_reset(pending_first);
        }
    }
}

#[test]
fn direct_same_id_canonical_change_resets_draft() {
    for pending_first in [false, true] {
        for change in 0..4 {
            let mut e = Editor::new();
            e.pending_draft();
            let original = e.canonical();
            let stamp = e.app.studio.gesture_stamp();
            let cue = &mut e.app.studio.project.subtitle_tracks[0].cues[0];
            match change {
                0 => cue.text = "direct replacement without a Studio edit".into(),
                1 => cue.style.color = [12, 34, 56, 78],
                2 => cue.start = Frame(21),
                3 => cue.end = Frame(81),
                _ => unreachable!(),
            }
            assert_eq!(e.canonical().id, original.id);
            assert_ne!(e.canonical(), original);
            assert_eq!(e.app.studio.gesture_stamp(), stamp);
            e.assert_reset(pending_first);
        }
    }
}

#[test]
fn no_selection_clears_draft() {
    for pending_first in [false, true] {
        for change in 0..3 {
            let mut e = Editor::new();
            e.pending_draft();
            match change {
                0 => e.app.studio.select(None),
                1 => {
                    // Even an unresolved selection left by direct canonical removal clears.
                    e.app.studio.project.subtitle_tracks[0].cues.remove(0);
                }
                2 => e.app.studio.new_project(),
                _ => unreachable!(),
            }
            assert!(e.app.studio.selected_subtitle().is_none());
            let before = e.document_state();
            if pending_first {
                assert!(!e.app.subtitle_draft_pending());
            } else {
                assert!(!e.inspector());
            }
            assert!(e.app.subtitles.origin.is_none());
            assert!(e.app.subtitles.draft.is_none());
            assert!(!e.app.subtitle_draft_pending());
            assert_eq!(e.document_state(), before);
        }
    }
}

#[test]
fn pending_check_syncs_before_inspector() {
    let mut e = Editor::new();
    assert!(e.app.subtitles.draft.is_none());
    let canonical = e.canonical();
    let before = e.document_state();
    assert!(!e.app.subtitle_draft_pending());
    assert_eq!(e.app.subtitles.draft.as_ref(), Some(&canonical));
    assert_eq!(e.document_state(), before);

    let orphan = e.pending_draft();
    e.app.studio.select_subtitle("captions-a", "cue-b");
    assert_eq!(e.app.subtitles.draft.as_ref(), Some(&orphan));
    let canonical = e.canonical();
    let before = e.document_state();
    // No inspector frame has run since selection changed. A stale orphan cannot
    // block the modal dispatcher just because the inspector has not painted yet.
    assert!(!e.app.subtitle_draft_pending());
    assert_eq!(e.app.subtitles.draft.as_ref(), Some(&canonical));
    assert_eq!(e.document_state(), before);
    assert!(e.inspector());
    assert_eq!(e.app.subtitles.draft.as_ref(), Some(&canonical));
}
