use super::timeline::caption_gestures::CaptionHit;
use super::{AMBER, DesktopApp, Dialog, TEAL, egui};
use crate::{
    subtitle_io::SubtitleFormat,
    timeline::{Edit, SubtitleCue, TextAnchor},
};
use std::path::PathBuf;

#[derive(Eq, PartialEq)]
struct SubtitleOrigin {
    track: String,
    cue: SubtitleCue,
    base: PathBuf,
    document: Option<PathBuf>,
    stamp: (u64, u64),
}

#[derive(Default)]
pub(super) struct SubtitleState {
    pub track: String,
    origin: Option<SubtitleOrigin>,
    draft: Option<SubtitleCue>,
}
impl DesktopApp {
    fn sync_subtitle_draft(&mut self) {
        let Some((track, cue)) = self.studio.selected_subtitle() else {
            self.subtitles.origin = None;
            self.subtitles.draft = None;
            return;
        };
        let origin = SubtitleOrigin {
            track: track.id.clone(),
            cue: cue.clone(),
            base: self.studio.base_dir.clone(),
            document: self.studio.document_path.clone(),
            stamp: self.studio.gesture_stamp(),
        };
        if self.subtitles.origin.as_ref() != Some(&origin) {
            self.subtitles.draft = Some(origin.cue.clone());
            self.subtitles.origin = Some(origin);
        }
    }
    pub(super) fn subtitle_draft_pending(&mut self) -> bool {
        self.sync_subtitle_draft();
        self.subtitles
            .origin
            .as_ref()
            .zip(self.subtitles.draft.as_ref())
            .is_some_and(|(origin, draft)| draft != &origin.cue)
    }
    pub(super) fn subtitle_track_target(&self) -> Option<String> {
        self.studio
            .selected_subtitle()
            .map(|(t, _)| t.id.clone())
            .or_else(|| {
                self.studio
                    .project
                    .subtitle_tracks
                    .iter()
                    .find(|t| t.id == self.subtitles.track)
                    .map(|t| t.id.clone())
            })
            .or_else(|| {
                self.studio
                    .project
                    .subtitle_tracks
                    .last()
                    .map(|t| t.id.clone())
            })
    }
    pub(super) fn add_subtitle_track_ui(&mut self) {
        self.studio.add_subtitle_track();
        if let Some(track) = self.studio.project.subtitle_tracks.last() {
            self.subtitles.track = track.id.clone();
        }
    }
    pub(super) fn open_subtitle_dialog(&mut self, export: bool, format: SubtitleFormat) {
        let Some(track) = self.subtitle_track_target() else {
            return;
        };
        let suffix = match format {
            SubtitleFormat::Srt => "srt",
            SubtitleFormat::WebVtt => "vtt",
        };
        self.dialog = Some(Dialog::Subtitles {
            export,
            track,
            format,
            path: super::dialogs::generated_path_text(
                &self.studio.base_dir.join(format!("subtitles.{suffix}")),
            ),
        });
    }
    pub(super) fn subtitle_menu(&mut self, ui: &mut egui::Ui) {
        self.subtitle_find_action(ui);
        if ui
            .add_enabled(!self.studio.saving, egui::Button::new("Add subtitle track"))
            .clicked()
        {
            self.add_subtitle_track_ui();
        }
        if let Some(track) = self.subtitle_track_target() {
            let unlocked = self
                .studio
                .project
                .subtitle_tracks
                .iter()
                .find(|t| t.id == track)
                .is_some_and(|t| !t.locked)
                && !self.studio.saving;
            if ui
                .add_enabled(unlocked, egui::Button::new("Add caption at playhead"))
                .clicked()
            {
                self.subtitles.track = track.clone();
                self.studio.add_subtitle(&track);
            }
            for (label, export, format) in [
                ("Import SRT…", false, SubtitleFormat::Srt),
                ("Import WebVTT…", false, SubtitleFormat::WebVtt),
                ("Export SRT…", true, SubtitleFormat::Srt),
                ("Export WebVTT…", true, SubtitleFormat::WebVtt),
            ] {
                if ui
                    .add_enabled(
                        !self.studio.saving && (export || unlocked),
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    self.open_subtitle_dialog(export, format);
                    ui.close();
                }
            }
        } else {
            ui.small("Add a subtitle track first.");
        }
    }
    pub(super) fn subtitle_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        self.sync_subtitle_draft();
        let Some((track, cue)) = self.studio.selected_subtitle() else {
            return false;
        };
        let (track_id, track_name, locked, cue) = (
            track.id.clone(),
            track.name.clone(),
            track.locked,
            cue.clone(),
        );
        self.subtitles.track = track_id.clone();
        ui.colored_label(TEAL, "Subtitle caption");
        ui.small(track_name);
        ui.small("Absolute project frames · end is exclusive. Captions do not ripple with media.");
        let mut apply = false;
        let mut remove = false;
        ui.add_enabled_ui(!locked && !self.studio.saving, |ui| {
            let draft = self.subtitles.draft.as_mut().expect("draft synced");
            ui.add(
                egui::TextEdit::multiline(&mut draft.text)
                    .id_salt("subtitle-text")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.label("Start f");
                ui.add(egui::DragValue::new(&mut draft.start.0).range(0..=i64::MAX));
            });
            ui.horizontal(|ui| {
                ui.label("End f");
                ui.add(egui::DragValue::new(&mut draft.end.0).range(1..=i64::MAX));
            });
            let valid =
                draft.start.0 >= 0 && draft.end > draft.start && !draft.text.trim().is_empty();
            if !valid {
                ui.colored_label(AMBER, "Use nonempty text and end > start.");
            }
            apply = ui
                .add_enabled(valid && *draft != cue, egui::Button::new("Apply subtitle"))
                .clicked();
            remove = ui.button("Remove subtitle").clicked();
            ui.label("Sans font");
            ui.add(egui::Slider::new(&mut draft.style.font_size, 8..=256).text("Size px"));
            ui.horizontal(|ui| {
                ui.label("Text RGBA");
                // Conversion can round bytes even when the picker is idle.
                let mut color = draft.style.color;
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut color)
                    .changed()
                {
                    draft.style.color = color;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Outline RGBA");
                let mut color = draft.style.outline_color;
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut color)
                    .changed()
                {
                    draft.style.outline_color = color;
                }
            });
            ui.add(egui::Slider::new(&mut draft.style.outline_width, 0..=16).text("Outline px"));
            ui.add(egui::Slider::new(&mut draft.style.margin, 0..=1024).text("Margin px"));
            egui::ComboBox::from_id_salt("subtitle-anchor")
                .selected_text(match draft.style.anchor {
                    TextAnchor::BottomCenter => "Bottom center",
                    TextAnchor::Center => "Center",
                    TextAnchor::TopCenter => "Top center",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut draft.style.anchor,
                        TextAnchor::BottomCenter,
                        "Bottom center",
                    );
                    ui.selectable_value(&mut draft.style.anchor, TextAnchor::Center, "Center");
                    ui.selectable_value(
                        &mut draft.style.anchor,
                        TextAnchor::TopCenter,
                        "Top center",
                    );
                });
        });
        if apply {
            let mut replacement = self.subtitles.draft.clone().expect("draft synced");
            replacement.text = replacement.text.replace("\r\n", "\n").replace('\r', "\n");
            self.studio.update_subtitle(replacement);
        }
        if remove {
            self.studio.edit(Edit::RemoveSubtitle { cue: cue.id });
        }
        if locked {
            ui.colored_label(
                AMBER,
                "Subtitle track locked; unlock L in its timeline header.",
            );
        }
        ui.small("Drag caption bodies to move; drag either edge to trim (one undo). Snap includes other caption boundaries. Text/style edits wait for Apply.");
        true
    }
}

