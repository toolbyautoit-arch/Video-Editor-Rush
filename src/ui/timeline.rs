use super::{
    AMBER, DesktopApp, MUTED, TEAL, egui,
    geometry::{TimelineGeometry, snap_frame, source_shift},
    media_bin::AssetDrop,
};
use crate::{
    studio::Selection,
    timeline::{Clip, Edit, Frame, Project, SourceFrame, TrackKind},
};
#[path = "caption_gestures.rs"]
pub(super) mod caption_gestures;
use caption_gestures::CaptionDragSession;
#[path = "timeline_follow.rs"]
mod follow;
use follow::{FollowState, Measurement, reveal_x};

#[cfg(test)]
#[path = "tests/timeline_follow.rs"]
mod timeline_follow_tests;

const HEADER: f32 = 148.0;
const RULER: f32 = 27.0;
const ROW: f32 = 55.0;
#[derive(Clone, Copy)]
pub(super) enum DragKind {
    Move,
    Left,
    Right,
}
pub(super) struct DragSession {
    project: Project,
    clip: Clip,
    track: String,
    kind: DragKind,
    pointer_frame: i64,
    delta: i64,
    destination: String,
    active: bool,
}
pub(super) struct TimelineState {
    pub zoom: f32,
    pub snapping: bool,
    pub drag: Option<DragSession>,
    pub caption_drag: Option<CaptionDragSession>,
    pub caption_capture: bool,
    pub(super) track_context: Option<super::track_context::TrackContextMenu>,
    follow: FollowState,
}
impl Default for TimelineState {
    fn default() -> Self {
        Self {
            zoom: 1.8,
            snapping: true,
            drag: None,
            caption_drag: None,
            caption_capture: false,
            track_context: None,
            follow: FollowState::default(),
        }
    }
}

