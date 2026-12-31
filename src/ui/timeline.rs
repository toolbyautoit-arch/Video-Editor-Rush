use super::{
    AMBER, DesktopApp, MUTED, PANEL, TEAL, egui,
    geometry::{TimelineGeometry, snap_frame, source_shift},
    media_bin::AssetDrop,
    preview::timecode,
};
use crate::{
    studio::Selection,
    timeline::{Clip, Edit, Frame, Project, SourceFrame, SubtitleTrack, Track, TrackKind},
};
#[path = "caption_gestures.rs"]
pub(super) mod caption_gestures;
use caption_gestures::CaptionDragSession;
#[path = "timeline_follow.rs"]
mod follow;
#[path = "track_drag.rs"]
mod track_drag;
use follow::{FollowState, Measurement, reveal_x};

#[cfg(test)]
#[path = "tests/timeline_follow.rs"]
mod timeline_follow_tests;
use egui::Color32;
const VIDEO: Color32 = Color32::from_rgb(130, 181, 255);
const AUDIO: Color32 = Color32::from_rgb(108, 201, 177);
const DIVIDER: Color32 = Color32::from_rgb(51, 56, 69);
const HEADER: f32 = 148.0;
const RULER: f32 = 27.0;
const ROW: f32 = 55.0;

fn media_track_at(project: &Project, row: usize) -> Option<&Track> {
    project.tracks.iter().rev().nth(row)
}

// Subtitle headers can edit the project. Preserve their row order and widget IDs,
// but only copy cues that can paint or receive a press in this viewport.
fn visible_subtitles(
    tracks: &[SubtitleTrack],
    g: TimelineGeometry,
    top: f32,
    bounds: egui::Rect,
) -> Vec<SubtitleTrack> {
    tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let y = top + (tracks.len() - 1 - index) as f32 * ROW;
            let mut row = SubtitleTrack {
                id: track.id.clone(),
                name: track.name.clone(),
                hidden: track.hidden,
                locked: track.locked,
                cues: Vec::new(),
            };
            if y + ROW >= bounds.top() && y <= bounds.bottom() {
                row.cues.extend(
                    track
                        .cues
                        .iter()
                        .filter(|cue| {
                            g.x(cue.start.0) <= bounds.right() && g.x(cue.end.0) >= bounds.left()
                        })
                        .cloned(),
                );
            }
            row
        })
        .collect()
}

fn clip_context_hit(rect: egui::Rect, pos: egui::Pos2) -> bool {
    (rect.left()..rect.right()).contains(&pos.x) && (rect.top()..rect.bottom()).contains(&pos.y)
}

#[test]
fn clip_context_hits_exclude_neighboring_trim_handles() {
    let left = egui::Rect::from_min_max(egui::pos2(0.0, 5.0), egui::pos2(90.0, 50.0));
    let right = left.translate(egui::vec2(90.0, 0.0));
    let hit = |x| [left, right].map(|rect| clip_context_hit(rect, egui::pos2(x, 25.0)));
    assert_eq!(hit(-1.0), [false, false]);
    assert_eq!(hit(89.0), [true, false]);
    assert_eq!(hit(90.0), [false, true]);
    assert_eq!(hit(180.0), [false, false]);
    assert!(!clip_context_hit(left, egui::pos2(89.0, 50.0)));
}

#[test]
fn timeline_only_paints_labels_for_visible_clips_and_cues() {
    let mut app = crate::ui::tests::populated();
    app.studio.add_subtitle_track();
    let track = app.studio.project.subtitle_tracks[0].id.clone();
    app.studio.add_subtitle(&track);
    let ctx = egui::Context::default();
    for (start, expected) in [(30, 2), (4000, 0)] {
        app.studio.edit(Edit::Move {
            clip: "test-clip".into(),
            track: "track-1".into(),
            start: Frame(start),
        });
        let cue = &mut app.studio.project.subtitle_tracks[0].cues[0];
        cue.text = "test caption".into();
        cue.start = Frame(start);
        cue.end = Frame(start + 90);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 480.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.timeline_ui(ui));
            },
        );
        let labels = output.shapes.iter().filter(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "clip.mp4" | "test caption"))
        });
        assert_eq!(labels.count(), expected, "start frame {start}");
    }
}

#[derive(Clone, Copy)]
pub(super) enum DragKind {
    Move,
    Left,
    Right,
}
pub(super) struct DragSession {
    delta: i64,
    origin: DragOrigin,
}