impl DesktopApp {
    pub(super) fn subtitle_rows_ui(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: egui::Rect,
        g: super::geometry::TimelineGeometry,
        tracks: &[crate::timeline::SubtitleTrack],
    ) -> Vec<CaptionHit> {
        let mut hits = Vec::new();
        for (row, track) in tracks.iter().rev().enumerate() {
            let y = rect.top() + 27.0 + row as f32 * 55.0;
            let row_rect = egui::Rect::from_min_max(
                egui::pos2(g.origin, y),
                egui::pos2(rect.right(), y + 55.0),
            );
            painter.rect_filled(row_rect, 0.0, egui::Color32::from_rgb(35, 28, 43));
            let mut cues: Vec<_> = track.cues.iter().collect();
            cues.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
            for cue in cues {
                let cr = egui::Rect::from_min_max(
                    egui::pos2(g.x(cue.start.0), y + 5.0),
                    egui::pos2(g.x(cue.end.0).max(g.x(cue.start.0) + 4.0), y + 50.0),
                );
                let selected = self
                    .studio
                    .selected_subtitle()
                    .is_some_and(|(_, c)| c.id == cue.id);
                painter.rect_filled(
                    cr,
                    3.0,
                    egui::Color32::from_rgb(99, 65, 116).gamma_multiply(if track.hidden {
                        0.5
                    } else {
                        1.0
                    }),
                );
                painter.rect_stroke(
                    cr,
                    3.0,
                    egui::Stroke::new(
                        if selected { 2.0_f32 } else { 1.0_f32 },
                        if selected { TEAL } else { AMBER },
                    ),
                    egui::StrokeKind::Inside,
                );
                let cp = painter.with_clip_rect(cr.shrink(3.0).intersect(ui.clip_rect()));
                cp.text(
                    cr.left_top() + egui::vec2(6.0, 7.0),
                    egui::Align2::LEFT_TOP,
                    cue.text.lines().next().unwrap_or(""),
                    egui::FontId::proportional(11.0),
                    egui::Color32::WHITE,
                );
                cp.text(
                    cr.left_bottom() + egui::vec2(6.0, -5.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!("{}–{} f", cue.start.0, cue.end.0),
                    egui::FontId::monospace(10.0),
                    egui::Color32::from_gray(190),
                );
                if selected && cr.width() > 14.0 {
                    for x in [cr.left() + 3.0, cr.right() - 3.0] {
                        painter.line_segment(
                            [
                                egui::pos2(x, cr.top() + 9.0),
                                egui::pos2(x, cr.bottom() - 9.0),
                            ],
                            egui::Stroke::new(2.0_f32, TEAL),
                        );
                    }
                }
                hits.push(CaptionHit {
                    rect: cr,
                    track: track.id.clone(),
                    cue: cue.clone(),
                    locked: track.locked,
                });
            }
            let header =
                egui::Rect::from_min_size(egui::pos2(rect.left(), y), egui::vec2(144.0, 55.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(40, 31, 46))
                    .inner_margin(4.0)
                    .show(ui, |ui| {
                        ui.set_width(132.0);
                        if ui
                            .selectable_label(self.subtitles.track == track.id, &track.name)
                            .clicked()
                        {
                            self.subtitles.track = track.id.clone();
                            self.studio.select(None);
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let (mut hidden, mut locked) = (track.hidden, track.locked);
                            let changed = ui
                                .toggle_value(&mut hidden, "H")
                                .on_hover_text("Hide subtitle track")
                                .changed()
                                | ui.toggle_value(&mut locked, "L")
                                    .on_hover_text("Lock subtitle edits")
                                    .changed();
                            if changed && !self.studio.saving {
                                self.studio.edit(Edit::SetSubtitleTrackFlags {
                                    track: track.id.clone(),
                                    hidden,
                                    locked,
                                });
                            }
                            if ui
                                .add_enabled(
                                    !locked && !self.studio.saving,
                                    egui::Button::new("+").small(),
                                )
                                .on_hover_text("Add caption at playhead")
                                .clicked()
                            {
                                self.subtitles.track = track.id.clone();
                                self.studio.add_subtitle(&track.id);
                                self.inspector_tab = super::InspectorTab::Properties;
                                self.show_inspector = true;
                            }
                        });
                    });
            });
        }
        hits
    }
}

#[cfg(test)]
mod draft_tests;
