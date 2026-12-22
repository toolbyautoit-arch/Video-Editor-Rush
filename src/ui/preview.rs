use super::{
    DesktopApp, Dialog, MUTED,
    dialogs::PathKind,
    egui,
    media_bin::art::{self, AMBER, PANEL, TEAL},
};
use crate::timeline::Rate;
use egui::{Color32, RichText, vec2};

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
        ui.painter()
            .rect_filled(ui.available_rect_before_wrap(), 5, PANEL);
        let profile = &self.studio.project.profile;
        let rate = profile.frame_rate;
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(22., 23.), egui::Sense::hover());
            art::screen(ui.painter(), icon.center(), 0.42);
            ui.strong("Project monitor");
            let details = ui.available_width() > 200.;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("FIT").small().color(TEAL));
                if details {
                    ui.label(
                        RichText::new(format!(
                            "{} x {}   {:.2} fps",
                            profile.width,
                            profile.height,
                            rate.num as f64 / rate.den as f64
                        ))
                        .small()
                        .color(MUTED),
                    );
                }
            });
        });
        let total = self.total();
        let warning = if self.studio.missing.is_empty() {
            0.
        } else {
            24.
        };
        let size = vec2(
            ui.available_width().max(0.),
            (ui.available_height() - 58. - warning).max(1.),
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
            self.monitor_placeholder(ui, rect, total);
        }
        let last = total.saturating_sub(1).max(0);
        ui.horizontal(|ui| {
            let mut position = self.studio.playhead.clamp(0, last);
            ui.spacing_mut().slider_width = (ui.available_width() - 85.).max(20.);
            ui.visuals_mut().selection.bg_fill = TEAL;
            if ui
                .add_enabled(
                    total > 0,
                    egui::Slider::new(&mut position, 0..=last)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .changed()
            {
                self.seek_ui(position);
            }
            ui.label(
                RichText::new(format!("{total} frames"))
                    .small()
                    .color(MUTED),
            );
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let width = ui.available_width();
            let wide = width >= 390.;
            ui.label(
                RichText::new(timecode(self.studio.playhead, rate))
                    .monospace()
                    .size(if width < 290. { 11. } else { 14. })
                    .color(TEAL),
            )
            .on_hover_text("Playhead · HH:MM:SS:FF");
            if wide {
                ui.add_space(
                    (width / 2. - 92. - (ui.cursor().left() - ui.max_rect().left())).max(0.),
                );
            }
            ui.add_enabled_ui(total > 0, |ui| {
                ui.horizontal(|ui| {
                    if width >= 260. && step(ui, -2, "First frame · Home") {
                        self.seek_ui(0);
                    }
                    if step(ui, -1, "Previous frame · Left") {
                        self.seek_ui(self.studio.playhead.saturating_sub(1));
                    }
                    let playing = self.studio.playing;
                    let play = ui.add_enabled(
                        self.tools_available,
                        egui::Button::new(
                            RichText::new(if playing { "Pause" } else { "Play" })
                                .strong()
                                .color(PANEL),
                        )
                        .fill(if playing { AMBER } else { TEAL })
                        .min_size(vec2(56., 26.)),
                    );
                    if play.on_hover_text("Space").clicked() {
                        self.studio.toggle_playback();
                    }
                    if step(ui, 1, "Next frame · Right") {
                        self.seek_ui((self.studio.playhead + 1).min(last));
                    }
                    if width >= 260. && step(ui, 2, "Last frame · End") {
                        self.seek_ui(last);
                    }
                });
            });
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(timecode(total, rate))
                            .monospace()
                            .color(MUTED),
                    )
                    .on_hover_text("Project duration");
                });
            }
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

    fn monitor_placeholder(&mut self, ui: &mut egui::Ui, rect: egui::Rect, total: i64) {
        let offline = !self.tools_available;
        let (title, hint) = if offline {
            ("FFmpeg tools unavailable", "Open Help for diagnostics")
        } else if total > 0 {
            ("Waiting for a decoded frame...", "")
        } else if self.studio.project.assets.is_empty() {
            (
                "Your next story starts here",
                "Import media, then add it to a track",
            )
        } else {
            (
                "Timeline is empty",
                "Drag a source onto a track to preview it",
            )
        };
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let c = rect.center();
        let tall = rect.height() > 156.;
        if tall {
            art::screen(&p, c - vec2(0., 49.), 1.25);
        }
        let y = if tall {
            0.
        } else if rect.height() > 84. {
            -27.
        } else {
            0.
        };
        p.text(
            c + vec2(0., y),
            egui::Align2::CENTER_CENTER,
            title,
            egui::FontId::proportional(16.),
            if offline { AMBER } else { Color32::WHITE },
        );
        if rect.height() > 84. && !hint.is_empty() {
            p.text(
                c + vec2(0., y + 21.),
                egui::Align2::CENTER_CENTER,
                hint,
                egui::FontId::proportional(12.),
                MUTED,
            );
            let button = egui::Rect::from_center_size(c + vec2(0., y + 51.), vec2(122., 26.));
            let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(button));
            overlay.add_enabled_ui(
                !self.studio.saving && self.dialog.is_none() && self.pending_save.is_none(),
                |ui| {
                    if ui
                        .put(
                            button,
                            art::primary(if offline { "Open Help" } else { "Import media" }),
                        )
                        .clicked()
                    {
                        if offline {
                            self.dialog = Some(Dialog::Help);
                        } else {
                            self.open_path_dialog(PathKind::Import, None);
                        }
                    }
                },
            );
        }
    }
}
fn step(ui: &mut egui::Ui, direction: i8, label: &str) -> bool {
    let response = ui.add(egui::Button::new("").min_size(vec2(24., 26.)));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let c = response.rect.center();
    let d = direction.signum() as f32;
    let ink = if response.hovered() {
        TEAL
    } else {
        Color32::from_rgb(206, 215, 228)
    };
    let x = if direction.abs() == 2 { 5.5 } else { -5.5 };
    ui.painter()
        .line_segment([c + vec2(x * d, -5.), c + vec2(x * d, 5.)], (1.8, ink));
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-3. * d, -5.),
            c + vec2(4. * d, 0.),
            c + vec2(-3. * d, 5.),
        ],
        ink,
        egui::Stroke::NONE,
    ));
    response.on_hover_text(label).clicked()
}
