use super::{
    DesktopApp, Dialog, MUTED,
    dialogs::PathKind,
    egui,
    media_bin::art::{self, AMBER, PANEL, TEAL},
};
use crate::timeline::Rate;
use egui::{Color32, RichText, vec2};

// Opaque pixels are already premultiplied. Keep the original conversion for any alpha.
fn preview_image(size: [usize; 2], rgba: &[u8]) -> egui::ColorImage {
    if rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255) {
        egui::ColorImage::from_rgba_premultiplied(size, rgba)
    } else {
        egui::ColorImage::from_rgba_unmultiplied(size, rgba)
    }
}

#[test]
fn preview_images_preserve_opaque_and_translucent_colors() {
    for alpha in [255, 128, 0] {
        let rgba = [231, 55, 10, 255, 10, 89, 240, alpha];
        assert_eq!(
            preview_image([2, 1], &rgba).pixels,
            egui::ColorImage::from_rgba_unmultiplied([2, 1], &rgba).pixels
        );
    }
}

#[test]
fn monitor_proxy_uses_project_geometry_and_only_labels_smaller_textures() {
    let mut app = super::tests::populated();
    app.studio.project.profile.width = 1280;
    app.studio.project.profile.height = 718; // proxy rounding must not shift the picture
    let project = app.studio.project.clone();
    let ctx = egui::Context::default();
    let mut bounds = None;
    for (width, height) in [(1280, 718), (480, 270), (640, 360), (1280, 718)] {
        app.studio.preview = Some(crate::render::PreviewFrame {
            width,
            height,
            rgba: vec![255; (width * height * 4) as usize],
        });
        // Resolution can change independently of the timeline position.
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(800., 500.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.preview_ui(ui));
            },
        );
        let texture = app.texture.as_ref().unwrap();
        assert_eq!(texture.size(), [width as usize, height as usize]);
        let picture = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.texture_id == texture.id() => Some(m.calc_bounds()),
            _ => None,
        });
        let picture = picture.expect("monitor image");
        assert_eq!(picture, *bounds.get_or_insert(picture));
        let proxy = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("PROXY")));
        assert_eq!(proxy, width < 1280);
        if proxy {
            use crate::render::timeline::{ExportResolution, project_for_export};
            let export =
                project_for_export(&app.studio.project, &ExportResolution::Project).unwrap();
            assert_eq!(export, project);
        }
    }
    assert_eq!(app.studio.project, project);
}

#[test]
fn split_keeps_the_texture_and_a_changed_join_holds_it_only_while_pending() {
    for upload_first in [false, true] {
        let mut app = DesktopApp::new(None, ".".into());
        app.studio = crate::studio::Studio::monitor_fixture();
        app.tools_available = true;
        let ctx = egui::Context::default();
        let paint = |app: &mut DesktopApp| {
            ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.preview_ui(ui));
            })
        };
        paint(&mut app);
        let id = app.texture.as_ref().unwrap().id();
        app.studio.split_selected();
        if upload_first {
            let output = paint(&mut app);
            assert!(
                output
                    .textures_delta
                    .set
                    .iter()
                    .all(|(changed, _)| *changed != id)
            );
            assert_eq!(app.texture.as_ref().unwrap().id(), id);
            assert_eq!(app.texture_snapshot, app.studio.gesture_stamp());
        }
        // Delete the right half. The new last picture is a different frame.
        app.studio.select(Some(crate::studio::Selection {
            track: "track-1".into(),
            clip: app.studio.project.tracks[0].clips[1].id.clone(),
        }));
        app.studio.delete_selected(true);
        let pending = paint(&mut app);
        assert_eq!(app.texture.as_ref().unwrap().id(), id);
        assert_ne!(app.texture_snapshot, app.studio.gesture_stamp());
        assert!(
            pending
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Updating"))
        );
        app.studio.fail_monitor_request();
        paint(&mut app);
        assert!(app.texture.is_none());
    }
}

