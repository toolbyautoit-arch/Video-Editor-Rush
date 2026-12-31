use super::*;

#[derive(Clone)]
struct HeaderDrag {
    track: String,
    from: usize,
    stamp: (u64, u64),
    press: egui::Pos2,
}

pub(super) fn update(
    app: &mut DesktopApp,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    media_top: f32,
    blocked: bool,
) {
    let id = ui.make_persistent_id("media-track-drag");
    // Take the gesture each frame. Only a valid, ongoing press puts it back.
    let mut drag = ui.data_mut(|data| {
        let drag = data.get_temp::<HeaderDrag>(id);
        data.remove::<HeaderDrag>(id);
        drag
    });
    // cancel_timeline_gestures clears the shared session even without an egui context.
    // Never resurrect a discarded session from its last rendered preview.
    if app
        .timeline
        .drag
        .as_ref()
        .is_some_and(DragSession::is_header)
    {
        app.timeline.drag = None;
    } else {
        drag = None;
    }
    if blocked
        || app.studio.saving
        || !ui.is_enabled()
        || app.timeline.track_context.is_some()
        || app.timeline.drag.is_some()
        || app.timeline.caption_capture
        || egui::DragAndDrop::has_any_payload(ui.ctx())
    {
        return;
    }
    let (cancel, press, release, down, pointer) = ui.input(|i| {
        let mut cancel = !i.focused;
        let mut press = None;
        let mut release = None;
        // Raw events retain Escape even when shortcuts have consumed it.
        for event in &i.raw.events {
            match event {
                egui::Event::PointerGone
                | egui::Event::WindowFocused(false)
                | egui::Event::PointerButton {
                    button: egui::PointerButton::Secondary,
                    ..
                }
                | egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => cancel = true,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        press = Some(*pos);
                        release = None;
                    } else {
                        release = Some(*pos);
                    }
                }
                _ => {}
            }
        }
        (
            cancel,
            press,
            release,
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
        )
    });
    if cancel || (!down && release.is_none()) {
        return;
    }

    let tracks = &app.studio.project.tracks;
    let visible = rect.intersect(ui.clip_rect());
    let header_row = |pos: egui::Pos2| {
        if !visible.contains(pos)
            || pos.x >= rect.left() + HEADER - 4.0
            || pos.y < media_top
            || ui.ctx().layer_id_at(pos) != Some(ui.layer_id())
        {
            return None;
        }
        let row = ((pos.y - media_top) / ROW).floor() as usize;
        (row < tracks.len()).then_some(row)
    };
    if let Some(pos) = press {
        let Some(row) = header_row(pos) else { return };
        // The second line belongs exclusively to mute/hide/lock/remove.
        let title_y = pos.y - (media_top + row as f32 * ROW);
        let from = tracks.len() - 1 - row;
        if title_y >= 4.0 + ui.spacing().interact_size.y || tracks[from].locked {
            return;
        }
        app.timeline.follow.pointer_capture = true;
        drag = Some(HeaderDrag {
            track: tracks[from].id.clone(),
            from,
            stamp: app.studio.gesture_stamp(),
            press: pos,
        });
    }
    let Some(drag) = drag else { return };
    if !app.timeline.follow.pointer_capture
        || drag.stamp != app.studio.gesture_stamp()
        || tracks
            .get(drag.from)
            .is_none_or(|t| t.id != drag.track || t.locked)
    {
        return;
    }
    // Resolve the native release itself, never a cached preview or later mouse move.
    let threshold = ui.ctx().options(|o| o.input_options.max_click_dist);
    if let Some(pos) = release.or(pointer)
        && pos.distance(drag.press) > threshold
        && let Some(row) = header_row(pos)
    {
        let to = tracks.len() - 1 - row;
        if to != drag.from {
            if release.is_some() {
                app.studio.edit(Edit::ReorderTrack {
                    track: drag.track,
                    to,
                });
                return;
            }
            // A move up inserts above the target; a move down inserts below it.
            let edge = row + usize::from(to < drag.from);
            ui.painter_at(rect).hline(
                rect.x_range(),
                media_top + edge as f32 * ROW,
                egui::Stroke::new(2.0_f32, TEAL),
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    if release.is_none() {
        app.timeline.drag = Some(DragSession {
            origin: DragOrigin::Header,
            delta: 0,
        });
        ui.data_mut(|data| data.insert_temp(id, drag));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::TrackKind;

    struct View {
        app: DesktopApp,
        ctx: egui::Context,
        output: egui::FullOutput,
    }

    impl View {
        fn new() -> Self {
            let mut view = Self {
                app: crate::ui::tests::populated(),
                ctx: egui::Context::default(),
                output: egui::FullOutput::default(),
            };
            view.app.studio.add_track(TrackKind::Video);
            view.app.studio.add_subtitle_track();
            view.frame(vec![]);
            view.frame(vec![]);
            view
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.output = self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    self.app.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| self.app.timeline_ui(ui));
                },
            );
        }

        fn label_in(&self, text: &str, rows: std::ops::Range<f32>) -> egui::Pos2 {
            self.output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        let center = t.galley.rect.center() + t.pos.to_vec2();
                        rows.contains(&center.y).then_some(center)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing rendered {text} in {rows:?}"))
        }

        fn header(&self, index: usize) -> egui::Pos2 {
            self.label_in(
                &self.app.studio.project.tracks[index].name,
                0.0..f32::INFINITY,
            )
        }

        fn control(&self, index: usize, text: &str) -> egui::Pos2 {
            // Subtitle and media headers share H/L. Search below this media title only.
            let y = self.header(index).y;
            self.label_in(text, y..y + ROW)
        }

        fn start(&mut self, from: egui::Pos2, to: egui::Pos2) {
            self.frame(vec![egui::Event::PointerMoved(from), button(from, true)]);
            self.frame(vec![egui::Event::PointerMoved(to)]);
        }
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn both_directions_preview_then_reorder_once_in_reversed_media_rows() {
        for (from, to) in [(0, 2), (2, 0)] {
            let mut view = View::new();
            let before = view.app.studio.project.clone();
            let mut after = before.clone();
            let track = after.tracks.remove(from);
            after.tracks.insert(to, track);
            let target = view.header(to);
            let playhead = view.app.studio.playhead;
            view.start(view.header(from), target);
            assert_eq!(view.app.studio.project, before);
            assert!(view.output.shapes.iter().any(|s| matches!(
                &s.shape, egui::Shape::LineSegment { stroke, points }
                if stroke.color == TEAL && stroke.width == 2.0 && points[0].y == points[1].y
            )));
            view.frame(vec![button(target, false)]);
            assert_eq!(view.app.studio.project, after);
            assert_eq!(view.app.studio.playhead, playhead);
            view.app.studio.undo();
            assert_eq!(view.app.studio.project, before);
            view.app.studio.redo();
            assert_eq!(view.app.studio.project, after);
        }
    }

    #[test]
    fn cancel_invalid_drop_and_stale_revision_never_commit_last_preview() {
        for case in [
            "escape", "lost", "cancel", "subtitle", "same", "stale", "saving",
        ] {
            let mut view = View::new();
            let before = view.app.studio.project.clone();
            let source = view.header(0);
            let mut target = view.header(2);
            view.start(source, target);
            let mut events = vec![];
            match case {
                "escape" => events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }),
                "lost" => view.frame(vec![egui::Event::PointerGone]),
                "cancel" => view.app.cancel_timeline_gestures(),
                "subtitle" => target.y -= ROW,
                "same" => target = source,
                "stale" => {
                    view.app.studio.undo();
                    view.app.studio.redo();
                }
                "saving" => view.app.studio.saving = true,
                _ => unreachable!(),
            }
            let stamp = view.app.studio.gesture_stamp();
            events.push(button(target, false));
            view.frame(events);
            assert_eq!(view.app.studio.gesture_stamp(), stamp, "{case}");
            assert_eq!(view.app.studio.project, before, "{case}");
            assert!(view.app.timeline.drag.is_none());
        }
    }

    #[test]
    fn title_click_and_controls_stay_independent_of_drag_and_lock() {
        let mut view = View::new();
        let before = view.app.studio.project.clone();
        let bottom = view.header(0);
        let top = view.header(2);
        view.frame(vec![
            egui::Event::PointerMoved(bottom),
            button(bottom, true),
        ]);
        view.frame(vec![button(bottom, false)]);
        assert_eq!(view.app.studio.selected_track, before.tracks[0].id);
        for label in ["M", "H", "L", "\u{00d7}"] {
            view.start(view.control(2, label), bottom);
            view.frame(vec![button(bottom, false)]);
            assert_eq!(view.app.studio.project, before, "{label}");
        }
        let lock = view.control(2, "L");
        view.frame(vec![egui::Event::PointerMoved(lock), button(lock, true)]);
        view.frame(vec![button(lock, false)]);
        assert!(view.app.studio.project.tracks[2].locked);
        let locked = view.app.studio.project.clone();
        view.start(top, bottom);
        view.frame(vec![button(bottom, false)]);
        assert_eq!(view.app.studio.project, locked);
    }
}
