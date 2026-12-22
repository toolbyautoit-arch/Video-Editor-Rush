use super::{
    DesktopApp, InspectorTab, MUTED,
    dialogs::{AMBER, PANEL, TEAL, primary, section, studio_controls},
    egui,
};
use crate::timeline::{Edit, Effects, Frame, Interpolation, Keyframe, Property, Rate};
#[derive(Default)]
pub(super) struct InspectorState {
    target: String,
    speed: f64,
    applied: Option<Rate>,
    ripple: bool,
    property: usize,
    key_value: f64,
    hold: bool,
}

impl InspectorState {
    fn sync_speed(&mut self, id: &str, speed: Rate) {
        let target_changed = self.target != id;
        if target_changed {
            id.clone_into(&mut self.target);
            self.ripple = false;
        }
        if target_changed || self.applied != Some(speed) {
            self.applied = Some(speed);
            self.speed = speed.num as f64 / speed.den as f64;
        }
    }
    fn pending_speed(&self) -> Option<Rate> {
        let applied = self.applied?;
        // An untouched rate such as 1/3 must not be rounded into a new edit.
        if self.speed == applied.num as f64 / applied.den as f64 {
            return None;
        }
        let speed = Rate::new((self.speed * 10_000.0).round() as u32, 10_000).ok()?;
        (speed != applied).then_some(speed)
    }
    fn speed_ui(&mut self, ui: &mut egui::Ui) -> Option<Rate> {
        ui.horizontal(|ui| {
            ui.label("Speed x");
            ui.add(
                egui::DragValue::new(&mut self.speed)
                    .range(0.0625..=16.0)
                    .speed(0.05)
                    .fixed_decimals(4),
            );
        });
        let mut apply_preset = false;
        ui.horizontal_wrapped(|ui| {
            for preset in [0.5, 1.0, 1.5, 2.0, 4.0] {
                if ui
                    .selectable_label(self.speed == preset, format!("{preset}x"))
                    .clicked()
                {
                    self.speed = preset;
                    apply_preset = true;
                }
            }
        });
        ui.checkbox(&mut self.ripple, "Ripple")
            .on_hover_text("Shift later clips on this track when the clip’s duration changes.");
        let pending = self.pending_speed();
        let apply = ui.add_enabled(pending.is_some(), primary("Apply speed"));
        if apply.clicked() || apply_preset {
            pending
        } else {
            None
        }
    }
}

