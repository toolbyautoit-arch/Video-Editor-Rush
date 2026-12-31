pub(super) mod art;
use art::{PANEL, TEAL};
pub(super) mod missing_search;
pub(super) mod named_bins;
pub(super) mod relink;
pub(super) mod source_monitor;
use super::{BinTab, DesktopApp, Dialog, MUTED, dialogs::PathKind, egui};
use crate::timeline::AssetId;
#[derive(Clone)]
pub(super) struct AssetDrop(pub AssetId);
impl DesktopApp {
    fn source_controls_enabled(&self, ctx: &egui::Context) -> bool {
        !self.studio.saving
            && self.dialog.is_none()
            && self.pending_save.is_none()
            && !egui::DragAndDrop::has_payload_of_type::<AssetDrop>(ctx)
    }
    pub(super) fn media_bin(&mut self, ui: &mut egui::Ui) {
        ui.painter()
            .rect_filled(ui.available_rect_before_wrap(), 5, PANEL);
        egui::ScrollArea::vertical()
            .id_salt("source-bin-panel")
            .show(ui, |ui| self.media_bin_contents(ui));
    }
    fn media_bin_contents(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
            art::folder(ui.painter(), r.center(), 0.43);
            ui.visuals_mut().selection.bg_fill = egui::Color32::from_rgb(34, 79, 81);
            ui.selectable_value(&mut self.bin_tab, BinTab::Media, "Media");
            ui.selectable_value(&mut self.bin_tab, BinTab::History, "History");
        });
        ui.separator();
        if self.bin_tab == BinTab::History {
            ui.strong("Document history");
            ui.label("Undo and redo preserve complete validated project edits.");
            if ui
                .add_enabled(
                    self.studio.can_undo() && !self.studio.saving,
                    egui::Button::new("Undo last edit"),
                )
                .clicked()
            {
                self.studio.undo();
            }
            if ui
                .add_enabled(
                    self.studio.can_redo() && !self.studio.saving,
                    egui::Button::new("Redo last edit"),
                )
                .clicked()
            {
                self.studio.redo();
            }
            ui.small(if self.studio.dirty {
                "Unsaved changes"
            } else {
                "No unsaved changes"
            });
            ui.small("Moving or trimming a clip commits once on release. New edits clear the redo branch.");
            return;
        }
        self.named_bin_controls(ui);
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Search media...")
                .desired_width(f32::INFINITY),
        );
        let needle = self.search.to_lowercase();
        let assets: Vec<_> = self
            .studio
            .project
            .assets
            .iter()
            .filter(|(id, a)| {
                self.named_bins.includes(&self.studio, id)
                    && a.path.to_string_lossy().to_lowercase().contains(&needle)
            })
            .map(|(id, a)| (id.clone(), a.clone()))
            .collect();
        let empty = self.studio.project.assets.is_empty();
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{}/{} source files",
                    assets.len(),
                    self.studio.project.assets.len()
                ))
                .small()
                .color(MUTED),
            );
            if !empty {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(self.import_enabled(), art::primary("+ Import"))
                        .clicked()
                    {
                        self.open_path_dialog(PathKind::Import, None);
                    }
                });
            }
        });
        ui.separator();
        if assets.is_empty() {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(19, 22, 29))
                .corner_radius(6)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if empty {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(52., 46.), egui::Sense::hover());
                            art::folder(ui.painter(), r.center(), 1.);
                            ui.strong("Start your library");
                            ui.small("Video, images and audio");
                            ui.add_space(5.);
                            if self.tools_available {
                                if ui
                                    .add_enabled(self.import_enabled(), art::primary("+ Import"))
                                    .clicked()
                                {
                                    self.open_path_dialog(PathKind::Import, None);
                                }
                            } else if ui
                                .button("Open Help")
                                .on_hover_text("FFmpeg tools unavailable")
                                .clicked()
                            {
                                self.dialog = Some(Dialog::Help);
                            }
                        } else {
                            ui.colored_label(
                                MUTED,
                                if self.search.is_empty() {
                                    "No sources in this view. Import media or choose another bin."
                                } else {
                                    "No matching media."
                                },
                            );
                            if ui.button("Show all media").clicked() {
                                self.search.clear();
                                self.named_bins.filter = named_bins::BinFilter::All;
                            }
                        }
                    });
                });
            if empty {
                return;
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("media-scroll")
            .max_height(if self.selected_asset.is_some() {
                90.
            } else {
                (ui.available_height() - 54.).max(90.)
            })
            .show(ui, |ui| {
                for (id, asset) in assets {
                    let name = asset
                        .path
                        .file_name()
                        .unwrap_or(asset.path.as_os_str())
                        .to_string_lossy();
                    let response = ui.add(
                        egui::Button::selectable(
                            self.selected_asset.as_ref() == Some(&id),
                            format!(
                                "{}  {}",
                                if asset.still_image {
                                    "IMG"
                                } else if asset.video.is_some() {
                                    "VID"
                                } else {
                                    "AUD"
                                },
                                name
                            ),
                        )
                        .min_size(egui::vec2(ui.available_width(), 22.))
                        .truncate()
                        .sense(egui::Sense::click_and_drag()),
                    );
                    response.dnd_set_drag_payload(AssetDrop(id.clone()));
                    if response.clicked() {
                        self.selected_asset = Some(id.clone());
                    }
                    if response.double_clicked() && self.source_controls_enabled(ui.ctx()) {
                        self.studio.append(id.clone());
                    }
                    let audio_hint = if asset.video.is_some() && asset.audio.is_some() {
                        "\nDrag to an audio track to use just the sound."
                    } else {
                        ""
                    };
                    response.on_hover_text(format!(
                        "{}\nDouble-click to append or drag to the timeline.{audio_hint}",
                        asset.path.display()
                    ));
                    let seconds = asset.duration.0 as f64 * asset.duration_rate.den as f64
                        / asset.duration_rate.num as f64;
                    ui.label(
                        egui::RichText::new(format!(
                            "{seconds:.2} s / {}",
                            if asset.audio.is_some() {
                                "audio"
                            } else {
                                "no audio"
                            }
                        ))
                        .small()
                        .color(MUTED),
                    );
                }
            });
        ui.separator();
        if let Some((id, asset)) = self.selected_asset.as_ref().and_then(|id| {
            self.studio
                .project
                .assets
                .get(id)
                .map(|a| (id.clone(), a.clone()))
        }) {
            if !self.named_bins.includes(&self.studio, &id)
                || !asset
                    .path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
            {
                let name = asset
                    .path
                    .file_name()
                    .unwrap_or(asset.path.as_os_str())
                    .to_string_lossy();
                ui.label(format!(
                    "Selected source is hidden by the current bin/search filter: {name}"
                ));
            }
            self.source_bin_move(ui);
            let enabled = self.source_controls_enabled(ui.ctx());
            self.source_monitor.show(ui, &mut self.studio, &id, enabled);
            if ui
                .add_enabled(
                    self.source_controls_enabled(ui.ctx()),
                    art::primary("+ Add to selected track"),
                )
                .clicked()
            {
                self.studio.append(id.clone());
            }
            ui.collapsing("Source metadata", |ui| {
                ui.label(egui::RichText::new("SOURCE DETAILS").small().color(TEAL));
                if let Some(v) = &asset.video {
                    ui.small(format!(
                        "{} x {} / {}/{} fps",
                        v.width, v.height, v.frame_rate.num, v.frame_rate.den
                    ));
                }
                if let Some(a) = &asset.audio {
                    ui.small(format!(
                        "{} / {} Hz / {} ch",
                        a.codec, a.sample_rate, a.channels
                    ));
                }
                ui.add(egui::Label::new(asset.path.display().to_string()).wrap())
                    .on_hover_text(asset.path.display().to_string());
                self.reconnect_action(ui, &id);
            });
        } else {
            ui.small(
                "Select a source for its still image and range.\nChoose a track before appending.",
            );
        }
    }
}
