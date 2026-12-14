//! One-phase explicit consent pinned to the whole document, never the filtered bin.
use super::super::{AMBER, DesktopApp, Dialog, dialogs::generated_path_text, egui};
use crate::timeline::Project;
use std::path::PathBuf;

pub(in crate::ui) struct MissingSearchDraft {
    stamp: (u64, u64),
    base: PathBuf,
    project: Project,
    document_path: Option<PathBuf>,
    pub(in crate::ui) root: String,
}
impl MissingSearchDraft {
    fn fresh(&self, app: &DesktopApp) -> bool {
        self.stamp == app.studio.gesture_stamp()
            && self.base == app.studio.base_dir
            && self.project == app.studio.project
            && self.document_path == app.studio.document_path
    }
    fn valid_root(&self) -> bool {
        // Preserve every typed byte. The worker owns filesystem and safety checks.
        !self.root.is_empty() && PathBuf::from(self.root.as_str()).is_absolute()
    }
}
impl DesktopApp {
    fn missing_search_operational(&self, ctx: &egui::Context) -> bool {
        self.tools_available
            && !self.studio.saving
            && !self.studio.exporting
            && !self.studio.relinking()
            && self.pending_save.is_none()
            && !egui::DragAndDrop::has_payload_of_type::<super::AssetDrop>(ctx)
    }
    fn missing_search_open_enabled(&self, ctx: &egui::Context) -> bool {
        self.missing_search_operational(ctx) && self.dialog.is_none()
    }
    pub(in crate::ui) fn missing_search_action(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(
                self.missing_search_open_enabled(ui.ctx()),
                egui::Button::new("Search missing media...").small(),
            )
            .clicked()
            && self.missing_search_open_enabled(ui.ctx())
        {
            self.cancel_timeline_gestures();
            self.dialog = Some(Dialog::MissingSearch(Box::new(MissingSearchDraft {
                stamp: self.studio.gesture_stamp(),
                base: self.studio.base_dir.clone(),
                project: self.studio.project.clone(),
                document_path: self.studio.document_path.clone(),
                root: generated_path_text(&self.studio.base_dir),
            })));
            ui.close();
        }
    }
    // File-menu status stays reachable even when the media bin is hidden or filtered.
    pub(in crate::ui) fn missing_search_status(&mut self, ui: &mut egui::Ui) {
        if self.studio.missing_searching() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.small("Searching missing media...");
            });
            if ui.small_button("Cancel media search").clicked() {
                self.studio.cancel_missing_search();
            }
        } else if let Some(report) = self.studio.missing_search_report() {
            ui.add(
                egui::Label::new(format!(
                    "{} reconnected / {} ambiguous / {} not found / {} incompatible / {} links skipped",
                    report.matched,
                    report.ambiguous,
                    report.not_found,
                    report.incompatible,
                    report.skipped_links
                ))
                .wrap(),
            );
        }
    }
    // dialogs() takes the current modal before rendering. Opening and submitting
    // therefore intentionally have separate predicates. An actual other modal still
    // in self.dialog must block the final dispatch as well as disabled styling.
    pub(in crate::ui) fn missing_search_modal(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut MissingSearchDraft,
    ) -> bool {
        ui.heading("Search missing media");
        ui.label("Search folder");
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.root)
                .id(egui::Id::new("missing-search-root"))
                .desired_width(f32::INFINITY),
        );
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        ui.small("Recursive search inside this workspace; only unique same-name, exact-metadata candidates are reconnected. Filename and metadata are not content identity.");
        ui.colored_label(
            AMBER,
            "All accepted source paths change as one undoable edit. Media files are not changed.",
        );
        let fresh = draft.fresh(self);
        if !fresh {
            self.studio.status = "Document/workspace changed. Reopen Search missing media.".into();
            ui.colored_label(AMBER, &self.studio.status);
        }
        if !draft.valid_root() {
            ui.colored_label(AMBER, "An absolute search folder is required.");
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(
                    fresh
                        && draft.valid_root()
                        && self.missing_search_operational(ui.ctx())
                        && self.dialog.is_none(),
                    egui::Button::new("Search and reconnect"),
                )
                .clicked()
                && draft.fresh(self)
                && draft.valid_root()
                && self.missing_search_operational(ui.ctx())
                && self.dialog.is_none()
            {
                self.studio
                    .relink_missing(PathBuf::from(draft.root.as_str()));
                keep = false;
            }
        });
        keep
    }
}
