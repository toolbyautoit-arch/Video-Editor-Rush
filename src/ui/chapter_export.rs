//! Explicit point-marker chapter sidecar admission; all I/O remains in Studio.
use super::{
    AMBER, DesktopApp, Dialog, dialogs::generated_path_text, egui, markers::SourceSnapshot,
};
use crate::chapter_io::ChapterFormat;
use std::path::PathBuf;

pub(super) struct ChapterExportDraft {
    source: SourceSnapshot,
    path: String,
    format: ChapterFormat,
    // Keep generated candidates anchored to the opening document even if stale.
    generated_base: PathBuf,
    generated_path: String,
    path_edited: bool,
}
impl ChapterExportDraft {
    fn path(&self) -> Option<PathBuf> {
        let path = PathBuf::from(self.path.as_str());
        (!self.path.is_empty() && path.is_absolute()).then_some(path)
    }

    fn update_generated_path(&mut self) {
        let candidate = generated_path_text(
            &self
                .generated_base
                .join(format!("chapters.{}", self.format.extension())),
        );
        if !self.path_edited && self.path == self.generated_path {
            self.path.clone_from(&candidate);
        }
        self.generated_path = candidate;
    }
}
impl DesktopApp {
    fn chapter_export_available(&self, ctx: &egui::Context) -> bool {
        self.studio.can_export_chapters() && self.marker_ui_available(ctx)
    }
    pub(super) fn open_chapter_export(&mut self, ctx: &egui::Context) {
        if self.chapter_export_available(ctx) {
            let format = ChapterFormat::Ffmetadata;
            let generated_base = self.studio.base_dir.clone();
            let generated_path = generated_path_text(
                &generated_base.join(format!("chapters.{}", format.extension())),
            );
            self.dialog = Some(Dialog::ChapterExport(Box::new(ChapterExportDraft {
                source: SourceSnapshot::new(self),
                path: generated_path.clone(),
                format,
                generated_base,
                generated_path,
                path_edited: false,
            })));
        }
    }
    pub(super) fn chapter_export_action(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(
                self.chapter_export_available(ui.ctx()),
                egui::Button::new("Export marker chapters..."),
            )
            .clicked()
        {
            self.open_chapter_export(ui.ctx());
            ui.close();
        }
    }
    pub(super) fn submit_chapter_export(
        &mut self,
        ctx: &egui::Context,
        draft: &ChapterExportDraft,
    ) -> bool {
        // Detached callbacks must also respect same-batch dismissal before work.
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            return false;
        }
        if !draft.source.fresh(self) {
            self.studio.status = "Project/document changed. Reopen Export marker chapters.".into();
            return false;
        }
        if !self.chapter_export_available(ctx) {
            return false;
        }
        let Some(path) = draft.path() else {
            return false;
        };
        self.studio.export_chapters_as(path, draft.format);
        self.studio.chapters_exporting()
    }
    pub(super) fn chapter_export_modal(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut ChapterExportDraft,
    ) -> bool {
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            return false;
        }
        ui.heading("Export marker chapters");
        ui.label("Export all point markers as a UTF-8 chapter sidecar. This does not embed chapters in media or export video.");
        let previous_format = draft.format;
        ui.radio_value(
            &mut draft.format,
            ChapterFormat::Ffmetadata,
            "FFmetadata (.ffmetadata)",
        );
        ui.radio_value(
            &mut draft.format,
            ChapterFormat::YoutubeText,
            "YouTube chapter text (.txt)",
        );
        if draft.format != previous_format {
            draft.update_generated_path();
        }
        ui.label("Full path");
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.path)
                .id(egui::Id::new("chapter-export-path"))
                .desired_width(f32::INFINITY),
        );
        // A real edit is intent, even empty or retyped to the generated spelling.
        if response.changed() {
            draft.path_edited = true;
        }
        ui.small("Type an absolute new-file path, without quotes. Typed spelling is passed exactly; writing and validation run in the background. FFmpeg is not required.");
        ui.colored_label(AMBER, "Existing files are never overwritten. Export requires distinct in-range point markers and representable chapter titles.");
        if draft.format == ChapterFormat::YoutubeText {
            ui.small("Text requires at least 3 markers, first at frame 0. Emitted starts must be at least 10 seconds apart; every true chapter interval, including the last, must also be at least 10 seconds.");
            ui.small("Start times are floored to whole seconds (less than 1 second early). Complete output is limited to 5000 UTF-8 bytes, including timestamps, spaces and final LF. All markers are exported or the whole request is rejected.");
            ui.small("No upload is performed. Local export does not guarantee YouTube saved-description or player acceptance.");
        }
        let fresh = draft.source.fresh(self);
        if !fresh {
            ui.colored_label(
                AMBER,
                "Project/document changed. Cancel and reopen Export marker chapters.",
            );
        }
        if draft.path().is_none() {
            ui.colored_label(AMBER, "A nonempty absolute path is required.");
        }
        if !self.chapter_export_available(ui.ctx()) {
            ui.colored_label(
                AMBER,
                "Finish the current operation or input gesture first.",
            );
        }
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(
                    fresh && draft.path().is_some() && self.chapter_export_available(ui.ctx()),
                    egui::Button::new("Export chapter sidecar"),
                )
                .clicked()
                && self.submit_chapter_export(ui.ctx(), draft)
            {
                keep = false;
            }
        });
        keep
    }
}
