use super::{AMBER, DesktopApp, Dialog, MUTED, TEAL, actions::Intent, dialogs::PathKind, egui};
use crate::timeline::TrackKind;
impl DesktopApp {
    pub(super) fn shell(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("editor-top").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.label(egui::RichText::new("SHOTCUT / RUST").strong().color(TEAL));
                ui.separator();
                ui.menu_button("File", |ui| {
                    if ui.button("New project    Ctrl+N").clicked() {
                        self.request_intent(Intent::New, ctx);
                        ui.close();
                    }
                    if ui
                        .add_enabled(!self.studio.saving, egui::Button::new("Open…    Ctrl+O"))
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Open, None);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.import_enabled(),
                            egui::Button::new("Import…    Ctrl+I"),
                        )
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Import, None);
                        ui.close();
                    }
                    if ui
                        .add_enabled(!self.studio.saving, egui::Button::new("Save as…    Ctrl+S"))
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Save, None);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.studio.saving && self.total() > 0,
                            egui::Button::new("Export Shotcut XML…"),
                        )
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Mlt, None);
                        ui.close();
                    }
                    self.chapter_export_action(ui);
                    self.missing_search_action(ui);
                    self.missing_search_status(ui);
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.studio.project.assets.is_empty() && !self.studio.saving,
                            egui::Button::new("Workspace folder…"),
                        )
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Base, None);
                        ui.close();
                    }
                    if ui.button("Project profile…").clicked() {
                        self.dialog = Some(Dialog::Profile(self.studio.project.profile.clone()));
                        ui.close();
                    }
                    if ui.button("Close window").clicked() {
                        self.request_intent(Intent::Close, ctx);
                        ui.close();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(
                            self.studio.can_undo() && !self.studio.saving,
                            egui::Button::new("Undo    Ctrl+Z"),
                        )
                        .clicked()
                    {
                        self.studio.undo();
                    }
                    if ui
                        .add_enabled(
                            self.studio.can_redo() && !self.studio.saving,
                            egui::Button::new("Redo    Ctrl+Y"),
                        )
                        .clicked()
                    {
                        self.studio.redo();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(self.selected_unlocked(), egui::Button::new("Cut    Ctrl+X"))
                        .clicked()
                    {
                        self.studio.cut();
                    }
                    if ui
                        .add_enabled(
                            self.studio.selected.is_some(),
                            egui::Button::new("Copy    Ctrl+C"),
                        )
                        .clicked()
                    {
                        self.studio.copy();
                    }
                    if ui
                        .add_enabled(
                            self.studio.can_paste() && !self.studio.saving,
                            egui::Button::new("Paste at playhead    Ctrl+V"),
                        )
                        .clicked()
                    {
                        self.studio.paste();
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.show_bin, "Media bin");
                    ui.checkbox(&mut self.show_inspector, "Inspector");
                    ui.checkbox(&mut self.show_jobs, "Jobs drawer");
                    ui.checkbox(&mut self.analysis.visible, "Analysis - waveform & scopes");
                });
                ui.menu_button("Timeline", |ui| {
                    if ui
                        .add_enabled(
                            self.marker_ui_available(ui.ctx()),
                            egui::Button::new("Manage markers..."),
                        )
                        .clicked()
                    {
                        self.open_markers(ui.ctx());
                        ui.close();
                    }
                    ui.add_enabled_ui(!self.studio.saving, |ui| {
                        if ui.button("Add video track").clicked() {
                            self.studio.add_track(TrackKind::Video);
                        }
                        if ui.button("Add audio track").clicked() {
                            self.studio.add_track(TrackKind::Audio);
                        }
                        if ui
                            .add_enabled(
                                self.marker_ui_available(ui.ctx()),
                                egui::Button::new("Add marker at playhead"),
                            )
                            .clicked()
                        {
                            self.add_marker(ui.ctx());
                        }
                    });
                    if ui
                        .add_enabled(
                            self.selected_unlocked(),
                            egui::Button::new("Split selected    S"),
                        )
                        .clicked()
                    {
                        self.studio.split_selected();
                    }
                    if ui
                        .add_enabled(
                            self.selected_unlocked(),
                            egui::Button::new("Lift selected    Delete"),
                        )
                        .clicked()
                    {
                        self.studio.delete_selected(false);
                    }
                    if ui
                        .add_enabled(
                            self.selected_unlocked() && self.studio.extra_selection().is_none(),
                            egui::Button::new("Ripple delete selected    X or Shift+Delete"),
                        )
                        .clicked()
                    {
                        self.studio.delete_selected(true);
                    }
                });
                ui.menu_button("Subtitles", |ui| self.subtitle_menu(ui));
                if ui.button("Help").clicked() {
                    self.dialog = Some(Dialog::Help);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let name = self
                        .studio
                        .document_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Untitled project".into());
                    ui.label(format!(
                        "{}{}",
                        name,
                        if self.studio.dirty { "  •" } else { "" }
                    ));
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.import_enabled(), egui::Button::new("+ Import"))
                    .clicked()
                {
                    self.open_path_dialog(PathKind::Import, None);
                }
                if ui
                    .add_enabled(!self.studio.saving, egui::Button::new("Save as…"))
                    .clicked()
                {
                    self.open_path_dialog(PathKind::Save, None);
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.studio.can_undo() && !self.studio.saving,
                        egui::Button::new("Undo"),
                    )
                    .clicked()
                {
                    self.studio.undo();
                }
                if ui
                    .add_enabled(
                        self.studio.can_redo() && !self.studio.saving,
                        egui::Button::new("Redo"),
                    )
                    .clicked()
                {
                    self.studio.redo();
                }
                ui.separator();
                if ui
                    .add_enabled(self.selected_unlocked(), egui::Button::new("Split"))
                    .on_hover_text("Split selected media clip at playhead (S)")
                    .clicked()
                {
                    self.studio.split_selected();
                }
                if ui
                    .add_enabled(self.selected_unlocked(), egui::Button::new("Lift"))
                    .on_hover_text("Lift selected clip, preserving the gap (Delete)")
                    .clicked()
                {
                    self.studio.delete_selected(false);
                }
                if ui.available_width() > 350.0
                    && ui
                        .add_enabled(
                            self.selected_unlocked() && self.studio.extra_selection().is_none(),
                            egui::Button::new("Ripple"),
                        )
                        .on_hover_text(
                            "Ripple delete media clip and close its same-track gap (X or Shift+Delete)",
                        )
                        .clicked()
                {
                    self.studio.delete_selected(true);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            self.tools_available
                                && !self.studio.exporting
                                && self.total() > 0
                                && !self.studio.saving,
                            egui::Button::new(egui::RichText::new("Export…").color(TEAL)),
                        )
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Export, None);
                    }
                    let p = &self.studio.project.profile;
                    if ui
                        .small_button(format!(
                            "{} × {} · {:.3} fps",
                            p.width,
                            p.height,
                            p.frame_rate.num as f64 / p.frame_rate.den as f64
                        ))
                        .on_hover_text("Project profile")
                        .clicked()
                    {
                        self.dialog = Some(Dialog::Profile(p.clone()));
                    }
                });
            });
        });
        egui::TopBottomPanel::bottom("editor-status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.studio.saving {
                    ui.spinner();
                }
                let status_reserve = if self.tools_available { 230.0 } else { 380.0 };
                let w = (ui.available_width() - status_reserve).max(120.0);
                let hovered_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
                let guidance = self.drop_notice.as_deref().or_else(|| {
                    hovered_files.then(|| {
                        self.drop_rejection().unwrap_or(if self.tools_available {
                            "Drop local media to import into Media (outside files are copied); drop one JSON project separately."
                        } else {
                            "Drop rejected: FFmpeg/ffprobe unavailable for media import."
                        })
                    })
                });
                let status = guidance.unwrap_or(&self.studio.status);
                ui.add_sized(
                    [w, 18.0],
                    egui::Label::new(egui::RichText::new(status).color(if guidance.is_some() { AMBER } else { MUTED })).truncate(),
                )
                .on_hover_text(status);
                if self.drop_notice.is_some() && ui.small_button("Dismiss").clicked() {
                    self.drop_notice = None;
                }
                if !self.tools_available {
                    ui.label(egui::RichText::new("FFmpeg/ffprobe unavailable").color(AMBER))
                        .on_hover_text(self.tool_error.as_deref().unwrap_or(
                            "FFmpeg/ffprobe unavailable: editing and project I/O remain available.",
                        ));
                }
                let audio = if self.studio.playing {
                    if self.studio.audio_available {
                        "Audio output active"
                    } else {
                        "Video only · no audio device"
                    }
                } else {
                    "Audio checked on playback"
                };
                ui.label(egui::RichText::new(audio).small().color(
                    if self.studio.playing && !self.studio.audio_available {
                        AMBER
                    } else {
                        MUTED
                    },
                ));
                if ui
                    .small_button(format!("Jobs {}", self.studio.jobs.len()))
                    .clicked()
                {
                    self.show_jobs = !self.show_jobs;
                }
            });
        });
        if self.show_jobs {
            egui::TopBottomPanel::bottom("jobs-drawer")
                .resizable(true)
                .default_height(140.0)
                .height_range(80.0..=280.0)
                .show(ctx, |ui| self.jobs(ui));
        }
        egui::TopBottomPanel::bottom("timeline-panel")
            .resizable(true)
            .default_height(258.0)
            .height_range(170.0..=480.0)
            .show(ctx, |ui| self.timeline_ui(ui));
        if self.show_bin {
            egui::SidePanel::left("media-panel")
                .resizable(true)
                .default_width(215.0)
                .width_range(170.0..=360.0)
                .show(ctx, |ui| self.media_bin(ui));
        }
        if self.show_inspector {
            egui::SidePanel::right("inspector-panel")
                .resizable(true)
                .default_width(254.0)
                .width_range(225.0..=380.0)
                .show(ctx, |ui| self.inspector_ui(ui));
        }
        egui::CentralPanel::default().show(ctx, |ui| self.preview_ui(ui));
    }
    fn jobs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Export jobs");
            if self.studio.exporting && ui.button("Cancel active export").clicked() {
                self.studio.cancel_export();
            }
            if ui.small_button("Close").clicked() {
                self.show_jobs = false;
            }
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.studio.jobs.is_empty() {
                ui.label("No export jobs this session.");
            }
            for job in &self.studio.jobs {
                ui.horizontal(|ui| {
                    ui.label(format!("#{} · {:?}", job.id, job.state));
                    ui.add(
                        egui::ProgressBar::new(job.progress.clamp(0.0, 1.0))
                            .desired_width(120.0)
                            .show_percentage(),
                    );
                    ui.add(egui::Label::new(job.destination.display().to_string()).truncate());
                });
                if !job.message.is_empty() {
                    ui.small(&job.message);
                }
                ui.separator();
            }
        });
    }
    pub(super) fn remove_track(&mut self, id: String, ctx: &egui::Context) {
        if self.dialog.is_some()
            || self.pending_save.is_some()
            || self.studio.saving
            || self.timeline.drag.is_some()
            || self.timeline.caption_drag.is_some()
            || self.timeline.caption_capture
            || egui::DragAndDrop::has_any_payload(ctx)
            || self
                .studio
                .project
                .track(&id)
                .is_none_or(|t| t.locked || !t.clips.is_empty())
        {
            return;
        }
        self.cancel_timeline_gestures();
        self.studio.remove_track_with_contents(&id);
    }
}
