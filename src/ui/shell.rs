use super::{
    AMBER, CHROME, DesktopApp, Dialog, EDGE, MUTED, SURFACE, TEAL, TEXT, actions::Intent,
    dialogs::PathKind, egui,
};
use crate::{studio::AudioStatus, timeline::TrackKind};

const RIPPLE_HINT: &str =
    "Delete selected clips and close the gaps on this track (Delete, X or Shift+Delete)";
const DROP_HINT: &str = "Drop local media to import into Media (outside files are copied); drop one JSON project separately.";
const TOOLS_HINT: &str = "FFmpeg/ffprobe unavailable: editing and project I/O remain available.";

fn rush_brand(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(29.0, 22.0), egui::Sense::hover());
    let point = |x, y| rect.min + egui::vec2(x, y);
    for (x, color) in [(0.0, AMBER), (6.0, TEAL)] {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                point(x, 20.0),
                point(x + 5.0, 2.0),
                point(x + 9.0, 2.0),
                point(x + 4.0, 20.0),
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
    ui.painter().add(egui::Shape::convex_polygon(
        vec![point(17.0, 2.0), point(29.0, 11.0), point(12.0, 20.0)],
        TEAL,
        egui::Stroke::NONE,
    ));
    ui.label(egui::RichText::new("RUSH").size(17.0).strong().color(TEXT));
}
fn tool_group(ui: &mut egui::Ui, tools: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(egui::Stroke::new(1.0_f32, EDGE))
        .corner_radius(7)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = SURFACE;
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
            ui.horizontal(tools);
        });
}
impl DesktopApp {
    pub(super) fn shell(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("editor-top")
            .frame(
                egui::Frame::new()
                    .fill(CHROME)
                    .inner_margin(egui::Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| self.header(ui, ctx));
        egui::TopBottomPanel::bottom("editor-status")
            .frame(
                egui::Frame::new()
                    .fill(CHROME)
                    .inner_margin(egui::Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| self.status_bar(ui, ctx));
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
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::MenuBar::new().ui(ui, |ui| {
            rush_brand(ui);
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
                let available =
                    self.clip_actions_available() && !egui::DragAndDrop::has_any_payload(ctx);
                if ui
                    .add_enabled(
                        available && self.studio.can_cut(),
                        egui::Button::new("Cut    Ctrl+X"),
                    )
                    .clicked()
                {
                    self.cut_selected_clip();
                }
                if ui
                    .add_enabled(
                        available && self.studio.selected.is_some(),
                        egui::Button::new("Copy    Ctrl+C"),
                    )
                    .clicked()
                {
                    self.copy_selected_clip();
                }
                if ui
                    .add_enabled(
                        available && self.studio.can_paste(),
                        egui::Button::new("Paste at playhead    Ctrl+V"),
                    )
                    .clicked()
                {
                    self.paste_clip();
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
                        self.can_ripple_delete(ctx),
                        egui::Button::new("Ripple delete selected    Delete, X or Shift+Delete"),
                    )
                    .clicked()
                {
                    self.studio.delete_selected(true);
                }
                if ui
                    .add_enabled(
                        self.selected_unlocked(),
                        egui::Button::new("Lift selected and leave a gap"),
                    )
                    .clicked()
                {
                    self.studio.delete_selected(false);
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
                if self.studio.dirty {
                    ui.label(egui::RichText::new("Unsaved").small().color(AMBER));
                }
                ui.add(egui::Label::new(egui::RichText::new(name.as_str()).color(TEXT)).truncate())
                    .on_hover_text(name);
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
            ui.spacing_mut().interact_size.y = 24.0;
            ui.spacing_mut().item_spacing.x = 10.0;
            tool_group(ui, |ui| {
                if ui
                    .add_enabled(
                        self.import_enabled(),
                        egui::Button::new(egui::RichText::new("+ Import").strong().color(TEAL)),
                    )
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
            });
            tool_group(ui, |ui| {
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
            });
            tool_group(ui, |ui| {
                if ui
                    .add_enabled(self.selected_unlocked(), egui::Button::new("Split"))
                    .on_hover_text("Split selected media clip at playhead (S)")
                    .clicked()
                {
                    self.studio.split_selected();
                }
                if ui
                    .add_enabled(self.can_ripple_delete(ctx), egui::Button::new("Delete"))
                    .on_hover_text(RIPPLE_HINT)
                    .clicked()
                {
                    self.studio.delete_selected(true);
                }
                if ui.available_width() > 350.0
                    && ui
                        .add_enabled(self.selected_unlocked(), egui::Button::new("Lift"))
                        .on_hover_text("Lift the selected clip and leave a gap")
                        .clicked()
                {
                    self.studio.delete_selected(false);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.tools_available
                            && !self.studio.exporting
                            && self.total() > 0
                            && !self.studio.saving,
                        egui::Button::new(
                            egui::RichText::new("Export…")
                                .strong()
                                .size(14.0)
                                .color(CHROME),
                        )
                        .fill(TEAL)
                        .min_size(egui::vec2(108.0, 30.0))
                        .corner_radius(7),
                    )
                    .clicked()
                {
                    self.open_path_dialog(PathKind::Export, None);
                }
                let p = &self.studio.project.profile;
                if ui.available_width() > 200.0
                    && ui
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
    }
    fn status_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let hovered_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
            let guidance = self.drop_notice.as_deref().or_else(|| {
                hovered_files.then(|| {
                    self.drop_rejection().unwrap_or(if self.tools_available {
                        DROP_HINT
                    } else {
                        "Drop rejected: FFmpeg/ffprobe unavailable for media import."
                    })
                })
            });
            let mut dismiss = false;
            let status = guidance.unwrap_or(&self.studio.status);
            if self.studio.saving {
                ui.spinner();
            } else {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    dot.center(),
                    3.5,
                    if guidance.is_some() { AMBER } else { TEAL },
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(format!("Jobs {}", self.studio.jobs.len()))
                            .selected(self.show_jobs),
                    )
                    .clicked()
                {
                    self.show_jobs = !self.show_jobs;
                }
                if self.studio.exporting
                    && let Some(job) = self.studio.jobs.last()
                    && let Some(encoder) = self.export_ui.job_encoder(job.id)
                {
                    let progress = job.progress.clamp(0.0, 1.0) * 100.0;
                    ui.colored_label(TEAL, format!("{progress:.0}% · {encoder}"))
                        .on_hover_text(super::export_settings::ENCODING_HINT);
                }
                ui.separator();
                let (audio, color) = match self.studio.audio_status() {
                    AudioStatus::Idle => ("Audio checked on playback", MUTED),
                    AudioStatus::Initializing => ("Initializing audio", MUTED),
                    AudioStatus::Active => ("Audio output active", TEAL),
                    AudioStatus::Unavailable => ("Video only · audio unavailable", AMBER),
                };
                ui.label(egui::RichText::new(audio).small().color(color));
                if !self.tools_available {
                    ui.label(egui::RichText::new("FFmpeg/ffprobe unavailable").color(AMBER))
                        .on_hover_text(self.tool_error.as_deref().unwrap_or(TOOLS_HINT));
                }
                ui.separator();
                if self.drop_notice.is_some() && ui.small_button("Dismiss").clicked() {
                    dismiss = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(status).color(if guidance.is_some() {
                                AMBER
                            } else {
                                TEXT
                            }),
                        )
                        .truncate(),
                    )
                    .on_hover_text(status);
                });
            });
            if dismiss {
                self.drop_notice = None;
            }
        });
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
            if !self.studio.jobs.is_empty() {
                ui.small(super::export_settings::ENCODING_HINT);
            }
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.studio.jobs.is_empty() {
                ui.label("No export jobs this session.");
            }
            for job in self.studio.jobs.iter().rev() {
                ui.horizontal(|ui| {
                    ui.label(format!("#{} · {:?}", job.id, job.state));
                    ui.add(
                        egui::ProgressBar::new(job.progress.clamp(0.0, 1.0))
                            .desired_width(120.0)
                            .show_percentage(),
                    );
                    if let Some(encoder) = self.export_ui.job_encoder(job.id) {
                        ui.strong(format!("Video: {encoder}"));
                    }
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