enum DragOrigin {
    Clip(Box<ClipDrag>),
    // A selection gesture or a blocked group move must not start a scrub.
    Selection,
    // The shared drag slot is the cancellation token for the egui header preview.
    Header,
}

impl DragSession {
    fn is_header(&self) -> bool {
        matches!(self.origin, DragOrigin::Header)
    }

    fn moving_clip(&self) -> bool {
        matches!(&self.origin, DragOrigin::Clip(d) if d.active && matches!(d.kind, DragKind::Move))
    }
}

struct ClipDrag {
    project: Project,
    clip: Clip,
    // Chronological, including offscreen clips. Empty for a single clip.
    group: Vec<DragMember>,
    track: String,
    kind: DragKind,
    pointer_frame: i64,
    destination: String,
    move_targets: Option<MoveTargets>,
    active: bool,
}

struct DragMember {
    id: String,
    start: i64,
    end: i64,
}

/// Indexed like the press-time project. Build once on the first snapped move,
/// not for clicks, trims or every pointer update. Never sort the actual clips.
struct MoveTargets {
    tracks: Vec<Vec<(i64, i64)>>,
}

impl MoveTargets {
    fn new(project: &Project, moving: &str, group: &[DragMember]) -> Self {
        let ids: std::collections::HashSet<_> = group.iter().map(|m| m.id.as_str()).collect();
        let tracks = project
            .tracks
            .iter()
            .map(|track| {
                let mut intervals: Vec<_> = track
                    .clips
                    .iter()
                    .filter(|c| c.id != moving && !ids.contains(c.id.as_str()))
                    .filter_map(|c| Some((c.start.0, c.end().ok()?.0)))
                    .collect();
                intervals.sort_unstable();
                intervals
            })
            .collect();
        Self { tracks }
    }

    fn other_edges(&self, dest: usize) -> impl Iterator<Item = i64> + '_ {
        self.tracks
            .iter()
            .enumerate()
            .filter(move |(i, _)| *i != dest)
            .flat_map(|(_, clips)| clips.iter().flat_map(|&(s, e)| [s, e]))
    }
}

impl ClipDrag {
    fn detaching_audio(&self) -> bool {
        self.project
            .track(&self.track)
            .is_some_and(|t| t.kind == TrackKind::Video)
            && self
                .project
                .track(&self.destination)
                .is_some_and(|t| t.kind == TrackKind::Audio)
    }

    fn move_bounds(&self) -> (i64, i64) {
        match (self.group.first(), self.group.last()) {
            (Some(first), Some(last)) => (first.start, last.end),
            _ => (self.clip.start.0, self.clip.end().unwrap().0),
        }
    }

    fn move_delta(&mut self, raw: i64, playhead: i64, zoom: f32, snap: bool) -> (i64, Option<i64>) {
        let (first, end) = self.move_bounds();
        // Clamp the whole selection once, even when the grab was on the last clip.
        let delta = raw.clamp(-first, i64::MAX - end);
        let candidate = first + delta;
        if !snap {
            return (delta, None);
        }
        // A vertical drop should stay synchronized even near other snap targets.
        if self.detaching_audio()
            && (delta == 0 || (candidate > 0 && delta.unsigned_abs() as f32 * zoom <= 8.0))
        {
            return (0, Some(first));
        }
        if candidate == 0 && !self.group.is_empty() {
            // An explicit drop at zero may insert before an occupied prefix.
            return (delta, Some(0));
        }
        match self.snap_move(candidate, end - first, playhead, zoom) {
            Some((start, guide)) => (start - first, Some(guide)),
            None => (delta, None),
        }
    }

    fn snap_move(&mut self, start: i64, dur: i64, playhead: i64, zoom: f32) -> Option<(i64, i64)> {
        let project = &self.project;
        let dest = project
            .tracks
            .iter()
            .position(|t| t.id == self.destination && !t.locked)?;
        let targets = self
            .move_targets
            .get_or_insert_with(|| MoveTargets::new(project, &self.clip.id, &self.group));
        let guides = [0, playhead]
            .into_iter()
            .chain(project.markers.iter().map(|m| m.at.0))
            .chain(targets.other_edges(dest));
        super::geometry::snap_move_start(start, dur, &targets.tracks[dest], guides, zoom)
    }
}
pub(super) struct TimelineState {
    pub zoom: f32,
    pub snapping: bool,
    pub selection_widgets: Vec<egui::Id>,
    press_modifiers: egui::Modifiers,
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
            selection_widgets: Vec::new(),
            press_modifiers: egui::Modifiers::NONE,
            drag: None,
            caption_drag: None,
            caption_capture: false,
            track_context: None,
            follow: FollowState::default(),
        }
    }
}

