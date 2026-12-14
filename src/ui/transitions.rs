use super::{AMBER, DesktopApp, Dialog, TEAL, egui};
use crate::timeline::{Frame, Transition};

pub(super) struct TransitionState {
    origin: Option<Transition>,
    duration: i64,
}
impl Default for TransitionState {
    fn default() -> Self {
        Self {
            origin: None,
            duration: 10,
        }
    }
}
impl DesktopApp {
    pub(super) fn can_add_crossfade(&self) -> bool {
        self.selected_effects_unlocked()
            && self.studio.selected_clip().is_some_and(|clip| {
                self.studio
                    .project
                    .find_clip(&clip.id)
                    .is_some_and(|(track, _)| {
                        let mut clips: Vec<_> = track.clips.iter().collect();
                        clips.sort_by_key(|c| (c.start, &c.id));
                        let Some(index) = clips.iter().position(|c| c.id == clip.id) else {
                            return false;
                        };
                        let Some(next) = clips.get(index + 1) else {
                            return false;
                        };
                        clip.end().is_ok_and(|end| end == next.start)
                            && !self
                                .studio
                                .project
                                .transitions
                                .iter()
                                .any(|edge| edge.left_clip == clip.id)
                    })
            })
    }
    pub(super) fn crossfade_control(&mut self, ui: &mut egui::Ui) {
        let enabled = self.can_add_crossfade();
        if ui.add_enabled(enabled, egui::Button::new("Add crossfade…")).on_hover_text("Selected clip → next touching clip on this track. Shifts the right clip and same-track suffix earlier.").clicked() {
            let clip = self.studio.selected.as_ref().expect("enabled selection").clip.clone();
            self.dialog = Some(Dialog::Crossfade { clip, duration: 10 });
        }
    }
    pub(super) fn transition_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(edge) = self.studio.selected_transition().cloned() else {
            return false;
        };
        if self.transitions.origin.as_ref() != Some(&edge) {
            self.transitions.origin = Some(edge.clone());
            self.transitions.duration = edge.duration.0;
        }
        let unlocked = !self.studio.saving
            && self
                .studio
                .project
                .find_clip(&edge.left_clip)
                .is_some_and(|(t, _)| !t.locked);
        ui.colored_label(TEAL, "Crossfade");
        ui.label(format!("{} → {}", edge.left_clip, edge.right_clip));
        if let Ok(window) = self.studio.project.transition_window(&edge.id) {
            ui.small(format!("Overlap [{} , {}) f", window.start.0, window.end.0));
        }
        ui.colored_label(AMBER, "Resize shifts the right clip and same-track suffix. Other tracks and captions stay fixed.");
        ui.add_enabled_ui(unlocked, |ui| {
            ui.horizontal(|ui| {
                ui.label("Duration f");
                ui.add(egui::DragValue::new(&mut self.transitions.duration).range(2..=i64::MAX));
            });
            if ui
                .add_enabled(
                    self.transitions.duration != edge.duration.0,
                    egui::Button::new("Apply duration"),
                )
                .clicked()
            {
                self.studio
                    .set_crossfade_duration(Frame(self.transitions.duration));
            }
            if ui.button("Remove crossfade · restore cut").clicked() {
                self.studio.remove_crossfade();
            }
        });
        if !unlocked {
            ui.small("Track locked or save pending.");
        }
        true
    }
    pub(super) fn incident_controls(&mut self, ui: &mut egui::Ui, clip: &str) {
        let edges: Vec<_> = self
            .studio
            .project
            .transitions
            .iter()
            .filter(|t| t.left_clip == clip || t.right_clip == clip)
            .map(|t| (t.id.clone(), t.duration.0))
            .collect();
        if edges.is_empty() {
            return;
        }
        ui.colored_label(AMBER, "Move, trim, split, lift, cut and speed are disabled while this clip has a crossfade. Select it to resize or restore the cut; effects remain editable.");
        for (id, duration) in edges {
            if ui
                .button(format!("Inspect crossfade · {duration} f · {id}"))
                .clicked()
            {
                self.studio.select_transition(&id);
            }
        }
    }
}
