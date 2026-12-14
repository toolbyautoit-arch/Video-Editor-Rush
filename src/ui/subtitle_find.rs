//! Transient, all-track caption navigation. Searching and row selection never edit Studio.
use super::{AMBER, DesktopApp, Dialog, InspectorTab, egui, markers::SourceSnapshot};
use crate::subtitle_search::{self, Error, Match};
use std::collections::HashMap;

const STALE_NOTICE: &str = "Project/document changed. Close and reopen Find captions.";
const DRAFT_NOTICE: &str = "Apply or discard the subtitle draft before navigating.";
const BUSY_NOTICE: &str = "Finish the other operation or input gesture first.";

struct ResultRow {
    target: Match,
    label: String,
}

pub(super) struct SubtitleFindDraft {
    source: SourceSnapshot,
    query: String,
    match_case: bool,
    cached_query: Option<(String, bool)>,
    results: Vec<ResultRow>,
    cursor: Option<(String, String)>,
    stale: bool,
    error: Option<String>,
    notice: Option<&'static str>,
}

impl SubtitleFindDraft {
    fn new(app: &DesktopApp) -> Self {
        Self {
            source: SourceSnapshot::new(app),
            query: String::new(),
            match_case: false,
            cached_query: None,
            results: Vec::new(),
            cursor: None,
            stale: false,
            error: None,
            notice: None,
        }
    }

    fn invalidate(&mut self) {
        self.stale = true;
        self.results.clear();
        self.cursor = None;
        self.error = None;
        self.notice = Some(STALE_NOTICE);
    }

    // Unlike marker drafts, a stale finder can never refresh or revive after ABA.
    fn sync(&mut self, app: &DesktopApp) -> bool {
        if !self.stale && !self.source.fresh(app) {
            self.invalidate();
        }
        !self.stale
    }

