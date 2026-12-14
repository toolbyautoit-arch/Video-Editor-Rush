pub(super) mod missing_search;
pub(super) mod named_bins;
pub(super) mod relink;
pub(super) mod source_monitor;
use super::{BinTab, DesktopApp, MUTED, TEAL, dialogs::PathKind, egui};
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
        egui::ScrollArea::vertical()
            .id_salt("source-bin-panel")
            .show(ui, |ui| self.media_bin_contents(ui));
    }
    fn media_bin_contents(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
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
        ui.horizontal(|ui| {
            let visible = self
                .studio
                .project
                .assets
                .iter()
                .filter(|(id, a)| {
                    self.named_bins.includes(&self.studio, id)
                        && a.path
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&self.search.to_lowercase())
                })
                .count();
            ui.small(format!(
                "{visible}/{} source files",
                self.studio.project.assets.len()
            ));
            if ui
                .add_enabled(self.import_enabled(), egui::Button::new("+ Import").small())
                .clicked()
            {
                self.open_path_dialog(PathKind::Import, None);
            }
        });
        ui.separator();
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
        egui::ScrollArea::vertical()
            .id_salt("media-scroll")
            .max_height(90.0)
            .show(ui, |ui| {
                if assets.is_empty() {
                    ui.colored_label(
                        MUTED,
                        if self.search.is_empty() {
                            "No sources in this view. Import media or choose another bin."
                        } else {
                            "No matching media."
                        },
                    );
                }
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
                        .wrap()
                        .sense(egui::Sense::click_and_drag()),
                    );
                    response.dnd_set_drag_payload(AssetDrop(id.clone()));
                    if response.clicked() {
                        self.selected_asset = Some(id.clone());
                    }
                    if response.double_clicked() && self.source_controls_enabled(ui.ctx()) {
                        self.studio.append(id.clone());
                    }
                    response.on_hover_text(format!(
                        "{}\nDouble-click to append; drag to timeline to place.",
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
                    egui::Button::new("+ Add to selected track"),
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
