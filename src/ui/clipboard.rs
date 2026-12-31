use super::{
    DesktopApp,
    egui::{self, Event, Key},
};

#[derive(PartialEq)]
enum EditAction {
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
}

fn edit_action(event: &Event) -> Option<EditAction> {
    // Use the modifiers at key-down, not the frame's final modifier state.
    match event {
        Event::Copy => Some(EditAction::Copy),
        Event::Cut => Some(EditAction::Cut),
        Event::Paste(_) => Some(EditAction::Paste),
        Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } if (modifiers.ctrl || modifiers.command) && !modifiers.alt => {
            match (key, modifiers.shift) {
                (Key::C, false) => Some(EditAction::Copy),
                (Key::X, false) => Some(EditAction::Cut),
                (Key::V, false) => Some(EditAction::Paste),
                (Key::Z, false) => Some(EditAction::Undo),
                (Key::Y, false) | (Key::Z, true) => Some(EditAction::Redo),
                _ => None,
            }
        }
        _ => None,
    }
}

// egui-winit 0.33.3 returns before sending V-down, even if there was
// no OS text to turn into Paste. V-up still arrives with its own modifiers.
// Keep the two edges paired across frames, including frames owned by TextEdit.
#[derive(Clone, Copy, Default)]
struct PasteChord {
    saw_press: bool,
    block_release: bool,
    clean_ctrl: bool,
}

fn command(m: egui::Modifiers) -> bool {
    (m.ctrl || m.command) && !m.shift && !m.alt
}

impl PasteChord {
    fn id() -> egui::Id {
        egui::Id::new("rush-paste-chord")
    }

    fn load(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp::<Self>(Self::id()).unwrap_or_default())
    }

    fn observe(&mut self, event: &Event) -> Option<EditAction> {
        match event {
            Event::Key {
                key: Key::V,
                pressed: false,
                modifiers,
                ..
            } => {
                let chord = std::mem::take(self);
                // Ctrl can be released before V-up. Only infer that chord from
                // an uninterrupted Ctrl frame, never from an ordinary V press.
                let released_ctrl = chord.clean_ctrl && *modifiers == egui::Modifiers::NONE;
                ((command(*modifiers) || released_ctrl) && !chord.saw_press && !chord.block_release)
                    .then_some(EditAction::Paste)
            }
            Event::Key {
                key: Key::V,
                pressed: true,
                ..
            }
            | Event::Paste(_) => {
                // Even a plain V-down disqualifies a subsequent Ctrl+V-up.
                let duplicate = std::mem::replace(&mut self.saw_press, true);
                if duplicate { None } else { edit_action(event) }
            }
            Event::Key {
                key: Key::Insert | Key::Paste,
                pressed: false,
                ..
            } => {
                // Shift+Insert and a dedicated Paste key can also emit Paste.
                *self = Self::default();
                None
            }
            Event::Key { pressed: true, .. } => {
                // Block only subsequent releases: V-up can precede Undo in this frame.
                self.block_release = true;
                edit_action(event)
            }
            _ => edit_action(event),
        }
    }
}

