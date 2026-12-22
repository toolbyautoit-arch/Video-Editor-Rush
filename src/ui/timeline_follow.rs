//! Viewport-only navigation. Measurements always come from the actual ScrollArea output.
use super::{HEADER, egui};

#[derive(Clone, Copy)]
pub(super) struct Measurement {
    pub id: egui::Id,
    pub offset: egui::Vec2,
    pub viewport: egui::Rect,
    pub outer: egui::Rect,
    pub content: egui::Vec2,
}
pub(super) struct FollowState {
    pub enabled: bool,
    pub suspended: bool,
    pub measured: Option<Measurement>,
    pub reveal: bool,
    pub center: bool,
    pub was_playing: bool,
    pub pointer_capture: bool,
    pub transaction_capture: bool,
    pub reset_pending: bool,
}
impl Default for FollowState {
    fn default() -> Self {
        Self {
            enabled: true,
            suspended: false,
            measured: None,
            reveal: false,
            center: false,
            was_playing: false,
            pointer_capture: false,
            transaction_capture: false,
            reset_pending: false,
        }
    }
}
impl FollowState {
    pub fn request_reveal(&mut self) {
        self.suspended = false;
        self.reveal = self.enabled;
    }
    pub fn request_center(&mut self) {
        self.suspended = false;
        self.center = true;
    }
}
/// Page to 35%, or explicitly center to 50%. No Y coordinate is ever produced.
pub(super) fn reveal_x(
    offset: f32,
    viewport: f32,
    content: f32,
    frame: i64,
    zoom: f32,
    center: bool,
) -> f32 {
    let finite = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let width = finite(viewport);
    let max = (finite(content) - width).max(0.0);
    let old = finite(offset).min(max);
    if width <= 0.0 {
        return old;
    }
    let head =
        (HEADER as f64 + frame.max(0) as f64 * finite(zoom) as f64).min(f32::MAX as f64) as f32;
    let margin = 48.0_f32.min(width * 0.2);
    let target = if center {
        head - width * 0.5
    } else if head < old + margin || head >= old + width - margin {
        head - width * 0.35
    } else {
        old
    };
    target.clamp(0.0, max)
}
/// The move canvas grows with the viewport, so only the origin is a hard stop.
pub(super) fn drag_scroll_x(m: Measurement, pointer_x: f32, dt: f32) -> Option<f32> {
    let band = 48.0_f32.min(m.viewport.width() * 0.5);
    if band <= 0.0 || !pointer_x.is_finite() {
        return None;
    }
    let left = ((m.viewport.left() + band - pointer_x) / band).clamp(0.0, 1.0);
    let right = ((pointer_x - m.viewport.right() + band) / band).clamp(0.0, 1.0);
    let x = (m.offset.x + (right - left) * 900.0 * dt.clamp(0.0, 0.05)).max(0.0);
    (x.is_finite() && x != m.offset.x).then_some(x)
}
