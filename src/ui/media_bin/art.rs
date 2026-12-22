use super::egui::{self, Color32, Painter, Pos2, Rect, vec2};

pub(in crate::ui) const PANEL: Color32 = Color32::from_rgb(27, 30, 38);
pub(in crate::ui) const TEAL: Color32 = Color32::from_rgb(88, 223, 205);
pub(in crate::ui) const AMBER: Color32 = Color32::from_rgb(255, 186, 105);

pub(in crate::ui) fn primary(label: &'static str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(label).strong().color(PANEL))
        .fill(TEAL)
        .min_size(vec2(0., 23.))
}

pub(in crate::ui) fn screen(p: &Painter, c: Pos2, s: f32) {
    let at = |x, y| c + vec2(x, y) * s;
    let frame = Rect::from_center_size(c, vec2(38., 26.) * s);
    p.rect_filled(frame, 3, Color32::from_rgb(27, 57, 62));
    p.rect_stroke(frame, 3, (1.4, TEAL), egui::StrokeKind::Inside);
    p.add(egui::Shape::convex_polygon(
        vec![at(-4., -6.), at(6., 0.), at(-4., 6.)],
        TEAL,
        egui::Stroke::NONE,
    ));
    p.line_segment([at(-9., 16.), at(9., 16.)], (1.6, TEAL));
    p.circle_filled(at(14., -8.), 1.7 * s, AMBER);
}

pub(super) fn folder(p: &Painter, c: Pos2, s: f32) {
    let at = |x, y| c + vec2(x, y) * s;
    p.rect_filled(
        Rect::from_min_max(at(-21., -14.), at(20., 14.)),
        3,
        Color32::from_rgb(49, 112, 111),
    );
    p.rect_filled(
        Rect::from_min_max(at(-21., -17.), at(-5., -10.)),
        2,
        Color32::from_rgb(49, 112, 111),
    );
    p.rect_filled(Rect::from_min_max(at(-15., -10.), at(15., 6.)), 2, AMBER);
    p.add(egui::Shape::convex_polygon(
        vec![at(-17., -6.), at(24., -6.), at(20., 15.), at(-21., 15.)],
        TEAL,
        egui::Stroke::NONE,
    ));
    for (x, h) in [(-5., 2.), (-1., 6.), (3., 4.), (7., 2.)] {
        p.line_segment([at(x, 5. - h), at(x, 5. + h)], (1.7 * s, PANEL));
    }
}
