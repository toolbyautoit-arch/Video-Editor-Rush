//! A transient path draft pinned to the selected canonical source, not a source catalog.
use super::super::{AMBER, DesktopApp, Dialog, dialogs::generated_path_text, egui};
use crate::timeline::{Asset, AssetId, Profile, SourceRange};
use std::path::PathBuf;

pub(in crate::ui) struct RelinkDraft {
    stamp: (u64, u64),
    base: PathBuf,
    profile: Profile,
    id: AssetId,
    asset: Asset,
    range: SourceRange,
    selected: Option<AssetId>,
    pub(in crate::ui) path: String,
}
impl RelinkDraft {
    fn fresh(&self, app: &DesktopApp) -> bool {
        self.stamp == app.studio.gesture_stamp()
            && self.base == app.studio.base_dir
            && self.profile == app.studio.project.profile
            && self.selected == app.selected_asset
            && app.studio.project.assets.get(&self.id) == Some(&self.asset)
            && app.studio.project.source_range(&self.id).ok().as_ref() == Some(&self.range)
    }
}
impl DesktopApp {
    fn relink_operational(&self, ctx: &egui::Context) -> bool {
        self.tools_available
            && !self.studio.saving
            && !self.studio.exporting
            && !self.studio.relinking()
            && self.pending_save.is_none()
            && !egui::DragAndDrop::has_payload_of_type::<super::AssetDrop>(ctx)
    }
    fn relink_open_enabled(&self, ctx: &egui::Context, id: &AssetId) -> bool {
        self.relink_operational(ctx)
            && self.dialog.is_none()
            && self.selected_asset.as_ref() == Some(id)
            && self.studio.project.assets.contains_key(id)
    }
    pub(in crate::ui) fn reconnect_action(&mut self, ui: &mut egui::Ui, id: &AssetId) {
        if ui
            .add_enabled(
                self.relink_open_enabled(ui.ctx(), id),
                egui::Button::new("Reconnect source...").small(),
            )
            .clicked()
        {
            self.open_relink(ui.ctx(), id);
        }
    }
    fn open_relink(&mut self, ctx: &egui::Context, id: &AssetId) {
        if !self.relink_open_enabled(ctx, id) {
            return;
        }
        self.cancel_timeline_gestures();
        let Some(asset) = self.studio.project.assets.get(id).cloned() else {
            return;
        };
        let Ok(range) = self.studio.project.source_range(id) else {
            return;
        };
        self.dialog = Some(Dialog::Relink(Box::new(RelinkDraft {
            stamp: self.studio.gesture_stamp(),
            base: self.studio.base_dir.clone(),
            profile: self.studio.project.profile.clone(),
            id: id.clone(),
            path: generated_path_text(&self.studio.base_dir.join(&asset.path)),
            asset,
            range,
            selected: self.selected_asset.clone(),
        })));
    }
    // dialogs() has taken the current modal. Submission is deliberately not the
    // opening predicate: it checks operations and the captured provenance.
    pub(in crate::ui) fn relink_modal(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut RelinkDraft,
    ) -> bool {
        ui.heading("Reconnect source");
        ui.label("Current source");
        ui.add(egui::Label::new(draft.asset.path.display().to_string()).wrap());
        ui.label("Replacement file");
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.path)
                .id(egui::Id::new("relink-path"))
                .desired_width(f32::INFINITY),
        );
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        ui.small(
            "Choose an existing file inside the workspace folder. Probing runs in the background.",
        );
        ui.colored_label(AMBER, "All clips using this source will use the replacement. Clip timing and source ranges are preserved. Media files are not changed.");
        let fresh = draft.fresh(self);
        if !fresh {
            self.studio.status = "Source/document changed. Reopen Reconnect source.".into();
            ui.colored_label(AMBER, &self.studio.status);
        }
        let valid = !draft.path.is_empty() && PathBuf::from(&draft.path).is_absolute();
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(
                    fresh && valid && self.relink_operational(ui.ctx()) && self.dialog.is_none(),
                    egui::Button::new("Reconnect"),
                )
                .clicked()
                && draft.fresh(self)
                && self.relink_operational(ui.ctx())
                && self.dialog.is_none()
                && !draft.path.is_empty()
                && PathBuf::from(&draft.path).is_absolute()
            {
                self.studio
                    .relink(draft.id.clone(), PathBuf::from(draft.path.as_str()));
                keep = false;
            }
        });
        keep
    }
}