impl DesktopApp {
    // egui knows which widget was clicked before this pass paints the timeline.
    // Apply its selection and playhead change before a subsequent clipboard or delete action.
    pub(super) fn click_before_clipboard(&self, ctx: &egui::Context) -> bool {
        let timeline_click = ctx.interaction_snapshot(|s| {
            s.drag_stopped.is_none()
                && s.clicked
                    .is_some_and(|id| self.timeline.selection_widgets.contains(&id))
        });
        if !timeline_click
            || ctx.wants_keyboard_input()
            || self.timeline.track_context.is_some()
            || self.timeline.caption_capture
            || egui::Popup::is_any_open(ctx)
            || egui::DragAndDrop::has_any_payload(ctx)
        {
            return false;
        }
        // Preview a copy of the chord, including V-up when the OS clipboard is empty.
        let mut chord = PasteChord::load(ctx);
        ctx.input(|i| {
            let mut released = false;
            for event in &i.events {
                if released
                    && matches!(
                        event,
                        Event::Key {
                            key: Key::Delete | Key::X,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                {
                    return true;
                }
                if let Some(action) = chord.observe(event) {
                    return released
                        && matches!(
                            action,
                            EditAction::Copy | EditAction::Cut | EditAction::Paste
                        );
                }
                released |= matches!(
                    event,
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    }
                );
            }
            false
        })
    }

    // Shared by the timeline menu and shortcuts. Text focus is checked before
    // routing keyboard input; a menu invocation doesn't need keyboard focus.
    pub(super) fn clip_actions_available(&self) -> bool {
        self.dialog.is_none()
            && self.pending_save.is_none()
            && !self.studio.saving
            && self.timeline.drag.is_none()
            && self.timeline.caption_drag.is_none()
            && !self.timeline.caption_capture
    }

    pub(super) fn copy_selected_clip(&mut self) {
        if self.clip_actions_available() {
            self.studio.copy();
        }
    }

    pub(super) fn cut_selected_clip(&mut self) {
        if self.clip_actions_available() && self.studio.can_cut() {
            self.studio.cut();
        }
    }

    pub(super) fn paste_clip(&mut self) {
        if self.clip_actions_available() {
            // Studio makes room on the destination in the same undoable edit.
            self.studio.paste();
        }
    }

    pub(super) fn edit_shortcuts(&mut self, ctx: &egui::Context, keyboard: bool) {
        let history = keyboard && !self.studio.saving;
        let clipboard =
            keyboard && self.clip_actions_available() && !egui::DragAndDrop::has_any_payload(ctx);
        let mut chord = PasteChord::load(ctx);
        let mut actions = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let action = chord.observe(event);
                let enabled = match action {
                    Some(EditAction::Undo | EditAction::Redo) => history,
                    _ => clipboard,
                };
                if !enabled {
                    return true;
                }
                if let Some(action) = action {
                    actions.push(action);
                    return false;
                }
                // Consume paired paste notifications, not ordinary keys.
                !matches!(edit_action(event), Some(EditAction::Paste))
            });
            if !input.modifiers.ctrl && !input.modifiers.command {
                chord.block_release = false;
            } else if !clipboard {
                // Focus or menu ownership invalidates the entire held chord.
                chord.block_release = true;
            }
            // A V-up frame completes a chord; it cannot arm the next one.
            chord.clean_ctrl = clipboard
                && command(input.modifiers)
                && !chord.block_release
                && !input
                    .raw
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Key { .. } | Event::Paste(_)));
        });
        ctx.data_mut(|d| d.insert_temp(PasteChord::id(), chord));
        for action in actions {
            match action {
                EditAction::Copy => self.copy_selected_clip(),
                EditAction::Cut => self.cut_selected_clip(),
                EditAction::Paste => self.paste_clip(),
                EditAction::Undo | EditAction::Redo => {
                    self.cancel_timeline_gestures();
                    if action == EditAction::Undo {
                        self.studio.undo();
                    } else {
                        self.studio.redo();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        timeline::{Edit, Frame, Rate, SourceFrame, TrackKind},
        ui::{
            DesktopApp, Dialog, Intent,
            egui::{self, Event, Key},
            tests::populated,
        },
    };

    fn key(key: Key, pressed: bool, modifiers: egui::Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn ctrl(key_code: Key) -> Event {
        key(key_code, true, egui::Modifiers::CTRL)
    }

    // egui-winit reports both flags on Windows. Key events carry their own
    // modifiers, which may differ from the end-of-frame state.
    const COMMAND: egui::Modifiers = egui::Modifiers::CTRL.plus(egui::Modifiers::COMMAND);

    fn frame(
        app: &mut DesktopApp,
        ctx: &egui::Context,
        modifiers: egui::Modifiers,
        events: Vec<Event>,
    ) {
        let output = ctx.run(
            egui::RawInput {
                modifiers,
                events,
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        assert!(!output.platform_output.commands.iter().any(|cmd| matches!(
            cmd,
            egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)
        )));
    }

    fn shortcuts(app: &mut DesktopApp, events: Vec<Event>) {
        // Ctrl may already be up by the time the frame starts.
        let _ = egui::Context::default().run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
    }

    #[test]
    fn ctrl_copy_paste_preserves_clip_on_selected_track_and_uses_fresh_ids_after_undo() {
        let mut app = populated();
        app.studio.edit(Edit::Trim {
            clip: "test-clip".into(),
            in_frame: SourceFrame::integer(12),
            out_frame: SourceFrame::integer(108),
            ripple: false,
        });
        app.studio.edit(Edit::SetSpeed {
            clip: "test-clip".into(),
            speed: Rate::new(2, 1).unwrap(),
            ripple: false,
        });
        let mut effects = app.studio.selected_clip().unwrap().effects.clone();
        effects.grayscale = true;
        app.studio.set_effects(effects);
        let mut expected = app.studio.selected_clip().unwrap().clone();
        let stamp = app.studio.gesture_stamp();
        shortcuts(&mut app, vec![ctrl(Key::C)]);
        assert!(app.studio.can_paste());
        assert_eq!(app.studio.gesture_stamp(), stamp);

        app.studio.add_track(TrackKind::Video);
        let track = app.studio.selected_track.clone();
        app.studio.seek(42);
        let before = app.studio.project.clone();
        shortcuts(&mut app, vec![ctrl(Key::V), key(Key::V, false, COMMAND)]);
        let pasted = app.studio.selected_clip().unwrap();
        assert_ne!(pasted.id, expected.id);
        expected.id.clone_from(&pasted.id);
        expected.start = Frame(42);
        assert_eq!(pasted, &expected);
        assert_eq!(app.studio.selected.as_ref().unwrap().track, track);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
        shortcuts(&mut app, vec![Event::Paste("unrelated OS text".into())]);
        assert_ne!(app.studio.selected_clip().unwrap().id, expected.id);
        assert!(!app.studio.can_redo());
    }

    #[test]
    fn native_and_key_cut_close_the_gap_and_paste_is_a_separate_undo() {
        for cut in [ctrl(Key::X), Event::Cut] {
            let mut app = populated();
            app.studio.edit(Edit::Split {
                clip: "test-clip".into(),
                at: Frame(90),
                right_id: "follower".into(),
            });
            app.studio.seek(30);
            let before = app.studio.project.clone();
            shortcuts(&mut app, vec![cut]);
            let removed = app.studio.project.clone();
            assert!(removed.find_clip("test-clip").is_none());
            assert_eq!(removed.find_clip("follower").unwrap().1.start, Frame(30));
            assert!(app.studio.can_paste());
            app.paste_clip();
            let pasted = app.studio.selected_clip().unwrap();
            assert_ne!(pasted.id, "test-clip");
            assert_eq!(pasted.start, Frame(30));
            app.studio.undo();
            assert_eq!(app.studio.project, removed);
            app.studio.undo();
            assert_eq!(app.studio.project, before);
            assert_eq!(app.studio.selected_clip().unwrap().id, "test-clip");
        }
    }

    #[test]
    fn native_copy_and_paired_key_paste_dispatch_only_once() {
        let mut app = populated();
        app.studio.seek(150);
        shortcuts(
            &mut app,
            vec![Event::Copy, ctrl(Key::V), Event::Paste(String::new())],
        );
        assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
        assert_eq!(app.studio.selected_clip().unwrap().start, Frame(150));
        assert!(
            !app.studio.status.starts_with("Error:"),
            "{}",
            app.studio.status
        );
    }

    #[test]
    fn empty_os_clipboard_v_release_pastes_inside_clip_and_ctrl_z_undoes_once() {
        let mut app = populated();
        let ctx = egui::Context::default();
        let before = app.studio.project.clone();
        app.studio.seek(60);
        frame(
            &mut app,
            &ctx,
            COMMAND,
            vec![Event::Copy, key(Key::C, false, COMMAND)],
        );
        // egui-winit 0.33.3 sends neither V-down nor Paste for empty/non-text data.
        frame(&mut app, &ctx, COMMAND, vec![]);
        assert_eq!(app.studio.project, before);
        frame(
            &mut app,
            &ctx,
            egui::Modifiers::NONE,
            vec![key(Key::V, false, COMMAND)],
        );
        let mut clips: Vec<_> = app.studio.project.tracks[0].clips.iter().collect();
        clips.sort_by_key(|clip| clip.start);
        assert_eq!(clips.len(), 3, "{}", app.studio.status);
        assert_eq!(clips[0].end().unwrap(), Frame(60));
        assert_eq!(app.studio.selected_clip(), Some(clips[1]));
        assert_eq!(
            (clips[1].start, clips[1].end().unwrap()),
            (Frame(60), Frame(180))
        );
        assert_eq!(clips[2].start, Frame(180));
        frame(&mut app, &ctx, COMMAND, vec![key(Key::Z, true, COMMAND)]);
        assert_eq!(app.studio.project, before);
        assert!(app.studio.can_redo());
    }

    #[test]
    fn paste_then_undo_in_one_frame_follows_event_order() {
        for paste in [
            vec![Event::Paste("text".into()), key(Key::V, true, COMMAND)],
            vec![key(Key::V, true, COMMAND)],
            vec![], // Empty OS clipboard: egui-winit sends only V-up.
        ] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            let before = app.studio.project.clone();
            let mut events = paste;
            events.push(key(Key::V, false, COMMAND));
            events.push(key(Key::Z, true, COMMAND));
            frame(&mut app, &ctx, COMMAND, events);
            assert!(app.studio.can_redo(), "undo must follow the paste");
            assert_eq!(app.studio.project, before);
            frame(&mut app, &ctx, egui::Modifiers::NONE, vec![ctrl(Key::Y)]);
            assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
        }
    }

    #[test]
    fn empty_os_clipboard_ctrl_released_before_v_pastes_once() {
        let mut app = populated();
        let ctx = egui::Context::default();
        app.copy_selected_clip();
        app.studio.seek(150);
        let none = egui::Modifiers::NONE;
        frame(&mut app, &ctx, COMMAND, vec![]);
        frame(&mut app, &ctx, none, vec![key(Key::V, false, none)]);
        assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
        frame(&mut app, &ctx, none, vec![key(Key::V, false, none)]);
        assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
    }

    #[test]
    fn unmodified_v_up_requires_a_clean_focused_ctrl_chord() {
        let none = egui::Modifiers::NONE;
        for events in [
            vec![key(Key::V, true, none)],
            vec![key(Key::C, true, COMMAND)],
            vec![key(Key::A, true, COMMAND)],
            vec![Event::WindowFocused(false)],
        ] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            let before = app.studio.project.clone();
            frame(&mut app, &ctx, none, vec![key(Key::V, false, none)]);
            frame(&mut app, &ctx, COMMAND, vec![]);
            frame(&mut app, &ctx, COMMAND, events);
            frame(&mut app, &ctx, COMMAND, vec![]);
            frame(&mut app, &ctx, none, vec![key(Key::V, false, none)]);
            assert_eq!(app.studio.project, before);
        }
    }

    #[test]
    fn history_respects_saving_but_not_the_clipboard_drag_guard() {
        let mut app = populated();
        let ctx = egui::Context::default();
        let before = app.studio.project.clone();
        app.studio.saving = true;
        frame(&mut app, &ctx, COMMAND, vec![ctrl(Key::Z)]);
        assert_eq!(app.studio.project, before);
        app.studio.saving = false;
        app.timeline.caption_capture = true;
        frame(
            &mut app,
            &ctx,
            COMMAND,
            vec![key(Key::Z, false, COMMAND), ctrl(Key::Z)],
        );
        assert!(app.studio.project.tracks[0].clips.is_empty());
        frame(
            &mut app,
            &ctx,
            egui::Modifiers::NONE,
            vec![
                key(Key::Z, false, COMMAND),
                key(Key::Z, true, COMMAND | egui::Modifiers::SHIFT),
            ],
        );
        assert_eq!(app.studio.project, before);
    }

    #[test]
    fn native_or_key_press_and_later_release_dispatch_once_across_frames() {
        let native = Event::Paste("not the clip".into());
        let press = key(Key::V, true, COMMAND);
        for events in [
            vec![native.clone()],
            vec![press.clone()],
            vec![native.clone(), press.clone()],
            vec![press.clone(), native.clone()],
            vec![press.clone(), press],
            vec![native.clone(), native],
        ] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            for event in events {
                frame(&mut app, &ctx, COMMAND, vec![event]);
                assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
                app.studio.seek(270);
            }
            frame(&mut app, &ctx, COMMAND, vec![]);
            frame(&mut app, &ctx, COMMAND, vec![key(Key::V, false, COMMAND)]);
            assert_eq!(app.studio.project.tracks[0].clips.len(), 2);
            // A second chord with Ctrl held, but this time without clipboard text.
            frame(&mut app, &ctx, COMMAND, vec![key(Key::V, false, COMMAND)]);
            assert_eq!(app.studio.project.tracks[0].clips.len(), 3);
        }
    }

    #[test]
    fn ordinary_v_or_other_shortcut_cannot_turn_into_release_paste() {
        let none = egui::Modifiers::NONE;
        for press in [
            key(Key::V, true, none),
            key(Key::V, true, COMMAND | egui::Modifiers::SHIFT),
            key(Key::V, true, COMMAND | egui::Modifiers::ALT),
            key(Key::Y, true, COMMAND),
        ] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            let before = app.studio.project.clone();
            frame(&mut app, &ctx, COMMAND, vec![press]);
            frame(&mut app, &ctx, COMMAND, vec![key(Key::V, false, COMMAND)]);
            for mods in [
                none,
                COMMAND | egui::Modifiers::SHIFT,
                COMMAND | egui::Modifiers::ALT,
            ] {
                frame(&mut app, &ctx, none, vec![key(Key::V, false, mods)]);
            }
            assert_eq!(app.studio.project, before);
        }
    }

    #[test]
    fn text_focus_owns_the_whole_chord_even_if_it_ends_before_v_up() {
        for events in [
            vec![],
            vec![Event::Paste("text".into())],
            vec![ctrl(Key::V)],
        ] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            let before = app.studio.project.clone();
            let edit = |ctx: &egui::Context, app: &mut DesktopApp, focus: bool| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.text_edit_singleline(&mut app.search);
                    if focus {
                        response.request_focus();
                    } else {
                        response.surrender_focus();
                    }
                });
            };
            let _ = ctx.run(Default::default(), |ctx| edit(ctx, &mut app, true));
            let expected = if matches!(events.first(), Some(Event::Paste(_))) {
                "text"
            } else {
                ""
            };
            let _ = ctx.run(
                egui::RawInput {
                    modifiers: COMMAND,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert!(ctx.wants_keyboard_input());
                    app.shortcuts(ctx);
                    edit(ctx, &mut app, false);
                },
            );
            assert_eq!(app.search, expected);
            assert!(!ctx.wants_keyboard_input());
            frame(&mut app, &ctx, COMMAND, vec![key(Key::V, false, COMMAND)]);
            assert_eq!(app.studio.project, before);
        }
    }

    #[test]
    fn modal_and_open_menus_do_not_leak_clipboard_events_to_the_timeline() {
        for guard in ["dialog", "edit-menu", "clip-menu", "lost-focus"] {
            let mut app = populated();
            let ctx = egui::Context::default();
            app.copy_selected_clip();
            app.studio.seek(150);
            let before = app.studio.project.clone();
            let mut events = vec![Event::Paste("text".into())];
            match guard {
                "dialog" => app.dialog = Some(Dialog::Help),
                "edit-menu" => egui::Popup::open_id(&ctx, egui::Id::new("menu")),
                "clip-menu" => {
                    app.open_clip_context("track-1", "test-clip", 42, egui::Pos2::ZERO, &ctx)
                }
                "lost-focus" => events.push(Event::WindowFocused(false)),
                _ => unreachable!(),
            }
            frame(&mut app, &ctx, COMMAND, events);
            assert_eq!(app.studio.project, before, "{guard}");
            assert!(ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_)))));
            app.dialog = None;
            app.timeline.track_context = None;
            egui::Popup::close_all(&ctx);
            frame(&mut app, &ctx, COMMAND, vec![key(Key::V, false, COMMAND)]);
            assert_eq!(app.studio.project, before, "{guard}");
        }
    }

    #[test]
    fn short_gap_paste_moves_only_the_missing_room_in_one_undo() {
        let mut app = populated();
        let ctx = egui::Context::default();
        let before = app.studio.project.clone();
        frame(&mut app, &ctx, COMMAND, vec![Event::Copy]);
        app.studio.seek(0);
        frame(&mut app, &ctx, COMMAND, vec![Event::Paste("text".into())]);
        let mut clips: Vec<_> = app.studio.project.tracks[0].clips.iter().collect();
        clips.sort_by_key(|clip| clip.start);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].start, Frame(0));
        assert_eq!(clips[0].end().unwrap(), Frame(120));
        assert_eq!(app.studio.selected_clip(), Some(clips[0]));
        assert_eq!(clips[1].id, "test-clip");
        assert_eq!(clips[1].start, Frame(120));
        assert_eq!(app.studio.project.tracks[1], before.tracks[1]);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
    }

    #[test]
    fn incompatible_and_locked_destinations_never_modify_the_timeline() {
        let mut app = populated();
        app.copy_selected_clip();
        let before = app.studio.project.clone();
        let stamp = app.studio.gesture_stamp();
        app.studio.selected_track = "track-2".into();
        app.paste_clip();
        assert_eq!(app.studio.project, before);
        assert_eq!(app.studio.gesture_stamp(), stamp);
        app.studio.selected_track = "track-1".into();
        app.studio.edit(Edit::SetTrackFlags {
            track: "track-1".into(),
            muted: false,
            hidden: false,
            locked: true,
        });
        app.studio.seek(150);
        let locked = app.studio.gesture_stamp();
        app.cut_selected_clip();
        app.paste_clip();
        assert_eq!(app.studio.gesture_stamp(), locked);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
    }

    #[test]
    fn modal_pending_save_and_text_focus_leave_clipboard_events_to_the_owner() {
        let mut app = populated();
        let before = app.studio.project.clone();
        app.dialog = Some(Dialog::Help);
        shortcuts(&mut app, vec![Event::Copy, ctrl(Key::X)]);
        app.cut_selected_clip();
        app.dialog = None;
        app.pending_save = Some(Intent::New);
        app.copy_selected_clip();
        shortcuts(&mut app, vec![Event::Cut]);
        app.pending_save = None;
        assert!(!app.studio.can_paste());
        assert_eq!(app.studio.project, before);

        app.copy_selected_clip();
        app.studio.seek(150);
        app.studio.saving = true;
        app.cut_selected_clip();
        app.paste_clip();
        app.studio.saving = false;
        assert_eq!(app.studio.project, before);
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.text_edit_singleline(&mut app.search).request_focus();
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![Event::Cut, Event::Paste("text".into())]);
        assert_eq!(app.search, "text");
        assert_eq!(app.studio.project, before);
    }
}
