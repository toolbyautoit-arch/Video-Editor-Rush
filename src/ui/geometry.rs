//! Pure, renderer-independent timeline geometry; all distances are project frames.
#[derive(Clone, Copy, Debug)]
pub(super) struct TimelineGeometry {
    pub origin: f32,
    pub pixels_per_frame: f32,
}
impl TimelineGeometry {
    pub fn x(self, frame: i64) -> f32 {
        self.origin + frame.max(0) as f32 * self.pixels_per_frame
    }
    pub fn frame(self, x: f32) -> i64 {
        self.signed_frame(x).max(0)
    }
    pub fn signed_frame(self, x: f32) -> i64 {
        ((x - self.origin) / self.pixels_per_frame.max(0.001)).round() as i64
    }
    pub fn clip_bounds(self, start: i64, duration: i64) -> (f32, f32) {
        (self.x(start), self.x(start.saturating_add(duration.max(0))))
    }
}
pub(super) fn snap_frame(candidate: i64, targets: &[i64], threshold: i64) -> i64 {
    let candidate = candidate.max(0);
    targets
        .iter()
        .copied()
        .filter(|t| *t >= 0 && t.abs_diff(candidate) <= threshold.max(0) as u64)
        .min_by_key(|t| t.abs_diff(candidate))
        .unwrap_or(candidate)
}
/// Return (new start, aligned edge) without changing the clip's duration. The
/// destination intervals are sorted by start and exclude the moving clip.
pub(super) fn snap_move_start(
    candidate: i64,
    duration: i64,
    intervals: &[(i64, i64)],
    guides: impl IntoIterator<Item = i64>,
    zoom: f32,
) -> Option<(i64, i64)> {
    if duration <= 0 || candidate < 0 {
        return None;
    }
    let radius = (14.0 / f64::from(zoom)).floor() as u64;
    let mut best = None;
    let mut free = None;
    let mut left = 0;
    // Each gap admits starts in [left, right]. Include both exterior gaps,
    // but neither the origin nor the arithmetic limit is a clip join.
    for &(next, end) in intervals.iter().chain(&[(i64::MAX, i64::MAX)]) {
        let right = next - duration;
        if left <= right {
            if (left..=right).contains(&candidate) {
                free = Some(left..=right);
            }
            for (start, guide) in [(left, left), (right, next)] {
                if guide == 0 || guide == i64::MAX {
                    continue;
                }
                let distance = start.abs_diff(candidate);
                if distance <= radius && best.is_none_or(|(d, _, _)| distance < d) {
                    best = Some((distance, start, guide));
                }
            }
        }
        // Transition overlaps occupy their union, never an interior gap.
        left = left.max(end);
        if left > candidate && left.abs_diff(candidate) > radius {
            break;
        }
    }
    if let Some((_, start, guide)) = best {
        return Some((start, guide));
    }
    // A different gap would require passing a legal join closer than the
    // fallback, so only starts inside the current gap need consideration.
    let free = free?;
    let radius = (8.0 / f64::from(zoom)).floor() as u64;
    guides
        .into_iter()
        .flat_map(|at| [(at, at), (at.saturating_sub(duration), at)])
        .filter(|(s, _)| free.contains(s) && s.abs_diff(candidate) <= radius)
        .min_by_key(|&(s, _)| (s.abs_diff(candidate), s))
}
/// Checked project-frame caption bounds; visual minimum width never affects duration.
pub(super) fn caption_drag_bounds(
    start: i64,
    end: i64,
    kind: super::timeline::DragKind,
    delta: i128,
) -> (i64, i64) {
    let (s, e) = (i128::from(start), i128::from(end));
    let max = i128::from(i64::MAX);
    let (s, e) = match kind {
        super::timeline::DragKind::Move => {
            let duration = e - s;
            let s = (s + delta).clamp(0, max - duration);
            (s, s + duration)
        }
        super::timeline::DragKind::Left => ((s + delta).clamp(0, e - 1), e),
        super::timeline::DragKind::Right => (s, (e + delta).clamp(s + 1, max)),
    };
    (s as i64, e as i64)
}
pub(super) fn source_shift(
    num: i64,
    den: u32,
    delta: i64,
    speed_num: u32,
    speed_den: u32,
) -> Option<(i64, u32)> {
    if den == 0 || speed_den == 0 {
        return None;
    }
    let n = i128::from(num) * i128::from(speed_den)
        + i128::from(delta) * i128::from(speed_num) * i128::from(den);
    let d = i128::from(den) * i128::from(speed_den);
    if n < 0 {
        return None;
    }
    let (mut a, mut b) = (n, d);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    Some((i64::try_from(n / a).ok()?, u32::try_from(d / a).ok()?))
}
pub(super) fn shortcuts_allowed(text_focus: bool, modal: bool) -> bool {
    !text_focus && !modal
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn true_positions_preserve_gaps() {
        let g = TimelineGeometry {
            origin: 160.0,
            pixels_per_frame: 2.0,
        };
        assert_eq!(g.clip_bounds(30, 60), (220.0, 340.0));
        assert_eq!(g.clip_bounds(120, 15), (400.0, 430.0));
        assert_eq!(g.frame(401.0), 121);
        assert_eq!(g.frame(0.0), 0);
    }
    #[test]
    fn snapping_is_bounded_and_nearest() {
        assert_eq!(snap_frame(98, &[0, 100, 200], 4), 100);
        assert_eq!(snap_frame(94, &[0, 100, 200], 4), 94);
        assert_eq!(snap_frame(-3, &[0, 100], 4), 0);
    }
    #[test]
    fn move_snap_both_sides_of_first_and_last_clip_including_overshoot() {
        let clips = [(100, 150)];
        let snap = |s| snap_move_start(s, 30, &clips, [], 2.0);
        for offset in [-7, -1, 0, 1, 7] {
            assert_eq!(snap(70 + offset), Some((70, 100)));
            assert_eq!(snap(150 + offset), Some((150, 150)));
        }
        for start in [62, 78, 142, 158] {
            assert_eq!(snap(start), None);
        }
        assert_eq!(snap_move_start(78, 30, &clips, [], 1.0), Some((70, 100)));
    }
    #[test]
    fn move_snap_skips_tight_gaps_and_bad_boundaries() {
        // Not enough space before the first clip or between these clips.
        let clips = [(25, 100), (125, 160)];
        assert_eq!(snap_move_start(0, 30, &clips, [0], 2.0), None);
        assert_eq!(snap_move_start(97, 30, &clips, [98, 128], 2.0), None);
        let max = i64::MAX;
        let clips = [(max - 50, max - 4)];
        assert_eq!(snap_move_start(max - 4, 8, &clips, [max], 2.0), None);
        // An explicit transition can overlap two neighbours. Only outer edges are legal.
        let clips = [(10, 90), (75, 120), (150, 190)];
        assert_eq!(snap_move_start(90, 30, &clips, [90], 2.0), None);
        assert_eq!(snap_move_start(123, 30, &clips, [], 2.0), Some((120, 120)));
    }
    #[test]
    fn move_snap_prefers_nearest_join_over_even_an_exact_guide() {
        let clips = [(20, 60), (100, 120)];
        let snap = |s| snap_move_start(s, 30, &clips, [s], 2.0);
        assert_eq!(snap(64), Some((60, 60)));
        assert_eq!(snap(65), Some((60, 60))); // stable tie: earlier position
        assert_eq!(snap(66), Some((70, 100)));
    }
    #[test]
    fn move_snap_join_stays_within_fourteen_pixels_at_fractional_frame_radii() {
        let snap = |s, zoom| snap_move_start(s, 30, &[(50, 100)], [], zoom);
        assert_eq!(snap(104, 3.0), Some((100, 100)));
        assert_eq!(snap(105, 3.0), None);
        assert_eq!(snap(100, 16.0), Some((100, 100)));
        assert_eq!(snap(101, 16.0), None);
    }
    #[test]
    fn move_snap_fallback_stays_within_eight_pixels_at_fractional_frame_radii() {
        let snap = |s, zoom| snap_move_start(s, 30, &[], [100], zoom);
        assert_eq!(snap(102, 3.0), Some((100, 100)));
        assert_eq!(snap(103, 3.0), None);
        assert_eq!(snap(100, 16.0), Some((100, 100)));
        assert_eq!(snap(101, 16.0), None);
    }
    #[test]
    fn move_snap_fallback_ties_use_earliest_start_regardless_of_guide_order() {
        for guides in [[102, 128], [128, 102]] {
            assert_eq!(snap_move_start(100, 30, &[], guides, 2.0), Some((98, 128)));
        }
    }
    #[test]
    fn move_snap_fallback_aligns_either_edge_and_preserves_eight_pixel_radius() {
        let snap = |s| snap_move_start(s, 30, &[], [0, 100, 200], 2.0);
        assert_eq!(snap(4), Some((0, 0)));
        assert_eq!(snap(96), Some((100, 100)));
        assert_eq!(snap(173), Some((170, 200)));
        assert_eq!(snap(175), None);
        assert_eq!(snap_move_start(1, 30, &[], [29], 2.0), None);
    }
    #[test]
    fn trim_preserves_fractional_source_boundaries() {
        assert_eq!(source_shift(1, 2, 3, 3, 2), Some((5, 1)));
        assert_eq!(source_shift(10, 1, -1, 1, 2), Some((19, 2)));
        assert_eq!(source_shift(0, 1, -1, 1, 1), None);
        assert_eq!(source_shift(i64::MAX, 1, 1, 1, 1), None);
    }
    #[test]
    fn caption_extreme_legal_bounds_preserve_duration_and_fixed_edges() {
        use super::super::timeline::DragKind;
        let max = i64::MAX;
        for (start, end) in [
            (0, 1),
            (0, max),
            (max - 1, max),
            (max - 100, max - 1),
            (30, 90),
        ] {
            for delta in [
                -2 * i128::from(max),
                -i128::from(max),
                -100,
                0,
                100,
                i128::from(max),
                2 * i128::from(max),
            ] {
                for kind in [DragKind::Move, DragKind::Left, DragKind::Right] {
                    let (a, b) = caption_drag_bounds(start, end, kind, delta);
                    assert!(a >= 0 && a < b);
                    match kind {
                        DragKind::Move => assert_eq!(b - a, end - start),
                        DragKind::Left => assert_eq!(b, end),
                        DragKind::Right => assert_eq!(a, start),
                    }
                }
            }
        }
        let g = TimelineGeometry {
            origin: 160.0,
            pixels_per_frame: 16.0,
        };
        assert!(g.x(max).is_finite());
        assert_eq!(g.signed_frame(f32::MAX), max);
        assert_eq!(g.signed_frame(-f32::MAX), i64::MIN);
    }
    #[test]
    fn text_focus_and_modals_own_keyboard() {
        assert!(shortcuts_allowed(false, false));
        assert!(!shortcuts_allowed(true, false));
        assert!(!shortcuts_allowed(false, true));
    }
}