#[test]
fn monitor_proxy_drops_invalid_or_superseded_frames() {
    let mut app = super::tests::populated();
    let ctx = egui::Context::default();
    app.studio.preview = Some(crate::render::PreviewFrame {
        width: 480,
        height: 270,
        rgba: vec![255; 480 * 270 * 4],
    });
    app.update_texture(&ctx);
    assert!(app.texture.is_some());
    app.studio.add_track(crate::timeline::TrackKind::Video);
    app.update_texture(&ctx);
    app.update_texture(&ctx);
    assert!(app.texture.is_none(), "old snapshot resurfaced");
    app.studio.preview_revision += 1;
    app.update_texture(&ctx);
    assert!(app.texture.is_some());
    app.studio.preview.as_mut().unwrap().rgba.pop();
    app.update_texture(&ctx);
    assert!(app.texture.is_none());
}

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
        let unchanged = self.texture_revision == Some(self.studio.preview_revision);
        let snapshot = self.studio.gesture_stamp();
        let picture = self.studio.preview_stamp().unwrap_or(if unchanged {
            self.texture_snapshot
        } else {
            snapshot
        });
        // A new join can require a different picture. Hold the previous
        // texture only until the replacement arrives, never across documents
        // or a failed decode. Don't mark it as accepted for the new edit.
        if picture != snapshot
            && (picture.0 != snapshot.0
                || self.studio.preview.is_none()
                || !self.studio.missing.is_empty()
                || !(self.studio.preview_pending() || self.studio.playing))
        {
            self.texture_revision = Some(self.studio.preview_revision);
            self.texture_snapshot = picture;
            self.texture = None;
            return;
        }
        let same_pixels = self.studio.reused_preview_pixels()
            && self.texture_revision == Some(self.studio.preview_revision.wrapping_sub(1))
            && self.texture_snapshot.0 == snapshot.0;
        self.texture_snapshot = picture;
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
        if let Some(texture) = &mut self.texture
            && texture.size() == size
        {
            if !unchanged && !same_pixels {
                texture.set(
                    preview_image(size, &frame.rgba),
                    egui::TextureOptions::LINEAR,
                );
            }
        } else {
            self.texture = Some(ctx.load_texture(
                "studio-preview",
                preview_image(size, &frame.rgba),
                egui::TextureOptions::LINEAR,
            ));
        }
    }
    pub(super) fn preview_ui(&mut self, ui: &mut egui::Ui) {
        // The timeline and inspector run first and may have replaced the snapshot.
        self.update_texture(ui.ctx());
        ui.painter()
            .rect_filled(ui.available_rect_before_wrap(), 5, PANEL);
        let profile = &self.studio.project.profile;
        let rate = profile.frame_rate;
        let canvas = [profile.width as usize, profile.height as usize];
        let proxy = self
            .texture
            .as_ref()
            .map(egui::TextureHandle::size)
            .filter(|&[w, h]| w <= canvas[0] && h <= canvas[1] && [w, h] != canvas);
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(22., 23.), egui::Sense::hover());
            art::screen(ui.painter(), icon.center(), 0.42);
            ui.strong("Project monitor");
            if self.texture.is_some() && self.texture_snapshot != self.studio.gesture_stamp() {
                ui.label(RichText::new("Updating").small().color(MUTED));
            }
            let details = ui.available_width() > 200.;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some([w, h]) = proxy {
                    ui.label(RichText::new("PROXY").small().color(TEAL))
                        .on_hover_text(format!(
                            "{w} × {h} preview only. Export uses original media."
                        ));
                } else {
                    ui.label(RichText::new("FIT").small().color(TEAL));
                }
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
            // Fit the project canvas, not rounded proxy dimensions. Filters and
            // overlays stay in project coordinates as resolutions switch.
            let source = vec2(profile.width.max(1) as f32, profile.height.max(1) as f32);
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
            let mut position = self.display_playhead().clamp(0, last);
            ui.spacing_mut().slider_width = (ui.available_width() - 85.).max(20.);
            ui.visuals_mut().selection.bg_fill = TEAL;
            let slider = ui.add_enabled(
                total > 0,
                egui::Slider::new(&mut position, 0..=last)
                    .show_value(false)
                    .trailing_fill(true),
            );
            if slider.drag_stopped_by(egui::PointerButton::Primary) {
                // A release need not change the slider value.
                self.seek_ui(position);
            } else if slider.changed() {
                if slider.dragged_by(egui::PointerButton::Primary) {
                    self.drag_seek_ui(position);
                } else {
                    self.seek_ui(position);
                }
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
                RichText::new(timecode(self.display_playhead(), rate))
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
        // A normal seek keeps the last valid texture. Only show a small activity
        // indicator during startup or after the edit invalidated the picture.
        if !offline && total > 0 && (self.studio.preview_pending() || self.studio.playing) {
            let bounds = egui::Rect::from_center_size(rect.center(), vec2(20., 20.));
            let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
            overlay.set_clip_rect(rect.intersect(ui.clip_rect()));
            overlay.put(bounds, egui::Spinner::new().size(18.).color(TEAL));
            return;
        }
        let (title, hint) = if offline {
            ("FFmpeg tools unavailable", "Open Help for diagnostics")
        } else if total > 0 {
            ("Preview unavailable", "")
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
