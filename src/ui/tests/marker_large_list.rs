//! Post-implementation regression coverage: real egui input, no direct draft edits.
use super::{markers::Editor, *};
use crate::timeline::Marker;

const COUNT: usize = 4096;
const MAX_SCROLLS: usize = 128;

fn marker_label(chronological: usize) -> String {
    // Deliberately wraps in the list; Unicode scalar count remains below 1024.
    format!(
        "Chapter {chronological:04} — {}",
        "長い章名 café 🎬 ".repeat(10)
    )
}

fn text_shape(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
    match shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            Some(t.galley.rect.translate(t.pos.to_vec2()))
        }
        egui::Shape::Vec(children) => children.iter().find_map(|s| text_shape(s, text)),
        _ => None,
    }
}

fn visible_text(e: &Editor, text: &str) -> Option<(egui::Rect, egui::Rect)> {
    e.output.shapes.iter().find_map(|s| {
        let rect = text_shape(&s.shape, text)?;
        let center = rect.center();
        // Both coordinates matter: a painted off-scroll row is NOT a clickable row.
        (center.x >= s.clip_rect.left()
            && center.x <= s.clip_rect.right()
            && center.y >= s.clip_rect.top()
            && center.y <= s.clip_rect.bottom())
        .then_some((rect, s.clip_rect))
    })
}

fn assert_done_reachable(e: &Editor, size: egui::Vec2) {
    let (rect, clip) =
        visible_text(e, "Done").expect("Done must stay visible during list scrolling");
    assert!(clip.contains(rect.center()));
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(rect));
}

fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}

fn click_at(e: &mut Editor, pos: egui::Pos2) {
    e.frame(vec![egui::Event::PointerMoved(pos)]);
    e.frame(vec![button(pos, true)]);
    e.frame(vec![button(pos, false)]);
    e.frame(vec![]);
}

fn replace_field(e: &mut Editor, id: &str, value: &str, size: egui::Vec2) {
    // Read the actual TextEdit response, not the long text's potentially clipped galley.
    let response = e
        .ctx
        .read_response(egui::Id::new(id))
        .expect("actual TextEdit response");
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(response.rect));
    click_at(e, response.rect.center());
    e.frame(vec![
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text(value.into()),
    ]);
    e.frame(vec![]);
}

fn exercise_large_list(size: egui::Vec2, reverse: bool) {
    let mut e = Editor::new(size);
    let mut markers: Vec<_> = (0..COUNT)
        .map(|i| Marker {
            at: Frame((i as i64 + 1) * 10),
            label: marker_label(i),
        })
        .collect();
    if reverse {
        markers.reverse();
    }
    // Fixture only: avoid 4096 edits/undo snapshots or an invalid >256 Edit::Batch.
    e.app.studio.project.markers = markers;
    crate::timeline::validate(&e.app.studio.project).expect("valid maximum-size marker fixture");
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    let first_index = if reverse { COUNT - 1 } else { 0 };
    let last_index = if reverse { 0 } else { COUNT - 1 };
    let first_row = format!("#{first_index} | 10 f | {}", marker_label(0));
    let last_row = format!(
        "#{last_index} | {} f | {}",
        COUNT * 10,
        marker_label(COUNT - 1)
    );
    e.click("Timeline");
    e.click("Manage markers...");
    assert_done_reachable(&e, size);
    assert!(
        visible_text(&e, &last_row).is_none(),
        "fixture must require scrolling"
    );
    let (_, list_clip) = visible_text(&e, &first_row).expect("first chronological row visible");
    let pointer = list_clip.center();
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(pointer));

    let mut scrolls = 0;
    while visible_text(&e, &last_row).is_none() && scrolls < MAX_SCROLLS {
        e.frame(vec![
            egui::Event::PointerMoved(pointer),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -4096.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        e.frame(vec![]);
        assert_done_reachable(&e, size);
        scrolls += 1;
    }
    // Let wheel smoothing finish before reading the final click coordinate.
    // These are bounded idle frames, not a direct scroll-state mutation.
    for _ in 0..4 {
        e.frame(vec![]);
        assert_done_reachable(&e, size);
    }
    let (row, clip) = visible_text(&e, &last_row).unwrap_or_else(|| {
        panic!("last chronological row inaccessible after {scrolls}/{MAX_SCROLLS} actual wheel inputs at {size:?}, reverse={reverse}")
    });
    let center = row.center();
    assert!(
        center.x >= clip.left() && center.x <= clip.right(),
        "row center x outside clip"
    );
    assert!(
        center.y >= clip.top() && center.y <= clip.bottom(),
        "row center y outside clip"
    );
    click_at(&mut e, center);
    assert_eq!(
        e.app.studio.project, before,
        "selection must not mutate any project field"
    );
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
    let replacement_label = format!("Edited 最後の章 — {}", "café 🎬 ".repeat(20));
    let replacement_frame = (COUNT * 10 + 7) as i64;
    replace_field(&mut e, "marker-label", &replacement_label, size);
    replace_field(&mut e, "marker-frame", &replacement_frame.to_string(), size);
    assert_eq!(
        e.app.studio.project, before,
        "draft label AND frame must stay out of the full project"
    );
    assert_eq!(
        e.app.studio.gesture_stamp(),
        stamp,
        "draft input must not commit"
    );
    assert_done_reachable(&e, size);
    e.click("Apply marker");
    let mut expected = before;
    expected.markers[last_index] = Marker {
        at: Frame(replacement_frame),
        label: replacement_label,
    };
    assert_eq!(
        e.app.studio.project, expected,
        "only the original vector index may change"
    );
    let applied = e.app.studio.gesture_stamp();
    assert_eq!(
        applied,
        (stamp.0, stamp.1 + 1),
        "exactly one accepted revision"
    );
    for _ in 0..4 {
        e.frame(vec![]);
        assert_eq!(e.app.studio.project, expected);
        assert_eq!(
            e.app.studio.gesture_stamp(),
            applied,
            "idle must not reapply"
        );
        assert_done_reachable(&e, size);
    }
    e.click("Done");
    assert!(
        e.app.dialog.is_none(),
        "actual Done button must close the modal"
    );
    e.frame(vec![]);
    assert_eq!(e.app.studio.project, expected);
    assert_eq!(e.app.studio.gesture_stamp(), applied);
}

#[test]
fn maximum_marker_list_scrolls_and_edits_last_row_at_1000x760() {
    exercise_large_list(egui::vec2(1000.0, 760.0), true);
}

#[test]
fn maximum_marker_list_scrolls_and_edits_last_row_at_1280x900() {
    exercise_large_list(egui::vec2(1280.0, 900.0), false);
}