impl DesktopApp {
    pub(super) fn seek_ui(&mut self, frame: i64) {
        self.studio.seek(frame);
        self.timeline.follow.request_reveal();
    }
    pub(super) fn center_playhead_ui(&mut self) {
        self.timeline.follow.request_center();
    }
    /// Call only after successful New/Open replacement, not cancelled or failed intents.
    pub(super) fn reset_timeline_view_ui(&mut self, ctx: &egui::Context) {
        let enabled = self.timeline.follow.enabled;
        if let Some(m) = self.timeline.follow.measured {
            egui::scroll_area::State::default().store(ctx, m.id);
        }
        self.timeline.drag = None;
        self.timeline.caption_drag = None;
        self.timeline.caption_capture = false;
        self.timeline.track_context = None;
        self.timeline.follow = FollowState {
            enabled,
            reset_pending: true,
            ..Default::default()
        };
        ctx.request_repaint();
    }
    pub(super) fn timeline_ui(&mut self, ui: &mut egui::Ui) {
        let background_blocked =
            self.dialog.is_some() || self.pending_save.is_some() || self.studio.saving;
        if background_blocked {
            self.cancel_timeline_gestures();
            self.timeline.track_context = None;
            ui.disable();
        }
        let secondary = ui.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
        });
        let outer_before = ui.available_rect_before_wrap();
        let (presses, down, released, pointer, horizontal_wheel) = ui.input(|i| {
            (
                i.raw
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } => Some(*pos),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.raw_scroll_delta.x != 0.0
                    || i.smooth_scroll_delta.x != 0.0
                    || (i.modifiers.shift
                        && (i.raw_scroll_delta.y != 0.0 || i.smooth_scroll_delta.y != 0.0)),
            )
        });
        let measured = self.timeline.follow.measured;
        let over_area = measured.is_some_and(|m| pointer.is_some_and(|p| m.outer.contains(p)));
        if self.studio.playing && !self.timeline.follow.was_playing {
            self.timeline.follow.suspended = false;
        }
        self.timeline.follow.was_playing = self.studio.playing;
        for press in &presses {
            if let Some(m) = measured.filter(|m| m.outer.contains(*press)) {
                self.timeline.follow.pointer_capture = true;
                // A header's own click freezes navigation, but is not a canvas transaction.
                if press.x >= m.viewport.left() - m.offset.x + HEADER {
                    self.timeline.follow.transaction_capture = true;
                }
                if !m.viewport.contains(*press) {
                    self.timeline.follow.suspended = true;
                }
            }
        }
        let kinetic = measured
            .and_then(|m| egui::scroll_area::State::load(ui.ctx(), m.id))
            .is_some_and(|s| s.velocity().x != 0.0);
        if (horizontal_wheel && over_area) || kinetic {
            self.timeline.follow.suspended = true;
        }
        if !self.timeline.follow.enabled {
            self.timeline.follow.reveal = false;
        }
        let transaction = self.timeline.follow.transaction_capture
            || self.timeline.drag.is_some()
            || self.timeline.caption_drag.is_some()
            || self.timeline.caption_capture
            || egui::DragAndDrop::has_any_payload(ui.ctx());
        let captured = self.timeline.follow.pointer_capture || transaction;
        let frozen = captured
            || self.dialog.is_some()
            || self.pending_save.is_some()
            || self.timeline.track_context.is_some();
        let old_zoom = self.timeline.zoom;
        let mut fit = false;
        ui.add_enabled_ui(!frozen, |ui| { ui.horizontal(|ui| {
ui.strong("Timeline");
            ui.separator();
            ui.checkbox(&mut self.timeline.snapping, "Snap");
if ui.checkbox(&mut self.timeline.follow.enabled, "Follow playhead").changed() {
self.timeline.follow.suspended = false;
self.timeline.follow.reveal = self.timeline.follow.enabled;
}
if ui.small_button("Center").on_hover_text("Center playhead without changing playback or zoom").clicked() {
self.center_playhead_ui();
}
if self.timeline.follow.suspended {
ui.label("Follow paused").on_hover_text("Manual horizontal navigation: Play, seek, Center or re-enable Follow to resume");
}
            ui.label("Zoom");
            ui.add(
                egui::Slider::new(&mut self.timeline.zoom, 0.08..=16.0)
                    .logarithmic(true)
                    .show_value(false),
            );
            if ui.small_button("Fit").clicked() {
                let viewport = measured.map_or(outer_before.width(), |m| m.viewport.width());
                self.timeline.zoom = ((viewport - HEADER).max(0.0) / (self.total().max(300) as f32 + 90.0)).clamp(0.08, 16.0);
                self.timeline.follow.reveal = false;
                self.timeline.follow.center = false;
                fit = true;
            }
            ui.separator();
            if ui
                .add_enabled(!self.studio.saving, egui::Button::new("+ Video").small())
                .clicked()
            {
                self.studio.add_track(TrackKind::Video);
            }
            if ui
                .add_enabled(!self.studio.saving, egui::Button::new("+ Audio").small())
                .clicked()
            {
                self.studio.add_track(TrackKind::Audio);
            }
            if ui
                .add_enabled(
                    !self.studio.saving,
                    egui::Button::new("+ Subtitles").small(),
                )
                .clicked()
            {
                self.add_subtitle_track_ui();
            }
        }); });
        let reset_view = self.timeline.follow.reset_pending;
        let mut adjustment = None;
        if !frozen
            && !reset_view
            && let Some(m) = measured
        {
            let current =
                egui::scroll_area::State::load(ui.ctx(), m.id).map_or(m.offset.x, |s| s.offset.x);
            if fit {
                adjustment = Some(0.0);
            } else if self.timeline.zoom != old_zoom {
                let left_frame = (current - HEADER) / old_zoom;
                adjustment = Some((HEADER + left_frame * self.timeline.zoom).max(0.0));
            } else if !horizontal_wheel
                && !self.timeline.follow.suspended
                && (self.timeline.follow.center
                    || (self.timeline.follow.enabled
                        && (self.studio.playing || self.timeline.follow.reveal)))
            {
                let target = reveal_x(
                    current,
                    m.viewport.width(),
                    m.content.x,
                    self.studio.playhead,
                    self.timeline.zoom,
                    self.timeline.follow.center,
                );
                if (target - current).abs() > 0.5 {
                    adjustment = Some(target);
                }
                self.timeline.follow.reveal = false;
                self.timeline.follow.center = false;
            }
        }
        let project = self.studio.project.clone();
        let tracks: Vec<_> = project.tracks.iter().rev().collect();
        let width = ((self.total().max(300) as f32 + 90.0) * self.timeline.zoom + HEADER)
            .max(ui.available_width() - 14.0);
        let subtitle_rows = project.subtitle_tracks.len();
        let height = RULER + ROW * (tracks.len() + subtitle_rows) as f32;
        let outer = ui.available_rect_before_wrap();
        let mut area = egui::ScrollArea::both()
            .id_salt("timeline-scroll")
            .animated(false)
            .auto_shrink([false, false]);
        if reset_view {
            // Resolve the same scoped ID that ScrollArea::show will use, including when
            // the old measurement was invalidated before document replacement.
            let id = ui.make_persistent_id(egui::Id::new("timeline-scroll"));
            egui::scroll_area::State::default().store(ui.ctx(), id);
            area = area.scroll_offset(egui::Vec2::ZERO);
        } else if let Some(x) = adjustment {
            area = area.horizontal_scroll_offset(x);
        }
        let output = area.show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(width, height.max(ui.available_height())),
                egui::Sense::click_and_drag(),
            );
            let g = TimelineGeometry {
                origin: rect.left() + HEADER,
                pixels_per_frame: self.timeline.zoom,
            };
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(18, 23, 29));
            let ruler = egui::Rect::from_min_max(
                egui::pos2(g.origin, rect.top()),
                egui::pos2(rect.right(), rect.top() + RULER),
            );
            painter.rect_filled(ruler, 0.0, egui::Color32::from_rgb(35, 42, 51));
            let fps = project.profile.frame_rate.num as f64 / project.profile.frame_rate.den as f64;
            let raw = (80.0 / self.timeline.zoom).ceil() as i64;
            let mut tick = 1_i64;
            for t in [
                1, 2, 5, 10, 15, 30, 60, 150, 300, 600, 1800, 3600, 9000, 18000, 54000, 108000,
            ] {
                tick = t;
                if t >= raw {
                    break;
                }
            }
            let left_frame = g.frame(ui.clip_rect().left()).max(0);
            let right_frame = g
                .frame(ui.clip_rect().right())
                .min(self.total().max(300).saturating_add(90));
            let mut f = (left_frame / tick) * tick;
            while f <= right_frame {
                let x = g.x(f);
                painter.line_segment(
                    [
                        egui::pos2(x, rect.top() + 17.0),
                        egui::pos2(x, rect.bottom()),
                    ],
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(43, 50, 59)),
                );
                painter.text(
                    egui::pos2(x + 4.0, rect.top() + 4.0),
                    egui::Align2::LEFT_TOP,
                    format!("{:.1}s", f as f64 / fps),
                    egui::FontId::monospace(10.0),
                    MUTED,
                );
                f = f.saturating_add(tick);
                if f == i64::MAX {
                    break;
                }
            }
            let media_top = rect.top() + RULER + subtitle_rows as f32 * ROW;
            let mut hits = Vec::new();
            let mut seam_hits = Vec::new();
            for (row, track) in tracks.iter().enumerate() {
                let y = media_top + row as f32 * ROW;
                let row_rect = egui::Rect::from_min_max(
                    egui::pos2(g.origin, y),
                    egui::pos2(rect.right(), y + ROW),
                );
                if self.studio.selected_track == track.id {
                    painter.rect_filled(row_rect, 0.0, egui::Color32::from_rgb(25, 37, 43));
                }
                painter.hline(
                    rect.x_range(),
                    y + ROW,
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(48, 55, 64)),
                );
                for clip in &track.clips {
                    let Ok(duration) = clip.duration() else {
                        continue;
                    };
                    let (left, right) = g.clip_bounds(clip.start.0, duration.0);
                    let cr = egui::Rect::from_min_max(
                        egui::pos2(left, y + 5.0),
                        egui::pos2(right, y + ROW - 5.0),
                    );
                    let selected = self
                        .studio
                        .selected
                        .as_ref()
                        .is_some_and(|s| s.clip == clip.id);
                    let color = if track.kind == TrackKind::Audio {
                        egui::Color32::from_rgb(71, 74, 109)
                    } else {
                        egui::Color32::from_rgb(39, 91, 98)
                    };
                    painter.rect_filled(
                        cr,
                        3.0,
                        if track.hidden || track.muted {
                            color.gamma_multiply(0.55)
                        } else {
                            color
                        },
                    );
                    painter.rect_stroke(
                        cr,
                        3.0,
                        egui::Stroke::new(
                            if selected { 2.0_f32 } else { 1.0_f32 },
                            if selected {
                                TEAL
                            } else {
                                color.gamma_multiply(1.4)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    if cr.width() > 22.0 {
                        let name = project
                            .assets
                            .get(&clip.asset_id)
                            .and_then(|a| a.path.file_name())
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| clip.asset_id.to_string());
                        let cp = painter.with_clip_rect(cr.shrink(5.0).intersect(ui.clip_rect()));
                        cp.text(
                            cr.left_top() + egui::vec2(7.0, 7.0),
                            egui::Align2::LEFT_TOP,
                            name,
                            egui::FontId::proportional(11.0),
                            egui::Color32::WHITE,
                        );
                        if cr.width() > 65.0 {
                            cp.text(
                                cr.left_bottom() + egui::vec2(7.0, -6.0),
                                egui::Align2::LEFT_BOTTOM,
                                format!("{} f", duration.0),
                                egui::FontId::monospace(10.0),
                                egui::Color32::from_gray(195),
                            );
                        }
                        if selected {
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
                    }
                    hits.push((
                        cr,
                        track.id.clone(),
                        clip.clone(),
                        track.locked || self.incident_transition(&clip.id),
                    ));
                }
            }
            // Paint explicit overlap seams after clip bodies and resolve their hits first.
            for edge in &project.transitions {
                let Some((track, _)) = project.find_clip(&edge.left_clip) else {
                    continue;
                };
                let Some(row) = tracks.iter().position(|t| t.id == track.id) else {
                    continue;
                };
                let Ok(window) = project.transition_window(&edge.id) else {
                    continue;
                };
                let y = media_top + row as f32 * ROW;
                let center = (g.x(window.start.0) + g.x(window.end.0)) * 0.5;
                let half = ((g.x(window.end.0) - g.x(window.start.0)) * 0.5).max(4.0);
                let seam = egui::Rect::from_min_max(
                    egui::pos2(center - half, y + 5.0),
                    egui::pos2(center + half, y + ROW - 5.0),
                );
                let selected = self
                    .studio
                    .selected_transition()
                    .is_some_and(|t| t.id == edge.id);
                painter.rect_filled(
                    seam,
                    2.0,
                    if selected {
                        AMBER
                    } else {
                        egui::Color32::from_rgb(151, 108, 55)
                    },
                );
                let stroke = egui::Stroke::new(
                    1.5_f32,
                    if selected {
                        egui::Color32::BLACK
                    } else {
                        AMBER
                    },
                );
                painter.line_segment([seam.left_top(), seam.right_bottom()], stroke);
                painter.line_segment([seam.left_bottom(), seam.right_top()], stroke);
                seam_hits.push((seam, edge.id.clone()));
            }
            let caption_hits =
                self.subtitle_rows_ui(ui, &painter, rect, g, &project.subtitle_tracks);
            for marker in &project.markers {
                let x = g.x(marker.at.0);
                painter.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.top() + RULER)],
                    egui::Stroke::new(2.0_f32, AMBER),
                );
            }
            let x = g.x(self.studio.playhead);
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.5_f32, AMBER),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x - 5.0, rect.top()),
                    egui::pos2(x + 5.0, rect.top()),
                    egui::pos2(x, rect.top() + 7.0),
                ],
                AMBER,
                egui::Stroke::NONE,
            ));
            if !self.studio.saving
                && !frozen
                && let Some(pos) = response.hover_pos()
                && pos.x >= g.origin
                && !caption_hits.iter().any(|h| h.rect.contains(pos))
                && !seam_hits.iter().any(|(r, _)| r.contains(pos))
                && let Some((r, _, _, false)) = hits
                    .iter()
                    .rev()
                    .find(|(r, _, _, _)| r.expand2(egui::vec2(3.0, 0.0)).contains(pos))
            {
                let edge = (pos.x - r.left()).abs().min((pos.x - r.right()).abs()) < 7.0;
                ui.ctx().set_cursor_icon(if edge {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::Grab
                });
            }
            if let Some(pos) = secondary
                && !background_blocked
                && rect.intersect(ui.clip_rect()).contains(pos)
                && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
                && pos.y >= media_top
                && !hits
                    .iter()
                    .any(|(r, _, _, _)| r.expand2(egui::vec2(3.0, 0.0)).contains(pos))
                && !seam_hits.iter().any(|(r, _)| r.contains(pos))
                && !caption_hits.iter().any(|h| h.rect.contains(pos))
            {
                let row = ((pos.y - media_top) / ROW) as usize;
                if let Some(track) = tracks.get(row) {
                    self.open_track_context(&track.id, pos, ui.ctx());
                }
            }
            let context_owned = self.timeline.track_context.is_some();
            let caption_owned = self.caption_gestures(ui, rect, g, &caption_hits, &painter);
            if !caption_owned && !context_owned && !background_blocked {
                // Capture the native press before click-and-drag crosses egui's threshold.
                // Hit/mode/origin must never be re-resolved at the later motion position.
                if response.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_pressed())
                    && !self.studio.saving
                {
                    self.timeline.drag = None;
                    if let Some(press) = ui.input(|i| i.pointer.press_origin())
                        && press.x >= g.origin
                        && let Some((r, track, clip, false)) = hits
                            .iter()
                            .rev()
                            .find(|(r, _, _, _)| r.expand2(egui::vec2(3.0, 0.0)).contains(press))
                    {
                        let left = (press.x - r.left()).abs();
                        let right = (press.x - r.right()).abs();
                        // On very short clips both bands overlap: the nearest edge wins.
                        let kind = if left.min(right) < 7.0 {
                            if left <= right {
                                DragKind::Left
                            } else {
                                DragKind::Right
                            }
                        } else {
                            DragKind::Move
                        };
                        self.timeline.drag = Some(DragSession {
                            project: project.clone(),
                            clip: clip.clone(),
                            track: track.clone(),
                            destination: track.clone(),
                            kind,
                            pointer_frame: g.frame(press.x),
                            delta: 0,
                            active: false,
                        });
                    }
                }
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(drag) = &mut self.timeline.drag
                {
                    drag.active = true;
                    self.studio.select(Some(Selection {
                        track: drag.track.clone(),
                        clip: drag.clip.id.clone(),
                    }));
                    self.studio.stop_playback();
                }
                let pointer = response.interact_pointer_pos();
                if let Some(pos) = pointer {
                    let hit = hits
                        .iter()
                        .rev()
                        .find(|(r, _, _, _)| r.expand2(egui::vec2(3.0, 0.0)).contains(pos));
                    if response.clicked() && pos.x >= g.origin {
                        if let Some((_, edge)) =
                            seam_hits.iter().rev().find(|(r, _)| r.contains(pos))
                        {
                            self.studio.select_transition(edge);
                            self.show_inspector = true;
                            self.inspector_tab = super::InspectorTab::Properties;
                        } else if let Some(hit) =
                            caption_hits.iter().rev().find(|h| h.rect.contains(pos))
                        {
                            self.studio.select_subtitle(&hit.track, &hit.cue.id);
                            self.subtitles.track = hit.track.clone();
                            self.show_inspector = true;
                            self.inspector_tab = super::InspectorTab::Properties;
                        } else if let Some((_, track, clip, _)) = hit {
                            self.studio.select(Some(Selection {
                                track: track.clone(),
                                clip: clip.id.clone(),
                            }));
                        } else if pos.y >= media_top {
                            let row = ((pos.y - media_top) / ROW) as usize;
                            if let Some(t) = tracks.get(row) {
                                self.studio.selected_track = t.id.clone();
                                self.studio.select(None);
                            }
                        }
                        self.seek_ui(g.frame(pos.x).min(self.total().saturating_sub(1).max(0)));
                    }
                    if response.dragged_by(egui::PointerButton::Primary)
                        || response.drag_stopped_by(egui::PointerButton::Primary)
                    {
                        if let Some(drag) = &mut self.timeline.drag {
                            drag.delta = g.frame(pos.x) - drag.pointer_frame;
                            let row = ((pos.y - media_top) / ROW).max(0.0) as usize;
                            if matches!(drag.kind, DragKind::Move)
                                && let Some(t) = tracks.get(row)
                            {
                                drag.destination = t.id.clone();
                            }
                            if self.timeline.snapping {
                                let mut targets = vec![0, self.studio.playhead];
                                targets.extend(project.markers.iter().map(|m| m.at.0));
                                for t in &project.tracks {
                                    for c in &t.clips {
                                        if c.id != drag.clip.id {
                                            targets.push(c.start.0);
                                            if let Ok(e) = c.end() {
                                                targets.push(e.0);
                                            }
                                        }
                                    }
                                }
                                let edge = if matches!(drag.kind, DragKind::Right) {
                                    drag.clip.end().map(|f| f.0).unwrap_or(drag.clip.start.0)
                                } else {
                                    drag.clip.start.0
                                };
                                let candidate = edge.saturating_add(drag.delta);
                                drag.delta = snap_frame(
                                    candidate,
                                    &targets,
                                    (8.0 / self.timeline.zoom).ceil() as i64,
                                ) - edge;
                            }
                            let row = tracks
                                .iter()
                                .position(|t| t.id == drag.destination)
                                .unwrap_or(0);
                            let dur = drag.clip.duration().map(|f| f.0).unwrap_or(1);
                            let (start, len) = match drag.kind {
                                DragKind::Move => {
                                    (drag.clip.start.0.saturating_add(drag.delta).max(0), dur)
                                }
                                DragKind::Left => (
                                    drag.clip.start.0.saturating_add(drag.delta).max(0),
                                    (dur - drag.delta).max(1),
                                ),
                                DragKind::Right => (drag.clip.start.0, (dur + drag.delta).max(1)),
                            };
                            let y = media_top + row as f32 * ROW;
                            let ghost = egui::Rect::from_min_max(
                                egui::pos2(g.x(start), y + 3.0),
                                egui::pos2(g.x(start + len), y + ROW - 3.0),
                            );
                            painter.rect_filled(ghost, 3.0, TEAL.gamma_multiply(0.25));
                            painter.rect_stroke(
                                ghost,
                                3.0,
                                egui::Stroke::new(2.0_f32, AMBER),
                                egui::StrokeKind::Inside,
                            );
                        } else if pos.x >= g.origin {
                            self.seek_ui(g.frame(pos.x));
                        }
                    }
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    self.commit_drag();
                } else if ui.input(|i| i.pointer.primary_released() || !i.pointer.primary_down()) {
                    // Click-only presses and cancelled captures do not create edits.
                    self.timeline.drag = None;
                }
            } // Caption ownership suppresses media activation, selection and fallback seeking.
            // Headers are genuine widgets, painted after the canvas so they own pointer input.
            for (row, track) in tracks.iter().enumerate() {
                let y = media_top + row as f32 * ROW;
                let header = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), y),
                    egui::vec2(HEADER - 4.0, ROW),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(31, 38, 46))
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.set_width(HEADER - 16.0);
                            if ui
                                .selectable_label(
                                    self.studio.selected_track == track.id,
                                    &track.name,
                                )
                                .clicked()
                            {
                                self.studio.selected_track = track.id.clone();
                                self.studio.select(None);
                            }
                            ui.horizontal(|ui| {
                                let (mut muted, mut hidden, mut locked) =
                                    (track.muted, track.hidden, track.locked);
                                ui.spacing_mut().item_spacing.x = 3.0;
                                let changed = ui
                                    .toggle_value(&mut muted, "M")
                                    .on_hover_text("Mute track audio")
                                    .changed()
                                    | ui.toggle_value(&mut hidden, "H")
                                        .on_hover_text("Hide track picture")
                                        .changed()
                                    | ui.toggle_value(&mut locked, "L")
                                        .on_hover_text("Lock track edits")
                                        .changed();
                                if changed && !self.studio.saving && !transaction {
                                    self.studio.edit(Edit::SetTrackFlags {
                                        track: track.id.clone(),
                                        muted,
                                        hidden,
                                        locked,
                                    });
                                }
                                if ui
                                    .add_enabled(
                                        track.clips.is_empty()
                                            && !locked
                                            && !self.studio.saving
                                            && !transaction,
                                        egui::Button::new("\u{00d7}").small(),
                                    )
                                    .on_hover_text("Remove empty track")
                                    .clicked()
                                {
                                    self.remove_track(track.id.clone(), ui.ctx());
                                }
                            });
                        });
                });
            }
            if !caption_owned
                && !context_owned
                && !background_blocked
                && let Some(payload) = response.dnd_release_payload::<AssetDrop>()
                && let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos())
            {
                let row = ((pos.y - media_top) / ROW).max(0.0) as usize;
                if let Some(track) = tracks.get(row)
                    && !track.locked
                    && !self.studio.saving
                {
                    self.insert_asset_at(payload.0.clone(), track.id.clone(), g.frame(pos.x));
                }
            }
        });
        self.track_context_menu_ui(ui);
        if let Some(previous) = measured
            && captured
            && adjustment.is_none()
            && previous.content == output.content_size
            && previous.viewport.size() == output.inner_rect.size()
            && (previous.offset.x - output.state.offset.x).abs() > 0.5
        {
            // Includes floating scrollbars whose handle lies inside inner_rect.
            self.timeline.follow.suspended = true;
        }
        self.timeline.follow.reset_pending = false;
        self.timeline.follow.measured = Some(Measurement {
            id: output.id,
            offset: output.state.offset,
            viewport: output.inner_rect,
            outer,
            content: output.content_size,
        });
        if !down || released {
            self.timeline.follow.pointer_capture = false;
            self.timeline.follow.transaction_capture = false;
        }
        // Only schedule work that can progress. Native input/dismissal schedules its own
        // next frame; held gestures and modal dialogs must not spin an immediate repaint.
        if !frozen
            && !self.timeline.follow.suspended
            && (self.timeline.follow.center
                || (self.timeline.follow.enabled && self.timeline.follow.reveal))
        {
            ui.ctx().request_repaint();
        }
    }
    fn commit_drag(&mut self) {
        let Some(d) = self.timeline.drag.take() else {
            return;
        };
        if !d.active {
            return;
        }
        if d.project != self.studio.project {
            self.studio.status = "Timeline changed during drag; gesture cancelled.".into();
            return;
        }
        if d.delta == 0 && d.track == d.destination {
            return;
        }
        match d.kind {
            DragKind::Move => self.studio.edit(Edit::Move {
                clip: d.clip.id,
                track: d.destination,
                start: Frame(d.clip.start.0.saturating_add(d.delta).max(0)),
            }),
            DragKind::Left | DragKind::Right => {
                let old = if matches!(d.kind, DragKind::Left) {
                    d.clip.in_frame
                } else {
                    d.clip.out_frame
                };
                let Some((num, den)) = source_shift(
                    old.num,
                    old.den,
                    d.delta,
                    d.clip.speed.num,
                    d.clip.speed.den,
                ) else {
                    self.studio.status = "Trim is outside the source range.".into();
                    return;
                };
                let shifted = SourceFrame { num, den };
                let trim = Edit::Trim {
                    clip: d.clip.id.clone(),
                    in_frame: if matches!(d.kind, DragKind::Left) {
                        shifted
                    } else {
                        d.clip.in_frame
                    },
                    out_frame: if matches!(d.kind, DragKind::Right) {
                        shifted
                    } else {
                        d.clip.out_frame
                    },
                    ripple: false,
                };
                if matches!(d.kind, DragKind::Left) {
                    let position = Edit::Move {
                        clip: d.clip.id,
                        track: d.track,
                        start: Frame(d.clip.start.0.saturating_add(d.delta).max(0)),
                    };
                    // Batch validates each member. Extend by moving the old, shorter
                    // clip left first; contract by shortening before moving right.
                    // Thus no intermediate right edge can overlap a valid follower.
                    let edits = if d.delta < 0 {
                        vec![position, trim]
                    } else {
                        vec![trim, position]
                    };
                    self.studio.edit(Edit::Batch(edits));
                } else {
                    self.studio.edit(trim);
                }
            }
        }
    }
    fn insert_asset_at(&mut self, id: crate::timeline::AssetId, track: String, start: i64) {
        self.studio.insert_asset_at(id, track, Frame(start));
    }
}