    fn refresh_results(&mut self, app: &DesktopApp) {
        if !self.sync(app)
            || self
                .cached_query
                .as_ref()
                .is_some_and(|(query, case)| query == &self.query && *case == self.match_case)
        {
            return;
        }
        self.cached_query = Some((self.query.clone(), self.match_case));
        self.results.clear();
        self.error = None;
        match subtitle_search::find(&app.studio.project, &self.query, self.match_case) {
            Ok(matches) => {
                // Resolve display data once per search, not by cloning/scanning the Project per row.
                let cues: HashMap<_, _> = app
                    .studio
                    .project
                    .subtitle_tracks
                    .iter()
                    .flat_map(|track| {
                        track.cues.iter().map(move |cue| {
                            (
                                (track.id.as_str(), cue.id.as_str()),
                                (track.name.as_str(), cue),
                            )
                        })
                    })
                    .collect();
                for target in matches {
                    let Some((track_name, cue)) =
                        cues.get(&(target.track_id.as_str(), target.cue_id.as_str()))
                    else {
                        self.invalidate();
                        return;
                    };
                    let label = format!(
                        "{} [{}] | {} | {}-{} f | {}",
                        preview(track_name, 48),
                        target.track_id,
                        target.cue_id,
                        target.start.0,
                        target.end.0,
                        preview(&cue.text, 96),
                    );
                    self.results.push(ResultRow { target, label });
                }
            }
            Err(Error::QueryTooLong { .. }) => {
                self.error = Some("Query exceeds 1024 Unicode characters.".into());
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        if self.cursor.as_ref().is_some_and(|(track, cue)| {
            !self
                .results
                .iter()
                .any(|row| row.target.track_id == *track && row.target.cue_id == *cue)
        }) {
            self.cursor = None;
        }
    }

    fn destination(&self, action: SubtitleFindAction) -> Option<&Match> {
        let count = self.results.len();
        if count == 0 {
            return None;
        }
        let current = self.cursor.as_ref().and_then(|(track, cue)| {
            self.results
                .iter()
                .position(|row| row.target.track_id == *track && row.target.cue_id == *cue)
        });
        let index = match action {
            SubtitleFindAction::Go => current?,
            SubtitleFindAction::Next => current.map_or(0, |index| (index + 1) % count),
            SubtitleFindAction::Previous => {
                current.map_or(count - 1, |index| (index + count - 1) % count)
            }
        };
        Some(&self.results[index].target)
    }
}

// Bound by Unicode scalars before making LF/tab visible in a single result preview.
fn preview(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut text = String::new();
    for ch in chars.by_ref().take(limit) {
        match ch {
            '\n' => text.push_str("\\n"),
            '\t' => text.push_str("\\t"),
            '\r' => text.push(' '),
            _ => text.push(ch),
        }
    }
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

#[derive(Clone, Copy)]
pub(super) enum SubtitleFindAction {
    Go,
    Previous,
    Next,
}

impl DesktopApp {
    pub(super) fn subtitle_find_action(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(
                self.marker_ui_available(ui.ctx()),
                egui::Button::new("Find captions..."),
            )
            .clicked()
        {
            self.open_subtitle_find(ui.ctx());
            ui.close();
        }
    }

    pub(super) fn open_subtitle_find(&mut self, ctx: &egui::Context) {
        if self.marker_ui_available(ctx) {
            self.dialog = Some(Dialog::SubtitleFind(Box::new(SubtitleFindDraft::new(self))));
        }
    }

    pub(super) fn subtitle_find_dispatch(
        &mut self,
        ctx: &egui::Context,
        draft: &mut SubtitleFindDraft,
        action: SubtitleFindAction,
    ) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) || !draft.sync(self) {
            return;
        }
        if !self.marker_ui_available(ctx) {
            draft.notice = Some(BUSY_NOTICE);
            return;
        }
        if self.subtitle_draft_pending() {
            draft.notice = Some(DRAFT_NOTICE);
            return;
        }
        draft.refresh_results(self);
        let Some(target) = draft.destination(action).cloned() else {
            return;
        };
        // Full snapshot equality establishes exact opening-source cue contents/style;
        // additionally resolve and verify this Match by both IDs and exact timing.
        if !draft.sync(self) {
            return;
        }
        let valid = self
            .studio
            .project
            .subtitle_tracks
            .iter()
            .find(|track| track.id == target.track_id)
            .and_then(|track| track.cues.iter().find(|cue| cue.id == target.cue_id))
            .is_some_and(|cue| cue.start == target.start && cue.end == target.end);
        if !valid {
            draft.invalidate();
            return;
        }
        self.studio
            .select_subtitle(&target.track_id, &target.cue_id);
        self.seek_ui(target.start.0);
        self.subtitles.track = target.track_id.clone();
        self.show_inspector = true;
        self.inspector_tab = InspectorTab::Properties;
        draft.cursor = Some((target.track_id, target.cue_id));
        draft.notice = None;
    }

    pub(super) fn subtitle_find_modal(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut SubtitleFindDraft,
    ) -> bool {
        // This remains independently safe if invoked outside the Dialog renderer.
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            return false;
        }
        let fresh = draft.sync(self);
        let pending = self.subtitle_draft_pending();
        let available = fresh && self.marker_ui_available(ui.ctx()) && !pending;
        if fresh {
            draft.notice = if pending {
                Some(DRAFT_NOTICE)
            } else if !self.marker_ui_available(ui.ctx()) {
                Some(BUSY_NOTICE)
            } else {
                None
            };
        }
        let height = ui.ctx().content_rect().height();
        let mut keep = true;
        egui::ScrollArea::vertical()
            .id_salt("caption-find-outer")
            .max_height((height - 160.0).max(100.0))
            .show(ui, |ui| {
                ui.heading("Find captions");
                ui.add_enabled_ui(fresh, |ui| {
                    ui.label("Query");
                    egui::ScrollArea::vertical()
                        .id_salt("caption-find-query-scroll")
                        .max_height(84.0)
                        .min_scrolled_height(54.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut draft.query)
                                    .id(egui::Id::new("caption-find-query"))
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    ui.checkbox(&mut draft.match_case, "Match case");
                });
                draft.refresh_results(self);
                ui.label(format!("{} matches", draft.results.len()));
                if let Some(error) = &draft.error {
                    ui.colored_label(AMBER, error);
                }
                let mut selected = None;
                egui::ScrollArea::vertical()
                    .id_salt("caption-find-results")
                    .max_height((height - 430.0).clamp(100.0, 280.0))
                    .min_scrolled_height(60.0)
                    .show(ui, |ui| {
                        if draft.results.is_empty() {
                            ui.label("No matches.");
                        }
                        for row in &draft.results {
                            let target = &row.target;
                            let is_selected = draft.cursor.as_ref().is_some_and(|(track, cue)| {
                                *track == target.track_id && *cue == target.cue_id
                            });
                            ui.push_id(
                                ("caption-find-row", &target.track_id, &target.cue_id),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            fresh,
                                            egui::Button::new(&row.label)
                                                .selected(is_selected)
                                                .wrap(),
                                        )
                                        .clicked()
                                    {
                                        selected =
                                            Some((target.track_id.clone(), target.cue_id.clone()));
                                    }
                                },
                            );
                        }
                    });
                if let Some(identity) = selected
                    && draft.sync(self)
                {
                    draft.cursor = Some(identity);
                }
                if let Some(notice) = draft.notice {
                    ui.colored_label(AMBER, notice);
                }
                ui.horizontal_wrapped(|ui| {
                    for (label, action) in [
                        ("Go to caption", SubtitleFindAction::Go),
                        ("Previous match", SubtitleFindAction::Previous),
                        ("Next match", SubtitleFindAction::Next),
                    ] {
                        if ui
                            .add_enabled(
                                available && draft.destination(action).is_some(),
                                egui::Button::new(label),
                            )
                            .clicked()
                        {
                            self.subtitle_find_dispatch(ui.ctx(), draft, action);
                        }
                    }
                });
            });
        // The close action is outside both scroll regions, even for 4096 results.
        ui.separator();
        if ui.button("Done").clicked() {
            keep = false;
        }
        keep
    }
}
