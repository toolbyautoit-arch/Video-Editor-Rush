//! Point-marker drafts belong to the editor modal, never the canonical timeline.
use super::{AMBER, DesktopApp, Dialog, egui, media_bin::AssetDrop};
use crate::timeline::{self, Edit, Frame, Marker, Project};
use std::{collections::BTreeSet, path::PathBuf};

pub(super) struct SourceSnapshot {
    project: Project,
    base: PathBuf,
    document: Option<PathBuf>,
    stamp: (u64, u64),
}
impl SourceSnapshot {
    pub(super) fn new(app: &DesktopApp) -> Self {
        Self {
            project: app.studio.project.clone(),
            base: app.studio.base_dir.clone(),
            document: app.studio.document_path.clone(),
            stamp: app.studio.gesture_stamp(),
        }
    }
    pub(super) fn fresh(&self, app: &DesktopApp) -> bool {
        self.project == app.studio.project
            && self.base == app.studio.base_dir
            && self.document == app.studio.document_path
            && self.stamp == app.studio.gesture_stamp()
    }
}
pub(super) struct MarkerDraft {
    source: SourceSnapshot,
    selected: Option<(usize, Marker)>,
    label: String,
    frame: String,
    notice: String,
}
impl MarkerDraft {
    fn new(app: &DesktopApp) -> Self {
        Self {
            source: SourceSnapshot::new(app),
            selected: None,
            label: String::new(),
            frame: String::new(),
            notice: String::new(),
        }
    }
    // A stale triggering action is consumed, not retried against the refreshed list.
    fn sync(&mut self, app: &DesktopApp) -> bool {
        if self.source.fresh(app)
            && self
                .selected
                .as_ref()
                .is_none_or(|(i, m)| app.studio.project.markers.get(*i) == Some(m))
        {
            return true;
        }
        *self = Self::new(app);
        self.notice =
            "Project/document changed. Selection and drafts cleared; select a marker again.".into();
        false
    }
    fn select(&mut self, index: usize) {
        if let Some(marker) = self.source.project.markers.get(index) {
            self.selected = Some((index, marker.clone()));
            self.label = marker.label.clone();
            self.frame = marker.at.0.to_string();
        }
    }
    fn replacement(&self) -> Option<Marker> {
        if self.frame.is_empty() || !self.frame.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let at = self.frame.parse::<i64>().ok()?;
        Some(Marker {
            at: Frame(at),
            label: self.label.clone(),
        })
    }
    fn update(&self) -> Result<Edit, &'static str> {
        let (index, original) = self.selected.as_ref().ok_or("Select a marker first.")?;
        let replacement = self
            .replacement()
            .ok_or("Frame must be a nonnegative i64 decimal integer.")?;
        if &replacement == original {
            return Err("No changes to apply.");
        }
        let edit = Edit::UpdateMarker {
            index: *index,
            replacement,
        };
        timeline::apply(&self.source.project, edit.clone()).map_err(
            |_| "Marker/project validation failed (labels allow at most 1024 characters).",
        )?;
        Ok(edit)
    }
}
#[derive(Clone, Copy)]
pub(super) enum MarkerAction {
    Apply,
    Remove,
    Go,
    Add,
    Previous,
    Next,
}
impl DesktopApp {
    // The detached dialog is not an owner; any actual occupied dialog is.
    pub(super) fn marker_ui_available(&self, ctx: &egui::Context) -> bool {
        !self.studio.saving
            && !self.studio.relinking()
            && self.pending_save.is_none()
            && self.dialog.is_none()
            && !egui::DragAndDrop::has_payload_of_type::<AssetDrop>(ctx)
            && self.timeline.drag.is_none()
            && self.timeline.caption_drag.is_none()
            && !self.timeline.caption_capture
    }
    pub(super) fn open_markers(&mut self, ctx: &egui::Context) {
        if self.marker_ui_available(ctx) {
            self.dialog = Some(Dialog::Markers(Box::new(MarkerDraft::new(self))));
        }
    }
    fn marker_positions(&self) -> BTreeSet<i64> {
        let duration = self.total();
        self.studio
            .project
            .markers
            .iter()
            .map(|m| m.at.0)
            .filter(|&at| at >= 0 && at < duration)
            .collect()
    }
    fn marker_destination(&self, draft: &MarkerDraft, action: MarkerAction) -> Option<i64> {
        match action {
            MarkerAction::Go => draft
                .selected
                .as_ref()
                .map(|(_, m)| m.at.0)
                .filter(|&at| at >= 0 && at < self.total()),
            MarkerAction::Previous => self
                .marker_positions()
                .range(..self.studio.playhead)
                .next_back()
                .copied(),
            MarkerAction::Next => self
                .marker_positions()
                .range((
                    std::ops::Bound::Excluded(self.studio.playhead),
                    std::ops::Bound::Unbounded,
                ))
                .next()
                .copied(),
            _ => None,
        }
    }
    pub(super) fn marker_dispatch(
        &mut self,
        ctx: &egui::Context,
        draft: &mut MarkerDraft,
        action: MarkerAction,
    ) {
        if !draft.sync(self) {
            return;
        }
        if !self.marker_ui_available(ctx) {
            draft.notice = "Finish the other operation or input gesture first.".into();
            return;
        }
        if matches!(
            action,
            MarkerAction::Go | MarkerAction::Previous | MarkerAction::Next
        ) {
            if let Some(at) = self.marker_destination(draft, action) {
                self.seek_ui(at);
            }
            return;
        }
        let (edit, select) = match action {
            MarkerAction::Apply => {
                let Ok(edit) = draft.update() else {
                    return;
                };
                (edit, draft.selected.as_ref().map(|(i, _)| *i))
            }
            MarkerAction::Remove => {
                let Some((index, _)) = &draft.selected else {
                    return;
                };
                (Edit::RemoveMarker { index: *index }, None)
            }
            MarkerAction::Add => (
                Edit::AddMarker {
                    marker: Marker {
                        at: Frame(self.studio.playhead),
                        label: format!("Marker {}", self.studio.project.markers.len() + 1),
                    },
                },
                Some(self.studio.project.markers.len()),
            ),
            _ => return,
        };
        let Ok(expected) = timeline::apply(&self.studio.project, edit.clone()) else {
            draft.notice = "Marker/project validation failed.".into();
            return;
        };
        if expected == self.studio.project {
            return;
        }
        self.studio.edit(edit);
        if self.studio.project == expected {
            *draft = MarkerDraft::new(self);
            if let Some(index) = select {
                draft.select(index);
            }
        }
    }
    pub(super) fn markers_modal(&mut self, ui: &mut egui::Ui, draft: &mut MarkerDraft) -> bool {
        let fresh = draft.sync(self);
        let available = fresh && self.marker_ui_available(ui.ctx());
        let height = (ui.ctx().content_rect().height() - 100.0).max(180.0);
        let mut keep = true;
        egui::ScrollArea::vertical().id_salt("marker-modal-outer").max_height(height - 45.0).show(ui, |ui| {
            ui.heading("Markers");
            ui.small("Point markers · original vector indices; drafts do not edit the timeline.");
            let mut rows: Vec<_> = draft.source.project.markers.iter().enumerate().map(|(i,m)| (m.at.0,i,m.label.clone())).collect();
            rows.sort_by_key(|(at,i,_)| (*at,*i));
            egui::ScrollArea::vertical().id_salt("marker-rows").max_height((height-340.0).clamp(80.0,280.0)).min_scrolled_height(60.0).show(ui, |ui| {
                if rows.is_empty() { ui.label("No markers yet."); }
                for (at,index,label) in rows {
                    if ui.selectable_label(draft.selected.as_ref().is_some_and(|(i,_)| *i==index),format!("#{index} | {at} f | {label}")).clicked() && available && draft.sync(self) { draft.select(index); }
                }
            });
            ui.label("Label");
            ui.add(egui::TextEdit::singleline(&mut draft.label).id(egui::Id::new("marker-label")).desired_width(f32::INFINITY));
            ui.label("Frame (nonnegative decimal)");
            ui.add(egui::TextEdit::singleline(&mut draft.frame).id(egui::Id::new("marker-frame")).desired_width(f32::INFINITY));
            if !draft.notice.is_empty() { ui.colored_label(AMBER,&draft.notice); }
            if !available { ui.colored_label(AMBER,"Finish the other operation/gesture first, or select again after a project change."); }
            let update = draft.update();
            if let Err(reason) = &update { ui.small(*reason); }
            let selected = draft.selected.is_some();
            let go = self.marker_destination(draft,MarkerAction::Go).is_some();
            let previous = self.marker_destination(draft,MarkerAction::Previous).is_some();
            let next = self.marker_destination(draft,MarkerAction::Next).is_some();
            let add = self.studio.project.markers.len() < 4096 && self.studio.playhead >= 0;
            ui.horizontal_wrapped(|ui| {
                for (label,action,enabled,reason) in [
                    ("Apply marker",MarkerAction::Apply,update.is_ok(),update.as_ref().err().copied().unwrap_or("Finish the other operation first.")),
                    ("Remove marker",MarkerAction::Remove,selected,"Select a marker first."),
                    ("Go to marker",MarkerAction::Go,go,"Select a marker within [0, duration)."),
                    ("Add at playhead",MarkerAction::Add,add,"Marker limit reached or invalid playhead."),
                    ("Previous marker",MarkerAction::Previous,previous,"No earlier in-range marker; navigation does not wrap."),
                    ("Next marker",MarkerAction::Next,next,"No later in-range marker; navigation does not wrap."),
                ] {
                    if ui.add_enabled(available && enabled,egui::Button::new(label)).on_disabled_hover_text(if available {reason} else {"Finish the other operation or gesture first."}).clicked() { self.marker_dispatch(ui.ctx(),draft,action); }
                }
            });
        });
        ui.separator();
        if ui.button("Done").clicked() {
            keep = false;
        }
        keep
    }
}
