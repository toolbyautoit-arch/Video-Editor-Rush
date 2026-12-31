//! Clicked track/clip actions. Only the menu is timeline state; confirmation belongs to Dialog.
use super::{AMBER, DesktopApp, Dialog, egui};
use crate::{
    studio::{Selection, TrackPlacement},
    timeline::TrackKind,
};

#[path = "clip_context.rs"]
mod clip_context;

#[derive(Clone)]
pub(super) struct TrackRemovalDraft {
    pub(super) track: String,
    pub(super) name: String,
    pub(super) clip_count: usize,
    pub(super) stamp: (u64, u64),
}
struct ClipDraft {
    selection: Selection,
    frame: i64,
    stamp: (u64, u64),
}
enum ContextTarget {
    Track(TrackRemovalDraft),
    Clip(ClipDraft),
}
pub(super) struct TrackContextMenu {
    target: ContextTarget,
    position: egui::Pos2,
}
#[derive(Clone, Copy)]
enum TrackAction {
    Insert(TrackKind, TrackPlacement),
    Remove,
}
impl DesktopApp {
    fn track_context_available(&self, ctx: &egui::Context) -> bool {
        self.dialog.is_none()
            && !self.studio.saving
            && self.pending_save.is_none()
            && self.timeline.drag.is_none()
            && self.timeline.caption_drag.is_none()
            && !self.timeline.caption_capture
            && !egui::DragAndDrop::has_any_payload(ctx)
    }
    fn track_context_fresh(&self, draft: &TrackRemovalDraft) -> bool {
        draft.stamp == self.studio.gesture_stamp()
            && self
                .studio
                .project
                .track(&draft.track)
                .is_some_and(|t| t.name == draft.name && t.clips.len() == draft.clip_count)
    }
    pub(super) fn open_track_context(
        &mut self,
        id: &str,
        position: egui::Pos2,
        ctx: &egui::Context,
    ) {
        if !self.track_context_available(ctx) {
            return;
        }
        let Some(track) = self.studio.project.track(id) else {
            return;
        };
        self.timeline.track_context = Some(TrackContextMenu {
            target: ContextTarget::Track(TrackRemovalDraft {
                track: id.into(),
                name: track.name.clone(),
                clip_count: track.clips.len(),
                stamp: self.studio.gesture_stamp(),
            }),
            position,
        });
    }
    pub(super) fn open_clip_context(
        &mut self,
        track: &str,
        clip: &str,
        frame: i64,
        pos: egui::Pos2,
        ctx: &egui::Context,
    ) {
        if !self.track_context_available(ctx)
            || !self
                .studio
                .project
                .track(track)
                .is_some_and(|t| t.clips.iter().any(|c| c.id == clip))
        {
            return;
        }
        // Opening or dismissing the menu must not seek or change selection.
        self.timeline.track_context = Some(TrackContextMenu {
            target: ContextTarget::Clip(ClipDraft {
                selection: Selection {
                    track: track.into(),
                    clip: clip.into(),
                },
                frame,
                stamp: self.studio.gesture_stamp(),
            }),
            position: pos,
        });
    }
    fn dispatch_track_context(
        &mut self,
        draft: &TrackRemovalDraft,
        action: TrackAction,
        ctx: &egui::Context,
    ) {
        if !self.track_context_available(ctx) || !self.track_context_fresh(draft) {
            self.studio.status =
                "Track action expired or unavailable; reopen the track menu.".into();
            return;
        }
        if matches!(action, TrackAction::Remove)
            && self
                .studio
                .project
                .track(&draft.track)
                .is_none_or(|t| t.locked)
        {
            return;
        }
        self.cancel_timeline_gestures();
        match action {
            TrackAction::Insert(kind, placement) => {
                self.studio
                    .insert_track_relative(&draft.track, kind, placement)
            }
            TrackAction::Remove if draft.clip_count == 0 => {
                self.studio.remove_track_with_contents(&draft.track)
            }
            TrackAction::Remove => {
                self.dialog = Some(Dialog::RemoveTrackConfirm(Box::new(draft.clone())))
            }
        }
    }
    pub(super) fn track_context_menu_ui(&mut self, ui: &mut egui::Ui) {
        let Some(menu) = self.timeline.track_context.take() else {
            return;
        };
        // Raw events survive shortcut consumption. Cancellation wins even if a
        // button release arrived in the same frame.
        let cancelled = ui.input(|i| {
            !i.focused
                || i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::WindowFocused(false)
                            | egui::Event::Key {
                                key: egui::Key::Escape,
                                pressed: true,
                                ..
                            }
                    )
                })
        });
        if cancelled || !self.track_context_available(ui.ctx()) {
            return;
        }
        let mut open = true;
        egui::Popup::new(
            egui::Id::new(match &menu.target {
                ContextTarget::Track(_) => "media-track-context",
                ContextTarget::Clip(_) => "media-clip-context",
            }),
            ui.ctx().clone(),
            menu.position,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_bool(&mut open)
        .show(|ui| {
            let draft = match &menu.target {
                ContextTarget::Clip(draft) => return self.clip_context_actions_ui(ui, draft),
                ContextTarget::Track(draft) => draft,
            };
            let fresh = self.track_context_fresh(draft);
            let unlocked = self
                .studio
                .project
                .track(&draft.track)
                .is_some_and(|t| !t.locked);
            for (label, kind, placement) in [
                (
                    "Insert Video Track Above",
                    TrackKind::Video,
                    TrackPlacement::Above,
                ),
                (
                    "Insert Video Track Below",
                    TrackKind::Video,
                    TrackPlacement::Below,
                ),
                (
                    "Insert Audio Track Above",
                    TrackKind::Audio,
                    TrackPlacement::Above,
                ),
                (
                    "Insert Audio Track Below",
                    TrackKind::Audio,
                    TrackPlacement::Below,
                ),
            ] {
                if ui.add_enabled(fresh, egui::Button::new(label)).clicked() {
                    ui.close();
                    self.dispatch_track_context(
                        draft,
                        TrackAction::Insert(kind, placement),
                        ui.ctx(),
                    );
                    return;
                }
            }
            ui.separator();
            if ui
                .add_enabled(fresh && unlocked, egui::Button::new("Remove Track…"))
                .clicked()
            {
                ui.close();
                self.dispatch_track_context(draft, TrackAction::Remove, ui.ctx());
            }
            if !fresh {
                ui.colored_label(AMBER, "Timeline changed; reopen this menu.");
            } else if !unlocked {
                ui.small("Unlock the track to remove it.");
            }
        });
        if open {
            self.timeline.track_context = Some(menu);
        }
    }
    pub(super) fn track_removal_modal(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut TrackRemovalDraft,
    ) -> bool {
        // Defensive as well as shared-Dialog Escape-before-callback ordering.
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return false;
        }
        let fresh = self.track_context_fresh(draft);
        let enabled = fresh
            && self.track_context_available(ui.ctx())
            && self
                .studio
                .project
                .track(&draft.track)
                .is_some_and(|t| !t.locked);
        ui.heading("Remove track?");
        ui.label(format!("Track: {}", draft.name));
        ui.label(format!(
            "{} clip(s) and their incident transitions will leave the timeline.",
            draft.clip_count
        ));
        ui.label("Media assets and source files are kept.");
        ui.small("This is one undoable timeline edit.");
        if !fresh {
            ui.colored_label(AMBER, "Timeline changed; cancel and reopen the track menu.");
        } else if !enabled {
            ui.colored_label(AMBER, "Track removal is currently unavailable.");
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(enabled, egui::Button::new("Remove track"))
                .clicked()
            {
                if self.track_context_fresh(draft)
                    && self.track_context_available(ui.ctx())
                    && self
                        .studio
                        .project
                        .track(&draft.track)
                        .is_some_and(|t| !t.locked)
                {
                    self.cancel_timeline_gestures();
                    self.studio.remove_track_with_contents(&draft.track);
                }
                keep = false;
            }
        });
        keep
    }
}