const PROPERTIES: [(Property, &str, f64, f64, f64); 9] = [
    (Property::Opacity, "Opacity %", 10000.0, 0.0, 100.0),
    (Property::Volume, "Volume dB", 1000.0, -96.0, 24.0),
    (Property::PositionX, "Position X px", 1.0, -16384.0, 16384.0),
    (Property::PositionY, "Position Y px", 1.0, -16384.0, 16384.0),
    (Property::Scale, "Scale %", 10000.0, 1.0, 400.0),
    (Property::Rotation, "Rotation °", 1000.0, -360.0, 360.0),
    (Property::Brightness, "Brightness %", 10000.0, -100.0, 100.0),
    (Property::Contrast, "Contrast %", 10000.0, 0.0, 400.0),
    (Property::Saturation, "Saturation %", 10000.0, 0.0, 400.0),
];
fn scalar_control(ui: &mut egui::Ui, effects: &mut Effects, index: usize) -> bool {
    let (p, label, unit, min, max) = PROPERTIES[index];
    let scalar = effects.scalar_mut(p);
    let mut value = scalar.value as f64 / unit;
    ui.label(label);
    let changed = ui
        .add(egui::DragValue::new(&mut value).range(min..=max).speed(0.2))
        .changed();
    if changed {
        scalar.value = (value * unit).round() as i32;
    }
    if !scalar.keys.is_empty() {
        ui.small(format!("{} keys", scalar.keys.len()));
    } else {
        ui.label("");
    }
    ui.end_row();
    changed
}
impl DesktopApp {
    pub(super) fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0, PANEL);
        studio_controls(ui);
        let columns = if ui.available_width() < 310.0 { 2 } else { 4 };
        let width = (ui.available_width() + 6.0) / columns as f32 - 6.0;
        egui::Grid::new("inspector-tabs")
            .num_columns(columns)
            .show(ui, |ui| {
                for (tab, label) in [
                    (InspectorTab::Properties, "Properties"),
                    (InspectorTab::Filters, "Filters"),
                    (InspectorTab::Keyframes, "Keyframes"),
                    (InspectorTab::Notes, "Notes"),
                ] {
                    if ui
                        .add_sized(
                            [width.floor(), 24.0],
                            egui::Button::new(label).selected(self.inspector_tab == tab),
                        )
                        .clicked()
                    {
                        self.inspector_tab = tab;
                    }
                    if columns == 2 && tab == InspectorTab::Filters {
                        ui.end_row();
                    }
                }
            });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("inspector-scroll").show(ui,|ui| {
            if self.inspector_tab==InspectorTab::Notes {
                if self.notes_origin!=self.studio.project.notes {self.notes=self.studio.project.notes.clone();self.notes_origin=self.notes.clone();}
                section(ui,"Project notes");
                ui.add(egui::TextEdit::multiline(&mut self.notes).desired_rows(12).desired_width(f32::INFINITY).hint_text("Edit notes, then apply to record one undoable change."));
                if ui.add_enabled(self.notes!=self.notes_origin&&!self.studio.saving,primary("Apply notes")).clicked(){self.studio.edit(Edit::SetNotes{notes:self.notes.clone()});}
                return;
            }
            if self.transition_inspector(ui) || self.subtitle_inspector(ui) { return; }
            let Some(clip)=self.studio.selected_clip().cloned() else {section(ui,"NO SELECTION");ui.colored_label(MUTED,"Select a timeline clip to inspect its properties, filters and keyframes.");return;};
            self.inspector.sync_speed(&clip.id, clip.speed);
            ui.add(egui::Label::new(egui::RichText::new(&clip.id).strong().color(TEAL)).truncate()).on_hover_text(&clip.id);
            let unlocked=self.selected_effects_unlocked();
            self.incident_controls(ui, &clip.id);
            ui.add_enabled_ui(unlocked,|ui| {
                match self.inspector_tab {
                    InspectorTab::Properties=>{
                        ui.small(format!("Start {} f · duration {} f",clip.start.0,clip.duration().map(|f|f.0).unwrap_or(0)));
                        ui.small(format!("Source {}/{} → {}/{}",clip.in_frame.num,clip.in_frame.den,clip.out_frame.num,clip.out_frame.den));
                        section(ui,"PLAYBACK");ui.add_enabled_ui(self.selected_unlocked(), |ui| {
                            if let Some(speed) = self.inspector.speed_ui(ui) {
                                self.studio.edit(Edit::SetSpeed {
                                    clip: clip.id.clone(),
                                    speed,
                                    ripple: self.inspector.ripple,
                                });
                            }
                        });
                        section(ui,"AUDIO & TRANSITIONS");if ui.add_enabled(self.studio.can_detach_audio(), egui::Button::new("Detach audio")).clicked() {
                            self.studio.detach_audio();
                        }
                        self.crossfade_control(ui);
                        let mut effects=clip.effects.clone();let mut changed=false;
                        section(ui,"TRANSFORM & LEVELS");egui::Grid::new("transform-properties").num_columns(3).show(ui,|ui| {for i in 0..6 {changed|=scalar_control(ui,&mut effects,i);}});
                        if changed {self.studio.set_effects(effects);}
                    }
                    InspectorTab::Filters=>{
                        let mut effects=clip.effects.clone();let mut changed=ui.checkbox(&mut effects.enabled,"Enable clip effects").changed();
                        section(ui,"COLOR");egui::Grid::new("color-properties").num_columns(3).show(ui,|ui| {for i in 6..9 {changed|=scalar_control(ui,&mut effects,i);}});
                        changed|=ui.checkbox(&mut effects.grayscale,"Grayscale").changed();changed|=ui.checkbox(&mut effects.sepia,"Sepia").changed();
                        section(ui,"DETAIL");changed|=ui.add(egui::Slider::new(&mut effects.blur,0..=64).text("Blur px")).changed();
                        let mut sharpen=effects.sharpen as f64/1000.0;
                        if ui.add(egui::Slider::new(&mut sharpen,0.0..=5.0).text("Sharpen")).changed(){effects.sharpen=(sharpen*1000.0).round() as i32;changed=true;}
                        section(ui,"Fades · project frames");
                        let max_in=(effects.length.0-effects.fade_out.0).max(0);let max_out=(effects.length.0-effects.fade_in.0).max(0);
                        changed|=ui.add(egui::Slider::new(&mut effects.fade_in.0,0..=max_in).text("In")).changed();
                        changed|=ui.add(egui::Slider::new(&mut effects.fade_out.0,0..=max_out).text("Out")).changed();
                        ui.collapsing("Crop · source pixels",|ui| {for (label,value) in [("Left",&mut effects.crop.left),("Top",&mut effects.crop.top),("Right",&mut effects.crop.right),("Bottom",&mut effects.crop.bottom)] {ui.horizontal(|ui|{ui.label(label);changed|=ui.add(egui::DragValue::new(value).range(0..=4096)).changed();});}});
                        section(ui,"EFFECT WINDOW");ui.small(format!("Effect window: {} f · offset {} f",effects.length.0,effects.offset.0));
                        ui.small("Speed and trims preserve this effect clock. Reset creates a neutral window for the current clip.");
                        if ui.button("Reset effects & effect window").clicked() {
                            effects = Effects::neutral(clip.duration().unwrap_or(Frame(1)));
                            effects.audio_muted = clip.effects.audio_muted;
                            changed = true;
                        }
                        if changed{self.studio.set_effects(effects);}
                    }
                    InspectorTab::Keyframes=>{
                        let (property,label,unit,min,max)=PROPERTIES[self.inspector.property];
                        section(ui,"PROPERTY");egui::ComboBox::from_id_salt("key-property").width(ui.available_width()).selected_text(label).show_ui(ui,|ui|{for (i,(_,label,_,_,_)) in PROPERTIES.iter().enumerate(){ui.selectable_value(&mut self.inspector.property,i,*label);}});
                        let local=(self.studio.playhead-clip.start.0).clamp(0,clip.duration().map(|f|f.0).unwrap_or(0));
                        let clock=Frame((clip.effects.offset.0+local).clamp(0,clip.effects.length.0));
                        ui.small(format!("Clip cursor {local} f · effect clock {} f",clock.0));
                        ui.add(egui::DragValue::new(&mut self.inspector.key_value).range(min..=max).prefix("Value ").speed(0.2));
                        ui.checkbox(&mut self.inspector.hold,"Hold interpolation");
                        if ui.add(primary("Add / replace at cursor")).clicked(){
                            let mut effects=clip.effects.clone();let keys=&mut effects.scalar_mut(property).keys;
                            keys.retain(|k|k.at!=clock);keys.push(Keyframe{at:clock,value:(self.inspector.key_value*unit).round() as i32,interpolation:if self.inspector.hold{Interpolation::Hold}else{Interpolation::Linear}});keys.sort_by_key(|k|k.at);
                            self.studio.set_effects(effects);
                        }
                        ui.small("Values use the units shown above; interpolation runs in the preserved effect window.");
                        section(ui,"KEYFRAMES");for key in &clip.effects.scalar(property).keys {
                            ui.horizontal(|ui| {
                                if ui.small_button(format!("{} f",key.at.0)).clicked(){self.seek_ui(clip.start.0+(key.at.0-clip.effects.offset.0));}
                                ui.label(format!("{:.2} · {:?}",key.value as f64/unit,key.interpolation));
                                if ui.small_button("×").on_hover_text("Remove keyframe").clicked(){let mut effects=clip.effects.clone();effects.scalar_mut(property).keys.retain(|k|k.at!=key.at);self.studio.set_effects(effects);}
                            });
                        }
                    }
                    InspectorTab::Notes=>{}
                }
            });
            if !unlocked{ui.colored_label(AMBER,"Track locked or save pending.");}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{InspectorState, Rate};
    #[test]
    fn speed_draft_survives_redraw_but_tracks_history_and_selection() {
        let mut state = InspectorState::default();
        let normal = Rate::new(1, 1).unwrap();
        let half = Rate::new(1, 2).unwrap();
        state.sync_speed("a", normal);
        state.speed = 1.5;
        state.ripple = true;
        state.sync_speed("a", normal);
        assert_eq!(state.speed, 1.5);
        assert!(state.ripple);
        state.sync_speed("a", half);
        assert_eq!(state.speed, 0.5);
        assert!(state.ripple);
        state.sync_speed("a", normal);
        assert_eq!(state.speed, 1.0);
        state.speed = 2.0;
        state.sync_speed("b", normal);
        assert_eq!(state.speed, 1.0);
        assert!(!state.ripple);
    }
    #[test]
    fn pending_speed_rounds_to_four_places_and_skips_no_ops() {
        let mut state = InspectorState::default();
        state.sync_speed("a", Rate::new(1, 1).unwrap());
        assert_eq!(state.pending_speed(), None);
        state.speed = 1.00004;
        assert_eq!(state.pending_speed(), None);
        state.speed = 1.23456;
        assert_eq!(
            state.pending_speed(),
            Some(Rate::new(12_346, 10_000).unwrap())
        );
        state.speed = 0.0625;
        assert_eq!(state.pending_speed(), Some(Rate::new(1, 16).unwrap()));
        state.speed = 16.0;
        assert_eq!(state.pending_speed(), Some(Rate::new(16, 1).unwrap()));
    }
}
