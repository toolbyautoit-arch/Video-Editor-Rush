//! Local caption transactions; ordered native events retain ownership through cancellation.
use super::{AMBER, DesktopApp, DragKind, Frame, Project, TEAL, TimelineGeometry, egui};
use crate::timeline::{Edit, SubtitleCue};

pub(in crate::ui) struct CaptionHit {
    pub rect: egui::Rect,
    pub track: String,
    pub cue: SubtitleCue,
    pub locked: bool,
}
pub(in crate::ui) struct CaptionDragSession {
    project: Project,
    stamp: (u64, u64),
    cue: SubtitleCue,
    track: String,
    kind: DragKind,
    press: egui::Pos2,
    pointer_frame: i64,
    targets: Vec<i64>,
    threshold: i64,
    editable: bool,
    pub replacement: SubtitleCue,
    active: bool,
}
impl DesktopApp {
    pub(in crate::ui) fn cancel_timeline_gestures(&mut self) {
        self.timeline.drag = None;
        self.timeline.caption_drag = None;
        // Only a physical release (or a fresh press) clears caption_capture.
    }
    fn caption_origin_valid(&self, d: &CaptionDragSession) -> bool {
        !self.studio.saving
            && self.dialog.is_none()
            && self.pending_save.is_none()
            && d.stamp == self.studio.gesture_stamp()
            && d.project == self.studio.project
            && self.studio.project.subtitle_tracks.iter().any(|t| {
                t.id == d.track && t.locked != d.editable && t.cues.iter().any(|c| c == &d.cue)
            })
    }
    pub(in crate::ui) fn guard_caption_gestures(&mut self, ctx: &egui::Context) {
        let lost = ctx.input(|i| {
            let first_pointer_end = i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some(false),
                egui::Event::PointerGone | egui::Event::WindowFocused(false) => Some(true),
                _ => None,
            });
            !i.focused || first_pointer_end == Some(true)
        });
        if lost
            || self
                .timeline
                .caption_drag
                .as_ref()
                .is_some_and(|d| !self.caption_origin_valid(d))
        {
            self.timeline.caption_drag = None;
        }
    }
    fn update_caption_pointer(&mut self, pos: egui::Pos2, g: TimelineGeometry, threshold: f32) {
        let Some(d) = self.timeline.caption_drag.as_mut() else {
            return;
        };
        if !d.editable {
            return;
        }
        if !d.active && pos.distance(d.press) > threshold {
            d.active = true;
            self.studio.select_subtitle(&d.track, &d.cue.id);
            self.subtitles.track = d.track.clone();
            self.studio.stop_playback();
        }
        if !d.active {
            return;
        }
        let mut delta = i128::from(g.signed_frame(pos.x)) - i128::from(d.pointer_frame);
        if self.timeline.snapping {
            let anchor = if matches!(d.kind, DragKind::Right) {
                d.cue.end.0
            } else {
                d.cue.start.0
            };
            let candidate = (i128::from(anchor) + delta).clamp(0, i128::from(i64::MAX)) as i64;
            delta = i128::from(super::snap_frame(candidate, &d.targets, d.threshold))
                - i128::from(anchor);
        }
        let (start, end) =
            super::super::geometry::caption_drag_bounds(d.cue.start.0, d.cue.end.0, d.kind, delta);
        d.replacement.start = Frame(start);
        d.replacement.end = Frame(end);
    }
    pub(super) fn caption_gestures(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        g: TimelineGeometry,
        hits: &[CaptionHit],
        painter: &egui::Painter,
    ) -> bool {
        self.guard_caption_gestures(ui.ctx());
        // Raw events retain Escape even if generic shortcuts consumed it before capture existed.
        let events = ui.input(|i| i.raw.events.clone());
        let threshold = ui.ctx().options(|o| o.input_options.max_click_dist);
        let mut owned = self.timeline.caption_capture;
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    if !rect.intersect(ui.clip_rect()).contains(pos) || pos.x < g.origin {
                        continue;
                    }
                    // Hit the original canonical paint rectangles, never the ghost.
                    self.timeline.caption_capture = false;
                    self.timeline.caption_drag = None;
                    if ui.ctx().layer_id_at(pos) != Some(ui.layer_id()) {
                        continue;
                    }
                    let Some(hit) = hits.iter().rev().find(|h| h.rect.contains(pos)) else {
                        continue;
                    };
                    owned = true;
                    self.timeline.caption_capture = true;
                    self.timeline.drag = None;
                    if self.studio.saving || self.dialog.is_some() || self.pending_save.is_some() {
                        continue;
                    }
                    let left = (pos.x - hit.rect.left()).abs();
                    let right = (pos.x - hit.rect.right()).abs();
                    let kind = if left.min(right) < 7.0 {
                        if left <= right {
                            DragKind::Left
                        } else {
                            DragKind::Right
                        }
                    } else {
                        DragKind::Move
                    };
                    let mut targets = vec![0, self.studio.playhead];
                    targets.extend(self.studio.project.markers.iter().map(|m| m.at.0));
                    for t in &self.studio.project.tracks {
                        for c in &t.clips {
                            targets.push(c.start.0);
                            if let Ok(end) = c.end() {
                                targets.push(end.0);
                            }
                        }
                    }
                    // Caption boundaries extend snapping for captions only, excluding self.
                    for t in &self.studio.project.subtitle_tracks {
                        for c in &t.cues {
                            if c.id != hit.cue.id {
                                targets.extend([c.start.0, c.end.0]);
                            }
                        }
                    }
                    self.timeline.caption_drag = Some(CaptionDragSession {
                        project: self.studio.project.clone(),
                        stamp: self.studio.gesture_stamp(),
                        cue: hit.cue.clone(),
                        replacement: hit.cue.clone(),
                        track: hit.track.clone(),
                        kind,
                        press: pos,
                        pointer_frame: g.signed_frame(pos.x),
                        targets,
                        threshold: (8.0 / self.timeline.zoom).ceil() as i64,
                        editable: !hit.locked,
                        active: false,
                    });
                }
                egui::Event::PointerMoved(pos) if self.timeline.caption_capture => {
                    self.update_caption_pointer(pos, g, threshold);
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } if self.timeline.caption_capture => {
                    owned = true;
                    // A release-only coordinate is authoritative, including one-frame batches.
                    self.update_caption_pointer(pos, g, threshold);
                    if let Some(d) = self.timeline.caption_drag.take()
                        && self.caption_origin_valid(&d)
                    {
                        if d.active && d.editable && d.replacement != d.cue {
                            self.studio.select_subtitle(&d.track, &d.cue.id);
                            self.studio.edit(Edit::UpdateSubtitle {
                                cue: d.cue.id,
                                replacement: d.replacement,
                            });
                        } else if !d.active && pos.distance(d.press) <= threshold {
                            self.studio.select_subtitle(&d.track, &d.cue.id);
                            self.subtitles.track = d.track;
                            self.show_inspector = true;
                            self.inspector_tab = super::super::InspectorTab::Properties;
                            self.seek_ui(g.frame(pos.x).min(self.total().saturating_sub(1).max(0)));
                        }
                    }
                    self.timeline.caption_capture = false;
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } if self.timeline.caption_capture => {
                    self.cancel_timeline_gestures();
                    // Keep ownership until physical release; suppress text/media fallthrough.
                    ui.ctx()
                        .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                }
                egui::Event::PointerGone | egui::Event::WindowFocused(false) => {
                    self.timeline.caption_drag = None;
                }
                _ => {}
            }
        }
        if let Some(d) = &self.timeline.caption_drag
            && d.active
            && let Some(row) = self
                .studio
                .project
                .subtitle_tracks
                .iter()
                .rev()
                .position(|t| t.id == d.track)
        {
            let y = rect.top() + 27.0 + row as f32 * 55.0;
            let ghost = egui::Rect::from_min_max(
                egui::pos2(g.x(d.replacement.start.0), y + 3.0),
                egui::pos2(
                    g.x(d.replacement.end.0)
                        .max(g.x(d.replacement.start.0) + 4.0),
                    y + 52.0,
                ),
            );
            painter.rect_filled(ghost, 3.0, TEAL.gamma_multiply(0.25));
            painter.rect_stroke(
                ghost,
                3.0,
                egui::Stroke::new(2.0_f32, AMBER),
                egui::StrokeKind::Inside,
            );
        }
        owned
    }
}