impl DesktopApp {
    fn group_member(&self, clip: &str) -> bool {
        self.studio.selection_count() > 1 && self.studio.is_selected(clip)
    }

    fn selection_press(&self, clip: &str, modifiers: egui::Modifiers) -> bool {
        if self.group_member(clip) {
            // Keep the existing protection for locks and attached transitions.
            !self.studio.can_cut()
        } else {
            modifiers.ctrl || modifiers.command || modifiers.shift
        }
    }

    pub(super) fn seek_ui(&mut self, frame: i64) {
        self.deferred_seek = None;
        self.studio.seek(frame);
        self.timeline.follow.request_reveal();
    }
    pub(super) fn center_playhead_ui(&mut self) {
        self.timeline.follow.request_center();
    }
    /// Call only after successful New/Open replacement, not cancelled or failed intents.
    pub(super) fn reset_timeline_view_ui(&mut self, ctx: &egui::Context) {
        self.deferred_seek = None;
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
                            modifiers,
                        } => Some((*pos, *modifiers)),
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
        for (press, modifiers) in &presses {
            // Ctrl may change between a click and a shortcut on the release frame.
            self.timeline.press_modifiers = *modifiers;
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
        let blocked = self.dialog.is_some()
            || self.pending_save.is_some()
            || self.timeline.track_context.is_some();
        let frozen = captured || blocked;
        let old_zoom = self.timeline.zoom;
        let mut fit = false;
        ui.add_enabled_ui(!frozen, |ui| {
            ui.horizontal(|ui| {
                ui.visuals_mut().selection.bg_fill = Color32::from_rgb(32, 78, 78);
                ui.visuals_mut().selection.stroke.color = TEAL;
                ui.label(egui::RichText::new("Timeline").strong().color(TEAL))
                    .on_hover_text(
                        "Ctrl+click to toggle clips or Shift+click to select a range on one track",
                    );
                ui.separator();
                ui.checkbox(&mut self.timeline.snapping, "Snap");
                if ui
                    .checkbox(&mut self.timeline.follow.enabled, "Follow playhead")
                    .changed()
                {
                    self.timeline.follow.suspended = false;
                    self.timeline.follow.reveal = self.timeline.follow.enabled;
                }
                if ui
                    .small_button("Center")
                    .on_hover_text("Center playhead without changing playback or zoom")
                    .clicked()
                {
                    self.center_playhead_ui();
                }
                if self.timeline.follow.suspended {
                    ui.colored_label(AMBER, "Follow paused")
                        .on_hover_text("Play, seek, center or enable Follow to resume");
                }
                ui.colored_label(MUTED, "Zoom");
                ui.add(
                    egui::Slider::new(&mut self.timeline.zoom, 0.08..=16.0)
                        .logarithmic(true)
                        .show_value(false),
                );
                if ui.small_button("Fit").clicked() {
                    let viewport = measured.map_or(outer_before.width(), |m| m.viewport.width());
                    self.timeline.zoom = ((viewport - HEADER).max(0.0)
                        / (self.total().max(300) as f32 + 90.0))
                        .clamp(0.08, 16.0);
                    self.timeline.follow.reveal = false;
                    self.timeline.follow.center = false;
                    fit = true;
                }
                ui.separator();
                if ui
                    .add_enabled(
                        !self.studio.saving,
                        egui::Button::new(egui::RichText::new("+ Video").color(VIDEO)).small(),
                    )
                    .clicked()
                {
                    self.studio.add_track(TrackKind::Video);
                }
                if ui
                    .add_enabled(
                        !self.studio.saving,
                        egui::Button::new(egui::RichText::new("+ Audio").color(AUDIO)).small(),
                    )
                    .clicked()
                {
                    self.studio.add_track(TrackKind::Audio);
                }
                if ui
                    .add_enabled(
                        !self.studio.saving,
                        egui::Button::new(egui::RichText::new("+ Subtitles").color(AMBER)).small(),
                    )
                    .clicked()
                {
                    self.add_subtitle_track_ui();
                }
                let count = self.studio.selection_count();
                if count > 1 && ui.available_width() > 110.0 {
                    ui.colored_label(TEAL, format!("{count} selected"));
                }
            });
        });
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
                    self.display_playhead(),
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
        let total = self.total();
        let mut width = ((total.max(300) as f32 + 90.0) * self.timeline.zoom + HEADER)
            .max(ui.available_width() - 14.0);
        // Keep the release frame on the same canvas as the last preview. Only
        // active moves can create new timeline space, never presses or trims.
        let moving = self
            .timeline
            .drag
            .as_ref()
            .is_some_and(DragSession::moving_clip);
        let dt = ui.input(|i| i.stable_dt);
        let edge_target = |m| {
            if blocked || reset_view || !down || released {
                return None;
            }
            follow::drag_scroll_x(m, pointer?.x, dt)
        };
        if moving && let Some(m) = measured {
            adjustment = edge_target(m);
            width = width.max(adjustment.unwrap_or(m.offset.x) + 2.0 * m.viewport.width());
        }
        let subtitle_rows = self.studio.project.subtitle_tracks.len();
        let height = RULER + ROW * (self.studio.project.tracks.len() + subtitle_rows) as f32;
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
            let project = &self.studio.project;
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(width, height.max(ui.available_height())),
                egui::Sense::click_and_drag(),
            );
            self.timeline.selection_widgets.clear();
            self.timeline.selection_widgets.push(response.id);
            let g = TimelineGeometry {
                origin: rect.left() + HEADER,
                pixels_per_frame: self.timeline.zoom,
            };
            let painter = ui.painter_at(rect);
            // Include the 3 pt trim hit band and minimum-width seams and captions.
            let bounds = painter.clip_rect().expand(4.0);
            painter.rect_filled(rect, 0.0, Color32::from_rgb(19, 21, 28));
            let ruler = egui::Rect::from_min_max(
                egui::pos2(g.origin, rect.top()),
                egui::pos2(rect.right(), rect.top() + RULER),
            );
            painter.rect_filled(ruler, 0.0, PANEL);
            let clock = egui::Rect::from_min_max(rect.min, ruler.left_bottom());
            painter.rect_filled(clock, 0.0, Color32::from_rgb(36, 40, 51));
            painter.text(
                clock.center(),
                egui::Align2::CENTER_CENTER,
                timecode(self.display_playhead(), project.profile.frame_rate),
                egui::FontId::monospace(13.0),
                AMBER,
            );
            painter.hline(
                rect.x_range(),
                ruler.bottom(),
                egui::Stroke::new(1.0_f32, DIVIDER),
            );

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
            let right_frame = g.frame(ui.clip_rect().right().min(rect.right()));
            let mut f = (left_frame / tick) * tick;
            while f <= right_frame {
                let x = g.x(f);
                let base = ruler.bottom();
                painter.vline(
                    x,
                    base..=rect.bottom(),
                    egui::Stroke::new(1.0_f32, Color32::from_rgb(36, 40, 50)),
                );
                painter.vline(x, base - 10.0..=base, egui::Stroke::new(1.0_f32, MUTED));
                // Keep subdivisions aligned with whole frames at high zoom.
                let divisions = if tick % 10 == 0 { 10 } else { 5 };
                for i in 1..divisions {
                    let minor = g.x(f.saturating_add(i * (tick / divisions)));
                    let length = if i * 2 == divisions { 6.0 } else { 3.0 };
                    painter.vline(
                        minor,
                        base - length..=base,
                        egui::Stroke::new(1.0_f32, Color32::from_rgb(85, 94, 113)),
                    );
                }

                painter.text(
                    egui::pos2(x + 4.0, rect.top() + 4.0),
                    egui::Align2::LEFT_TOP,
                    timecode(f, project.profile.frame_rate),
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
            let mut seam_rows = std::collections::HashMap::new();
            for (row, track) in project.tracks.iter().rev().enumerate() {
                let y = media_top + row as f32 * ROW;
                if y + ROW < bounds.top() || y > bounds.bottom() {
                    continue;
                }
                let row_rect = egui::Rect::from_min_max(
                    egui::pos2(g.origin, y),
                    egui::pos2(rect.right(), y + ROW),
                );
                let audio = track.kind == TrackKind::Audio;
                let accent = if audio { AUDIO } else { VIDEO };
                let active = self.studio.selected_track == track.id;
                if active {
                    painter.rect_filled(row_rect, 0.0, TEAL.gamma_multiply(0.07));
                } else if row % 2 == 0 {
                    painter.rect_filled(row_rect, 0.0, Color32::from_white_alpha(4));
                }
                painter.vline(
                    rect.left() + 1.5,
                    y + 5.0..=y + ROW - 5.0,
                    egui::Stroke::new(3.0_f32, if active { TEAL } else { accent }),
                );

                painter.hline(rect.x_range(), y + ROW, egui::Stroke::new(1.0_f32, DIVIDER));
                for clip in &track.clips {
                    if g.x(clip.start.0) > bounds.right() {
                        continue;
                    }
                    let Ok(duration) = clip.duration() else {
                        continue;
                    };
                    let (left, right) = g.clip_bounds(clip.start.0, duration.0);
                    let cr = egui::Rect::from_min_max(
                        egui::pos2(left, y + 5.0),
                        egui::pos2(right, y + ROW - 5.0),
                    );
                    if !cr.intersects(bounds) {
                        continue;
                    }
                    if !project.transitions.is_empty() {
                        seam_rows.insert(clip.id.as_str(), row);
                    }
                    let selected = self.studio.is_selected(&clip.id);
                    let dim = track.hidden || track.muted;
                    let color = if audio {
                        Color32::from_rgb(30, 71, 66)
                    } else {
                        Color32::from_rgb(40, 61, 93)
                    };
                    let edge = accent.gamma_multiply(if dim { 0.28 } else { 0.62 });

                    painter.rect_filled(
                        cr,
                        3.0,
                        if dim {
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
                            if selected { TEAL } else { edge },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    if cr.width() > 22.0 {
                        painter.hline(
                            cr.left() + 4.0..=cr.right() - 4.0,
                            cr.top() + 2.0,
                            egui::Stroke::new(2.0_f32, if selected { TEAL } else { edge }),
                        );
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
                            egui::FontId::proportional(12.0),
                            if dim { MUTED } else { Color32::WHITE },
                        );
                        if cr.width() > 65.0 {
                            cp.text(
                                cr.left_bottom() + egui::vec2(7.0, -6.0),
                                egui::Align2::LEFT_BOTTOM,
                                if audio {
                                    format!("{} f  Audio", duration.0)
                                } else if clip.effects.audio_muted {
                                    format!("{} f  Muted", duration.0)
                                } else {
                                    format!("{} f", duration.0)
                                },
                                egui::FontId::monospace(10.0),
                                if dim { MUTED } else { accent },
                            );
                        }
                        if selected && self.studio.selection_count() == 1 {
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
                        Selection {
                            track: track.id.clone(),
                            clip: clip.id.clone(),
                        },
                        track.locked,
                    ));
                }
            }
            // Paint explicit overlap seams after clip bodies and resolve their hits first.
            for edge in &project.transitions {
                let Some(&row) = seam_rows.get(edge.left_clip.as_str()) else {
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
                if !seam.intersects(bounds) {
                    continue;
                }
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
            let subtitles =
                visible_subtitles(&project.subtitle_tracks, g, rect.top() + RULER, bounds);
            let caption_hits = self.subtitle_rows_ui(ui, &painter, rect, g, &subtitles);
            for marker in &self.studio.project.markers {
                let x = g.x(marker.at.0);
                if x < bounds.left() || x > bounds.right() || ruler.bottom() < bounds.top() {
                    continue;
                }
                painter.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.top() + RULER)],
                    egui::Stroke::new(1.0_f32, TEAL),
                );
                painter.circle_filled(egui::pos2(x, ruler.bottom() - 4.0), 3.0, TEAL);
            }
            let x = g.x(self.display_playhead());
            painter.vline(
                x,
                rect.y_range(),
                egui::Stroke::new(4.0_f32, Color32::from_black_alpha(110)),
            );
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.5_f32, AMBER),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x - 5.0, rect.top()),
                    egui::pos2(x + 5.0, rect.top()),
                    egui::pos2(x + 5.0, rect.top() + 8.0),
                    egui::pos2(x, rect.top() + 13.0),
                    egui::pos2(x - 5.0, rect.top() + 8.0),
                ],
                AMBER,
                egui::Stroke::NONE,
            ));
            let media_hit = |pos| {
                // A neighboring trim band can extend over a narrow clip. Prefer
                // the actual body under the pointer before the extra hit area.
                hits.iter()
                    .rev()
                    .find(|(r, _, _)| clip_context_hit(*r, pos))
                    .or_else(|| {
                        hits.iter()
                            .rev()
                            .find(|(r, _, _)| r.expand2(egui::vec2(3.0, 0.0)).contains(pos))
                    })
            };
            let modifiers = presses
                .last()
                .map_or_else(|| ui.input(|i| i.modifiers), |(_, m)| *m);
            if !self.studio.saving
                && !frozen
                && let Some(pos) = response.hover_pos()
                && pos.x >= g.origin
                && !caption_hits.iter().any(|h| h.rect.contains(pos))
                && !seam_hits.iter().any(|(r, _)| r.contains(pos))
                && let Some((r, hit, false)) = media_hit(pos)
                && !self.incident_transition(&hit.clip)
            {
                let edge = (pos.x - r.left()).abs().min((pos.x - r.right()).abs()) < 7.0;
                ui.ctx()
                    .set_cursor_icon(if self.selection_press(&hit.clip, modifiers) {
                        egui::CursorIcon::PointingHand
                    } else if edge && !self.group_member(&hit.clip) {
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
                && !seam_hits.iter().any(|(r, _)| r.contains(pos))
                && !caption_hits.iter().any(|h| h.rect.contains(pos))
            {
                let row = ((pos.y - media_top) / ROW) as usize;
                if pos.x >= g.origin
                    && let Some((_, hit, _)) = hits
                        .iter()
                        .rev()
                        .find(|(r, _, _)| clip_context_hit(*r, pos))
                {
                    self.open_clip_context(&hit.track, &hit.clip, g.frame(pos.x), pos, ui.ctx());
                } else if let Some(track) = media_track_at(&self.studio.project, row) {
                    let id = track.id.clone();
                    self.open_track_context(&id, pos, ui.ctx());
                }
            }
            let context_owned = self.timeline.track_context.is_some();
            let caption_owned = self.caption_gestures(ui, rect, g, &caption_hits, &painter);
            let header_owned = self
                .timeline
                .drag
                .as_ref()
                .is_some_and(DragSession::is_header);
            if !caption_owned && !context_owned && !header_owned && !background_blocked {
                // Capture the native press before click-and-drag crosses egui's threshold.
                // Hit/mode/origin must never be re-resolved at the later motion position.
                if response.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_pressed())
                    && !self.studio.saving
                {
                    self.timeline.drag = None;
                    if let Some(press) = ui.input(|i| i.pointer.press_origin())
                        && press.x >= g.origin
                        && let Some((r, hit, locked)) = media_hit(press)
                        && !seam_hits.iter().any(|(r, _)| r.contains(press))
                    {
                        if self.selection_press(&hit.clip, modifiers) {
                            self.timeline.drag = Some(DragSession {
                                delta: 0,
                                origin: DragOrigin::Selection,
                            });
                        } else if !locked
                            && !self.incident_transition(&hit.clip)
                            && let Some((track, clip)) = self.studio.project.find_clip(&hit.clip)
                        {
                            let left = (press.x - r.left()).abs();
                            let right = (press.x - r.right()).abs();
                            let mut group = Vec::new();
                            if self.group_member(&hit.clip) {
                                for c in &track.clips {
                                    if self.studio.is_selected(&c.id) {
                                        group.push(DragMember {
                                            id: c.id.clone(),
                                            start: c.start.0,
                                            end: c.end().unwrap().0,
                                        });
                                    }
                                }
                                group.sort_unstable_by_key(|m| m.start);
                            }
                            // On very short clips both bands overlap: the nearest edge wins.
                            let kind = if group.is_empty() && left.min(right) < 7.0 {
                                if left <= right {
                                    DragKind::Left
                                } else {
                                    DragKind::Right
                                }
                            } else {
                                DragKind::Move
                            };
                            self.timeline.drag = Some(DragSession {
                                delta: 0,
                                origin: DragOrigin::Clip(Box::new(ClipDrag {
                                    // One press-time snapshot guards commit against intervening edits.
                                    project: self.studio.project.clone(),
                                    clip: clip.clone(),
                                    group,
                                    track: hit.track.clone(),
                                    destination: hit.track.clone(),
                                    kind,
                                    pointer_frame: g.frame(press.x),
                                    move_targets: None,
                                    active: false,
                                })),
                            });
                        }
                    }
                }
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(DragSession {
                        origin: DragOrigin::Clip(drag),
                        ..
                    }) = &mut self.timeline.drag
                {
                    drag.active = true;
                    if drag.group.is_empty() {
                        self.studio.select(Some(Selection {
                            track: drag.track.clone(),
                            clip: drag.clip.id.clone(),
                        }));
                    }
                    self.studio.stop_playback();
                }
                let pointer = response.interact_pointer_pos();
                if let Some(pos) = pointer {
                    if response.clicked() && pos.x >= g.origin {
                        let mut seek = true;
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
                        } else if let Some((_, hit, _)) = media_hit(pos) {
                            let modifiers = self.timeline.press_modifiers;
                            if modifiers.shift {
                                self.studio.select_range(hit.clone());
                                seek = false;
                            } else if modifiers.ctrl || modifiers.command {
                                self.studio.toggle_selection(hit.clone());
                                seek = false;
                            } else {
                                self.studio.select(Some(hit.clone()));
                            }
                        } else if pos.y >= media_top {
                            let row = ((pos.y - media_top) / ROW) as usize;
                            if let Some(t) = media_track_at(&self.studio.project, row) {
                                self.studio.selected_track = t.id.clone();
                                self.studio.select(None);
                            }
                        }
                        if seek {
                            // The end boundary is a valid insertion point after the last frame.
                            self.seek_ui(g.frame(pos.x).min(total));
                        } else {
                            ui.ctx().request_repaint();
                        }
                    }
                    if response.dragged_by(egui::PointerButton::Primary)
                        || response.drag_stopped_by(egui::PointerButton::Primary)
                    {
                        if let Some(DragSession {
                            origin: DragOrigin::Clip(drag),
                            delta,
                        }) = &mut self.timeline.drag
                        {
                            // Drag destinations and snap targets always use the full project.
                            let project = &self.studio.project;
                            *delta = g.frame(pos.x) - drag.pointer_frame;
                            let row = ((pos.y - media_top) / ROW) as usize;
                            let mut snap_guide = None;
                            if matches!(drag.kind, DragKind::Move) {
                                if pos.y >= media_top
                                    && let Some(t) = media_track_at(project, row)
                                {
                                    drag.destination.clone_from(&t.id);
                                } else {
                                    // Leaving a row must never commit its last audio preview.
                                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                                        drag.active = false;
                                    }
                                    drag.destination.clone_from(&drag.track);
                                }
                                (*delta, snap_guide) = drag.move_delta(
                                    *delta,
                                    self.studio.playhead,
                                    self.timeline.zoom,
                                    self.timeline.snapping,
                                );
                            } else if self.timeline.snapping {
                                let edge = if matches!(drag.kind, DragKind::Right) {
                                    drag.clip.end().map(|f| f.0).unwrap_or(drag.clip.start.0)
                                } else {
                                    drag.clip.start.0
                                };
                                let candidate = edge.saturating_add(*delta);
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
                                let snapped = snap_frame(
                                    candidate,
                                    &targets,
                                    (8.0 / self.timeline.zoom).ceil() as i64,
                                );
                                *delta = snapped - edge;
                                if snapped != candidate {
                                    snap_guide = Some(snapped);
                                }
                            }
                            let row = project
                                .tracks
                                .iter()
                                .rev()
                                .position(|t| t.id == drag.destination)
                                .unwrap_or(0);
                            let y = media_top + row as f32 * ROW;
                            let detach = drag.detaching_audio();
                            let paint_ghost = |start: i64, end: i64| {
                                let ghost = egui::Rect::from_min_max(
                                    egui::pos2(g.x(start), y + 3.0),
                                    egui::pos2(g.x(end), y + ROW - 3.0),
                                );
                                if ghost.intersects(bounds) {
                                    painter.rect_filled(ghost, 3.0, TEAL.gamma_multiply(0.25));
                                    painter.rect_stroke(
                                        ghost,
                                        3.0,
                                        egui::Stroke::new(2.0_f32, AMBER),
                                        egui::StrokeKind::Inside,
                                    );
                                    if detach {
                                        painter
                                            .with_clip_rect(ghost.intersect(ui.clip_rect()))
                                            .text(
                                                ghost.left_center() + egui::vec2(6.0, 0.0),
                                                egui::Align2::LEFT_CENTER,
                                                "Detach audio",
                                                egui::FontId::proportional(12.0),
                                                AUDIO,
                                            );
                                    }
                                }
                            };
                            if drag.group.is_empty() {
                                let (start, end) = drag.move_bounds();
                                match drag.kind {
                                    DragKind::Move => paint_ghost(start + *delta, end + *delta),
                                    DragKind::Left => paint_ghost(
                                        start.saturating_add(*delta).clamp(0, end - 1),
                                        end,
                                    ),
                                    DragKind::Right => paint_ghost(
                                        start,
                                        end.saturating_add(*delta).max(start + 1),
                                    ),
                                }
                            } else {
                                for member in &drag.group {
                                    paint_ghost(member.start + *delta, member.end + *delta);
                                }
                            }
                            if let Some(guide) = snap_guide {
                                let x = g.x(guide);
                                painter.vline(x, rect.y_range(), egui::Stroke::new(1.0_f32, TEAL));
                            }
                        } else if self.timeline.drag.is_none()
                            && (pos.x >= g.origin || self.timeline.follow.transaction_capture)
                        {
                            let frame = g.frame(pos.x).min(total);
                            if response.drag_stopped_by(egui::PointerButton::Primary) {
                                self.seek_ui(frame);
                            } else if frame != self.display_playhead() {
                                self.drag_seek_ui(frame);
                            }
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
            let mut select_track = None;
            let mut set_flags = None;
            let mut remove_track = None;
            for (row, track) in self.studio.project.tracks.iter().rev().enumerate() {
                let y = media_top + row as f32 * ROW;
                let header = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), y),
                    egui::vec2(HEADER - 4.0, ROW),
                );
                if !header.intersects(bounds) {
                    // Preserve the automatic IDs of subsequent header scopes while scrolling.
                    ui.skip_ahead_auto_ids(1);
                    continue;
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
                    egui::Frame::new()
                        .fill(if self.studio.selected_track == track.id {
                            Color32::from_rgb(31, 50, 55)
                        } else {
                            PANEL
                        })
                        .inner_margin(4.0)
                        .show(ui, |ui| {
                            ui.set_width(HEADER - 16.0);
                            let title = ui.selectable_label(
                                self.studio.selected_track == track.id,
                                &track.name,
                            );
                            self.timeline.selection_widgets.push(title.id);
                            if title.clicked() {
                                select_track = Some(track.id.clone());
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
                                    set_flags = Some(Edit::SetTrackFlags {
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
                                    remove_track = Some(track.id.clone());
                                }
                            });
                        });
                });
            }
            if let Some(id) = select_track {
                self.studio.selected_track = id;
                self.studio.select(None);
            }
            if let Some(edit) = set_flags {
                self.studio.edit(edit);
            }
            if let Some(id) = remove_track {
                self.remove_track(id, ui.ctx());
            }
            // Paint the reorder guide over the header widgets, even at row boundaries.
            track_drag::update(self, ui, rect, media_top, background_blocked);
            if !caption_owned
                && !context_owned
                && !background_blocked
                && let Some(payload) = response.dnd_release_payload::<AssetDrop>()
                && let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos())
                && pos.y >= media_top
                && pos.x >= g.origin
            {
                let row = ((pos.y - media_top) / ROW) as usize;
                if let Some(track) = media_track_at(&self.studio.project, row) {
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
        // Include the threshold-crossing frame even if the mouse now stays still.
        if self
            .timeline
            .drag
            .as_ref()
            .is_some_and(DragSession::moving_clip)
            && self
                .timeline
                .follow
                .measured
                .and_then(edge_target)
                .is_some()
        {
            ui.ctx().request_repaint();
        }
        if background_blocked || !down || released {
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
        let Some(DragSession {
            origin: DragOrigin::Clip(d),
            delta,
        }) = self.timeline.drag.take()
        else {
            return;
        };
        if !d.active {
            return;
        }
        if d.project != self.studio.project
            || (!d.group.is_empty()
                && (d.group.len() != self.studio.selection_count()
                    || d.group.iter().any(|m| !self.studio.is_selected(&m.id))))
        {
            self.studio.status = "Timeline changed during drag; gesture cancelled.".into();
            return;
        }
        if delta == 0 && d.track == d.destination {
            return;
        }
        match d.kind {
            DragKind::Move if d.detaching_audio() => {
                let start = Frame(d.move_bounds().0 + delta);
                let clips = if d.group.is_empty() {
                    vec![d.clip.id]
                } else {
                    d.group.into_iter().map(|m| m.id).collect()
                };
                self.studio
                    .detach_audio_to_track(d.track, clips, d.destination, start);
            }
            DragKind::Move if !d.group.is_empty() => {
                let start = Frame(d.group[0].start + delta);
                self.studio.edit(Edit::MoveClips {
                    track: d.track,
                    clips: d.group.into_iter().map(|m| m.id).collect(),
                    destination: d.destination,
                    start,
                });
            }
            DragKind::Move => self.studio.edit(Edit::Move {
                clip: d.clip.id,
                track: d.destination,
                start: Frame(d.clip.start.0.saturating_add(delta).max(0)),
            }),
            DragKind::Left | DragKind::Right => {
                let old = if matches!(d.kind, DragKind::Left) {
                    d.clip.in_frame
                } else {
                    d.clip.out_frame
                };
                let Some((num, den)) =
                    source_shift(old.num, old.den, delta, d.clip.speed.num, d.clip.speed.den)
                else {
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
                        start: Frame(d.clip.start.0.saturating_add(delta).max(0)),
                    };
                    // Batch validates each member. Extend by moving the old, shorter
                    // clip left first; contract by shortening before moving right.
                    // Thus no intermediate right edge can overlap a valid follower.
                    let edits = if delta < 0 {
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
