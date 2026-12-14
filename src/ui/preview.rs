use super::{AMBER, DesktopApp, MUTED, egui};
use crate::timeline::Rate;

pub(super) fn timecode(frame: i64, rate: Rate) -> String {
    let fps = ((rate.num as f64 / rate.den as f64).ceil() as i64).max(1);
    let f = frame.max(0);
    let seconds = f / fps;
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60,
        f % fps
    )
}
impl DesktopApp {
    pub(super) fn update_texture(&mut self, ctx: &egui::Context) {
        if self.texture_revision == Some(self.studio.preview_revision) {
            return;
        }
        self.texture_revision = Some(self.studio.preview_revision);
        let Some(frame) = &self.studio.preview else {
            self.texture = None;
            return;
        };
        let size = [frame.width as usize, frame.height as usize];
        if size[0] == 0
            || size[1] == 0
            || size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4)) != Some(frame.rgba.len())
        {
            self.texture = None;
            return;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &frame.rgba);
        if let Some(texture) = &mut self.texture {
            texture.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.texture =
                Some(ctx.load_texture("studio-preview", image, egui::TextureOptions::LINEAR));
        }
    }
    pub(super) fn preview_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Project monitor");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("FIT").small().color(MUTED));
            });
        });
        let size = egui::vec2(
            ui.available_width(),
            (ui.available_height() - 82.0).max(70.0),
        );
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 3.0, egui::Color32::from_rgb(9, 12, 16));
        if let Some(texture) = &self.texture {
            let source = texture.size_vec2();
            let scale = (rect.width() / source.x)
                .min(rect.height() / source.y)
                .max(0.0);
            ui.painter().image(
                texture.id(),
                egui::Rect::from_center_size(rect.center(), source * scale),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            let text = if !self.tools_available {
                "FFmpeg tools unavailable\nOpen Help for diagnostics"
            } else if self.total() == 0 {
                "Your next story starts here\nImport media, then add it to a track"
            } else {
                "Waiting for a decoded frame…"
            };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(15.0),
                MUTED,
            );
        }
        let total = self.total();
        let last = total.saturating_sub(1).max(0);
        ui.add_space(3.0);
        ui.add_enabled_ui(total > 0, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("|◀")
                    .on_hover_text("First frame · Home")
                    .clicked()
                {
                    self.seek_ui(0);
                }
                if ui
                    .small_button("◀")
                    .on_hover_text("Previous frame · Left")
                    .clicked()
                {
                    self.seek_ui(self.studio.playhead.saturating_sub(1));
                }
                if ui
                    .add_enabled(
                        self.tools_available,
                        egui::Button::new(if self.studio.playing { "Pause" } else { "Play" }),
                    )
                    .on_hover_text("Space")
                    .clicked()
                {
                    self.studio.toggle_playback();
                }
                if ui
                    .small_button("▶")
                    .on_hover_text("Next frame · Right")
                    .clicked()
                {
                    self.seek_ui((self.studio.playhead + 1).min(last));
                }
                if ui
                    .small_button("▶|")
                    .on_hover_text("Last frame · End")
                    .clicked()
                {
                    self.seek_ui(last);
                }
                ui.monospace(timecode(
                    self.studio.playhead,
                    self.studio.project.profile.frame_rate,
                ));
            });
            ui.horizontal(|ui| {
                let mut position = self.studio.playhead.clamp(0, last);
                let width = (ui.available_width() - 100.0).max(50.0);
                if ui
                    .add_sized(
                        [width, 18.0],
                        egui::Slider::new(&mut position, 0..=last).show_value(false),
                    )
                    .changed()
                {
                    self.seek_ui(position);
                }
                ui.small(format!("{} frames", total));
            });
        });
        if !self.studio.missing.is_empty() {
            ui.colored_label(
                AMBER,
                format!("{} missing media file(s)", self.studio.missing.len()),
            )
            .on_hover_text(
                self.studio
                    .missing
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
    }
}
