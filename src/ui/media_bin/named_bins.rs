//! Transient catalog views and guarded drafts; canonical membership lives in Project.
use super::super::{DesktopApp, egui};
use crate::{
    studio::Studio,
    timeline::{Asset, AssetId, MediaBin},
};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::ui) enum BinFilter {
    #[default]
    All,
    Unfiled,
    Named(String),
}
#[derive(Clone, Eq, PartialEq)]
struct Origin {
    stamp: (u64, u64),
    bins: Vec<MediaBin>,
    members: BTreeMap<AssetId, String>,
    selected: Option<(AssetId, Asset)>,
}
impl Origin {
    fn read(studio: &Studio, selected: Option<&AssetId>) -> Self {
        Self {
            stamp: studio.gesture_stamp(),
            bins: studio.project.media_bins.clone(),
            members: studio.project.asset_bins.clone(),
            selected: selected.and_then(|id| {
                studio
                    .project
                    .assets
                    .get(id)
                    .map(|a| (id.clone(), a.clone()))
            }),
        }
    }
}
#[derive(Default)]
pub(in crate::ui) struct NamedBinsState {
    pub(in crate::ui) filter: BinFilter,
    origin: Option<Origin>,
    rename_target: Option<String>,
    create: String,
    rename: String,
    destination: Option<String>,
    notice: String,
    manage: bool,
}
impl NamedBinsState {
    pub(in crate::ui) fn sync(&mut self, studio: &Studio, selected: Option<&AssetId>) {
        let current = Origin::read(studio, selected);
        let changed = self.origin.as_ref() != Some(&current);
        let generation = self
            .origin
            .as_ref()
            .is_some_and(|o| o.stamp.0 != current.stamp.0);
        if generation {
            self.filter = BinFilter::All;
        }
        if matches!(&self.filter, BinFilter::Named(id) if studio.project.media_bin(id).is_none()) {
            self.filter = BinFilter::All;
        }
        let target = match &self.filter {
            BinFilter::Named(id) => Some(id.clone()),
            _ => None,
        };
        if changed {
            if self.origin.is_some() {
                self.notice = "Bins/source changed: drafts reloaded.".into();
            }
            self.create.clear();
            self.destination = current
                .selected
                .as_ref()
                .and_then(|(id, _)| current.members.get(id).cloned());
        }
        if changed || target != self.rename_target {
            self.rename = target
                .as_ref()
                .and_then(|id| studio.project.media_bin(id))
                .map(|b| b.name.clone())
                .unwrap_or_default();
            self.rename_target = target;
        }
        self.origin = Some(current);
    }
    fn fresh(&mut self, studio: &Studio, selected: Option<&AssetId>) -> bool {
        let target = match &self.filter {
            BinFilter::Named(id) => Some(id.clone()),
            _ => None,
        };
        if self.origin.as_ref() == Some(&Origin::read(studio, selected))
            && target == self.rename_target
        {
            true
        } else {
            self.sync(studio, selected);
            self.notice = "Bins/source changed: drafts reloaded.".into();
            false
        }
    }
    pub(in crate::ui) fn includes(&self, studio: &Studio, id: &AssetId) -> bool {
        match &self.filter {
            BinFilter::All => true,
            BinFilter::Unfiled => !studio.project.asset_bins.contains_key(id),
            BinFilter::Named(bin) => studio.project.asset_bins.get(id) == Some(bin),
        }
    }
}
impl DesktopApp {
    pub(super) fn named_bin_controls(&mut self, ui: &mut egui::Ui) {
        let bins = self.studio.project.media_bins.clone();
        let label = match &self.named_bins.filter {
            BinFilter::All => "All",
            BinFilter::Unfiled => "Unfiled",
            BinFilter::Named(id) => self
                .studio
                .project
                .media_bin(id)
                .map(|b| b.name.as_str())
                .unwrap_or("All"),
        }
        .to_owned();
        ui.horizontal(|ui| {
            ui.label("Bin:");
            egui::ComboBox::from_id_salt("named-bin-filter")
                .selected_text(label)
                .width(65.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.named_bins.filter, BinFilter::All, "All");
                    ui.selectable_value(&mut self.named_bins.filter, BinFilter::Unfiled, "Unfiled");
                    for bin in &bins {
                        ui.push_id(("named", &bin.id), |ui| {
                            ui.selectable_value(
                                &mut self.named_bins.filter,
                                BinFilter::Named(bin.id.clone()),
                                &bin.name,
                            );
                        });
                    }
                });
            ui.toggle_value(&mut self.named_bins.manage, "Manage bins");
        });
        self.named_bins
            .sync(&self.studio, self.selected_asset.as_ref());
        if !self.named_bins.manage {
            if !self.named_bins.notice.is_empty() {
                ui.small(&self.named_bins.notice);
            }
            return;
        }
        let enabled = self.source_controls_enabled(ui.ctx());
        ui.add_enabled(
            enabled,
            egui::TextEdit::singleline(&mut self.named_bins.create)
                .hint_text("New bin name")
                .desired_width(f32::INFINITY),
        );
        if ui
            .add_enabled(enabled, egui::Button::new("Create bin"))
            .clicked()
            && self.source_controls_enabled(ui.ctx())
            && self
                .named_bins
                .fresh(&self.studio, self.selected_asset.as_ref())
        {
            let name = self.named_bins.create.clone();
            if let Some(id) = self.studio.create_media_bin(name) {
                self.named_bins.filter = BinFilter::Named(id);
            }
            self.named_bins
                .sync(&self.studio, self.selected_asset.as_ref());
        }
        if let BinFilter::Named(id) = self.named_bins.filter.clone() {
            ui.horizontal(|ui| {
                ui.label("Bin name");
                ui.add_enabled(
                    enabled,
                    egui::TextEdit::singleline(&mut self.named_bins.rename).desired_width(130.0),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(enabled, egui::Button::new("Rename bin"))
                    .clicked()
                    && self.source_controls_enabled(ui.ctx())
                    && self
                        .named_bins
                        .fresh(&self.studio, self.selected_asset.as_ref())
                {
                    self.studio
                        .rename_media_bin(id.clone(), self.named_bins.rename.clone());
                    self.named_bins
                        .sync(&self.studio, self.selected_asset.as_ref());
                }
                if ui
                    .add_enabled(enabled, egui::Button::new("Unfile sources"))
                    .clicked()
                    && self.source_controls_enabled(ui.ctx())
                    && self
                        .named_bins
                        .fresh(&self.studio, self.selected_asset.as_ref())
                {
                    self.studio.remove_media_bin(id.clone());
                    if self.studio.project.media_bin(&id).is_none() {
                        self.named_bins.filter = BinFilter::All;
                        self.named_bins
                            .sync(&self.studio, self.selected_asset.as_ref());
                        self.named_bins.notice =
                            "Bin removed; sources are Unfiled. Clips/media are not deleted.".into();
                    }
                }
            });
            ui.small("Unfile sources keeps all clips and media files.");
        }
        if !self.named_bins.notice.is_empty() {
            ui.small(&self.named_bins.notice);
        }
    }
    pub(super) fn source_bin_move(&mut self, ui: &mut egui::Ui) {
        self.named_bins
            .sync(&self.studio, self.selected_asset.as_ref());
        let bins = self.studio.project.media_bins.clone();
        let enabled = self.source_controls_enabled(ui.ctx());
        let label = self
            .named_bins
            .destination
            .as_ref()
            .and_then(|id| self.studio.project.media_bin(id))
            .map(|b| b.name.as_str())
            .unwrap_or("Unfiled")
            .to_owned();
        let mut apply = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Move to");
            ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt("source-bin-destination")
                    .selected_text(label)
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.named_bins.destination, None, "Unfiled");
                        for bin in bins {
                            ui.push_id(("destination", &bin.id), |ui| {
                                ui.selectable_value(
                                    &mut self.named_bins.destination,
                                    Some(bin.id.clone()),
                                    &bin.name,
                                );
                            });
                        }
                    });
                apply = ui.button("Apply").clicked();
            });
        });
        if apply
            && self.source_controls_enabled(ui.ctx())
            && self
                .named_bins
                .fresh(&self.studio, self.selected_asset.as_ref())
            && let Some(id) = self
                .selected_asset
                .clone()
                .filter(|id| self.studio.project.assets.contains_key(id))
        {
            self.studio
                .set_asset_bin(id, self.named_bins.destination.clone());
            self.named_bins
                .sync(&self.studio, self.selected_asset.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_time_fresh_rejects_snapshot_history_and_asset_identity_changes() {
        let mut app = crate::ui::tests::populated();
        let asset = AssetId::new("source-1").unwrap();
        let bin = app.studio.create_media_bin("News".into()).unwrap();
        let mut state = NamedBinsState {
            filter: BinFilter::Named(bin.clone()),
            ..Default::default()
        };
        state.sync(&app.studio, Some(&asset));
        state.rename = "stale rename".into();
        app.studio.project.media_bins[0].name = "External".into();
        assert!(!state.fresh(&app.studio, Some(&asset)));
        assert_eq!(state.rename, "External");
        assert!(state.fresh(&app.studio, Some(&asset)));

        state.create = "stale create".into();
        app.studio.edit(crate::timeline::Edit::SetNotes {
            notes: "ABA".into(),
        });
        app.studio.undo();
        assert!(!state.fresh(&app.studio, Some(&asset)));
        assert!(state.create.is_empty());

        state.destination = Some(bin);
        app.studio.project.assets.get_mut(&asset).unwrap().path = "replacement.mp4".into();
        assert!(!state.fresh(&app.studio, Some(&asset)));
        assert_eq!(state.destination, None);
    }
}
