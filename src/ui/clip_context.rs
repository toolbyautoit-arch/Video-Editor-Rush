//! Clip actions use the captured media ID. Copy, Cut and Ripple include its selected group.
use super::{AMBER, ClipDraft, DesktopApp, egui};

#[derive(Clone, Copy)]
enum ClipAction {
    Split,
    Copy,
    Cut,
    Paste,
    DetachAudio,
    Lift,
    Ripple,
}

impl DesktopApp {
    pub(super) fn clip_context_actions_ui(&mut self, ui: &mut egui::Ui, draft: &ClipDraft) {
        use ClipAction::*;
        // Resolve again on every frame, including the release that activates a button.
        let target = &draft.selection;
        let track = self.studio.project.track(&target.track);
        let clip = track.and_then(|t| t.clips.iter().find(|c| c.id == target.clip));
        let fresh = self.studio.gesture_stamp() == draft.stamp && clip.is_some();
        let unlocked = fresh && track.is_some_and(|t| !t.locked);
        let count = self.studio.selection_count();
        let group = count > 1 && self.studio.is_selected(&target.clip);
        let editable = unlocked && !group && !self.incident_transition(&target.clip);
        let cut = editable || (fresh && group && self.studio.can_cut());
        let split = editable
            && clip.is_some_and(|c| {
                c.start.0 < draft.frame && c.end().is_ok_and(|end| draft.frame < end.0)
            });
        let detach = editable && self.studio.project.can_detach_audio(&target.clip);
        if group {
            ui.strong(format!("{count} clips selected"));
        }
        for (action, label, enabled) in [
            (Split, "Split at click", split),
            (Copy, "Copy", fresh),
            (Cut, "Cut", cut),
            (
                Paste,
                "Paste at playhead",
                unlocked && self.clip_actions_available() && self.studio.can_paste(),
            ),
            (DetachAudio, "Detach audio", detach),
            (Ripple, "Ripple delete", cut),
            (Lift, "Lift", editable),
        ] {
            if matches!(action, Copy | DetachAudio | Ripple) {
                ui.separator();
            }
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() && enabled {
                ui.close();
                self.cancel_timeline_gestures();
                // Paste uses only a destination track. Selecting its anchor would
                // discard the inspector selection even when Studio rejects the edit.
                if !group && !matches!(action, Paste) {
                    self.studio.select(Some(target.clone()));
                }
                match action {
                    Split => {
                        self.seek_ui(draft.frame);
                        self.studio.split_selected();
                    }
                    Copy => self.copy_selected_clip(),
                    Cut => self.cut_selected_clip(),
                    Paste => self.studio.paste_to_track(target.track.clone()),
                    DetachAudio => self.studio.detach_audio(),
                    Lift => self.studio.delete_selected(false),
                    Ripple => self.studio.delete_selected(true),
                }
                return;
            }
        }
        if !fresh {
            ui.colored_label(AMBER, "Timeline changed; reopen this menu.");
        } else if !unlocked {
            ui.small("Unlock the track to edit clips.");
        } else if group {
            if !cut {
                ui.small("Remove crossfades before cutting these clips.");
            }
            ui.small("Select one clip to edit it individually.");
        } else if !editable {
            ui.small("Remove the transition to edit this clip.");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        timeline::{AudioInfo, Edit, Frame, Rate, TrackKind, Transition, TransitionKind},
        ui::{DesktopApp, Dialog, Intent, egui, tests::populated},
    };

    // Exercise the popup itself without depending on timeline row layout or toolbar labels.
    fn render(
        app: &mut DesktopApp,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.track_context_menu_ui(ui));
            },
        )
    }

    fn open(app: &mut DesktopApp, frame: i64) -> egui::Context {
        let ctx = egui::Context::default();
        app.open_clip_context("track-1", "test-clip", frame, egui::pos2(40.0, 40.0), &ctx);
        render(app, &ctx, vec![]);
        assert!(app.timeline.track_context.is_some());
        ctx
    }

    fn position(app: &mut DesktopApp, ctx: &egui::Context, label: &str) -> egui::Pos2 {
        fn center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(v) => v.iter().find_map(|shape| center(shape, label)),
                _ => None,
            }
        }
        render(app, ctx, vec![])
            .shapes
            .iter()
            .find_map(|s| center(&s.shape, label))
            .unwrap_or_else(|| panic!("missing clip action: {label}"))
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn click(app: &mut DesktopApp, ctx: &egui::Context, label: &str) {
        let pos = position(app, ctx, label);
        for pressed in [true, false] {
            render(
                app,
                ctx,
                vec![egui::Event::PointerMoved(pos), button(pos, pressed)],
            );
        }
    }

    #[test]
    fn invalid_target_busy_timeline_and_escape_cannot_activate_a_clip() {
        let mut app = populated();
        let ctx = egui::Context::default();
        app.studio.select(None);
        app.open_clip_context("track-2", "test-clip", 70, egui::Pos2::ZERO, &ctx);
        assert!(app.timeline.track_context.is_none());
        app.timeline.caption_capture = true;
        app.open_clip_context("track-1", "test-clip", 70, egui::Pos2::ZERO, &ctx);
        assert!(app.timeline.track_context.is_none());
        app.timeline.caption_capture = false;
        let ctx = open(&mut app, 70);
        let pos = position(&mut app, &ctx, "Split at click");
        render(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        render(
            &mut app,
            &ctx,
            vec![
                button(pos, false),
                egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(app.timeline.track_context.is_none());
        assert!(app.studio.selected.is_none());
        assert_eq!(app.studio.playhead, 0);
    }

    #[test]
    fn cut_rechecks_guards_on_release() {
        for guard in [
            "saving", "pending", "dialog", "payload", "caption", "lock", "stale", "focus",
        ] {
            let mut app = populated();
            app.studio.select(None);
            let ctx = open(&mut app, 70);
            let pos = position(&mut app, &ctx, "Cut");
            render(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(pos), button(pos, true)],
            );
            let mut events = vec![button(pos, false)];
            match guard {
                "focus" => events.push(egui::Event::WindowFocused(false)),
                "saving" => app.studio.saving = true,
                "pending" => app.pending_save = Some(Intent::New),
                "dialog" => app.dialog = Some(Dialog::Help),
                "payload" => egui::DragAndDrop::set_payload(&ctx, 123_u32),
                "caption" => app.timeline.caption_capture = true,
                "lock" => app.studio.project.tracks[0].locked = true,
                "stale" => app.studio.edit(Edit::SetNotes {
                    notes: "changed".into(),
                }),
                _ => unreachable!(),
            }
            let stamp = app.studio.gesture_stamp();
            render(&mut app, &ctx, events);
            assert_eq!(app.studio.gesture_stamp(), stamp, "{guard}");
            assert!(!app.studio.can_paste(), "{guard}");
            assert!(app.studio.selected.is_none(), "{guard}");
        }
    }

    #[test]
    fn split_uses_clicked_clip_and_frame_only_when_activated() {
        let mut app = populated();
        app.studio.select(None);
        app.studio.selected_track = "track-2".into();
        app.studio.seek(45);
        let before = app.studio.project.clone();
        let ctx = open(&mut app, 77);
        assert!(app.studio.selected.is_none());
        assert_eq!(app.studio.selected_track, "track-2");
        assert_eq!(app.studio.playhead, 45);
        click(&mut app, &ctx, "Split at click");
        assert!(app.timeline.track_context.is_none());
        assert_eq!(app.studio.playhead, 77);
        let clips = &app.studio.project.tracks[0].clips;
        assert_eq!(clips[0].end().unwrap(), Frame(77));
        assert_eq!(clips[1].start, Frame(77));
        app.studio.undo();
        assert_eq!(app.studio.project, before);
    }

    #[test]
    fn split_rejects_edges_and_expired_menu_even_after_undo() {
        for frame in [29, 30, 150, 151, 77] {
            let mut app = populated();
            app.studio.seek(55);
            let ctx = open(&mut app, frame);
            if frame == 77 {
                app.studio.edit(Edit::SetNotes {
                    notes: "changed".into(),
                });
                app.studio.undo();
            }
            let stamp = app.studio.gesture_stamp();
            click(&mut app, &ctx, "Split at click");
            assert_eq!(app.studio.gesture_stamp(), stamp);
            assert_eq!(app.studio.playhead, 55);
        }
    }

    #[test]
    fn copy_and_cut_feed_paste_at_playhead_on_clicked_track() {
        let mut app = populated();
        app.studio.select(None);
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Copy");
        assert!(app.studio.can_paste());
        app.studio.selected_track = "track-2".into();
        app.studio.seek(150);
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Paste at playhead");
        let pasted = app.studio.selected_clip().unwrap();
        assert_ne!(pasted.id, "test-clip");
        assert_eq!(pasted.start, Frame(150));
        assert_eq!(app.studio.selected_track, "track-1");
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Cut");
        assert!(app.studio.project.find_clip("test-clip").is_none());
        assert_eq!(app.studio.project.tracks[0].clips[0].start, Frame(30));
        assert_eq!(app.studio.playhead, 30);
    }

    #[test]
    fn clipboard_gap_paste_uses_clicked_track_and_only_moves_the_missing_room() {
        let mut app = populated();
        app.copy_selected_clip();
        app.studio.add_subtitle_track();
        let track = app.studio.project.subtitle_tracks[0].id.clone();
        app.studio.add_subtitle(&track);
        let prior = app.studio.extra_selection().unwrap().clone();
        app.studio.selected_track = "track-2".into();
        app.studio.seek(0);
        let before = app.studio.project.clone();
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Paste at playhead");
        assert_eq!(app.studio.selected_track, "track-1");
        let pasted = app.studio.selected_clip().unwrap();
        assert_ne!(pasted.id, "test-clip");
        assert_eq!(
            (pasted.start, pasted.end().unwrap()),
            (Frame(0), Frame(120))
        );
        // The existing 30-frame gap contributes to the 120 frames needed.
        let original = app.studio.project.find_clip("test-clip").unwrap().1;
        assert_eq!(original.start, Frame(120));
        assert_eq!(app.studio.project.subtitle_tracks, before.subtitle_tracks);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
        assert_eq!(app.studio.extra_selection(), Some(&prior));
        assert_eq!(app.studio.selected_track, "track-2");
        assert!(app.studio.can_paste());
    }

    #[test]
    fn undo_cross_track_menu_paste_restores_group_and_next_paste_destination() {
        let mut app = populated();
        app.copy_selected_clip();
        app.studio.add_track(TrackKind::Video);
        app.paste_clip();
        let source = app.studio.selected.clone().unwrap();
        app.studio.edit(Edit::Split {
            clip: source.clip.clone(),
            at: Frame(60),
            right_id: "next".into(),
        });
        app.studio.select_range(crate::studio::Selection {
            track: source.track.clone(),
            clip: "next".into(),
        });
        app.copy_selected_clip();
        app.studio.seek(150);
        let before = app.studio.project.clone();
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Paste at playhead");
        assert_eq!(app.studio.selected_track, "track-1");
        assert_eq!(app.studio.selection_count(), 2);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
        assert_eq!(app.studio.selected_track, source.track);
        assert!(app.studio.is_selected(&source.clip));
        assert!(app.studio.is_selected("next"));
        app.paste_clip();
        assert_eq!(
            app.studio.project.track(&source.track).unwrap().clips.len(),
            4
        );
        assert_eq!(app.studio.project.track("track-1"), before.track("track-1"));
    }

    #[test]
    fn lift_and_ripple_differ_only_in_follower_position() {
        for (label, start) in [("Lift", 90), ("Ripple delete", 30)] {
            let mut app = populated();
            app.studio.edit(Edit::Split {
                clip: "test-clip".into(),
                at: Frame(90),
                right_id: "next".into(),
            });
            let before = app.studio.project.clone();
            let ctx = open(&mut app, 70);
            click(&mut app, &ctx, label);
            assert!(app.studio.project.find_clip("test-clip").is_none());
            assert_eq!(
                app.studio.project.find_clip("next").unwrap().1.start,
                Frame(start)
            );
            app.studio.undo();
            assert_eq!(app.studio.project, before);
        }
    }

    #[test]
    fn locked_track_allows_copy_but_not_edits_or_paste() {
        let mut app = populated();
        app.studio.project.tracks[0].locked = true;
        app.studio.seek(150);
        let stamp = app.studio.gesture_stamp();
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Copy");
        assert!(app.studio.can_paste());
        for label in [
            "Split at click",
            "Cut",
            "Paste at playhead",
            "Detach audio",
            "Lift",
            "Ripple delete",
        ] {
            app.studio.select(None);
            let ctx = open(&mut app, 70);
            click(&mut app, &ctx, label);
            assert!(app.studio.selected.is_none(), "{label}");
            assert_eq!(app.studio.gesture_stamp(), stamp, "{label}");
            assert_eq!(app.studio.playhead, 150, "{label}");
        }
    }

    #[test]
    fn incident_transition_blocks_edits_before_touching_clipboard() {
        let mut app = populated();
        app.studio.edit(Edit::Split {
            clip: "test-clip".into(),
            at: Frame(90),
            right_id: "next".into(),
        });
        app.studio.edit(Edit::AddTransition {
            transition: Transition {
                id: "edge".into(),
                left_clip: "test-clip".into(),
                right_clip: "next".into(),
                duration: Frame(10),
                kind: TransitionKind::Crossfade,
            },
        });
        assert_eq!(app.studio.project.transitions.len(), 1);
        app.studio.select(None);
        let stamp = app.studio.gesture_stamp();
        for label in ["Split at click", "Cut", "Lift", "Ripple delete"] {
            let ctx = open(&mut app, 70);
            click(&mut app, &ctx, label);
            assert!(!app.studio.can_paste(), "{label}");
            assert!(app.studio.selected.is_none(), "{label}");
            assert_eq!(app.studio.gesture_stamp(), stamp, "{label}");
            assert_eq!(app.studio.playhead, 0, "{label}");
        }
    }

    #[test]
    fn detach_uses_clicked_av_clip_without_prior_selection() {
        let mut app = populated();
        app.studio.project.assets.values_mut().next().unwrap().audio = Some(AudioInfo {
            stream_index: 1,
            codec: "aac".into(),
            sample_rate: 48000,
            channels: 2,
            time_base: Rate::new(1, 48000).unwrap(),
            start_pts: 0,
        });
        app.studio.select(None);
        let before = app.studio.project.clone();
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Detach audio");
        assert_eq!(app.studio.project.tracks.len(), before.tracks.len() + 1);
        assert!(
            app.studio
                .project
                .find_clip("test-clip")
                .unwrap()
                .1
                .effects
                .audio_muted
        );
        let audio = app.studio.selected.clone().unwrap();
        assert_eq!(
            app.studio.project.track(&audio.track).unwrap().kind,
            TrackKind::Audio
        );
        let stamp = app.studio.gesture_stamp();
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Detach audio");
        assert_eq!(app.studio.gesture_stamp(), stamp);
        assert_eq!(app.studio.selected.as_ref(), Some(&audio));
        // The audio clipboard is incompatible with the clicked video destination.
        app.copy_selected_clip();
        app.studio.seek(150);
        let ctx = open(&mut app, 70);
        click(&mut app, &ctx, "Paste at playhead");
        assert_eq!(app.studio.gesture_stamp(), stamp);
        assert_eq!(app.studio.selected.as_ref(), Some(&audio));
        assert_eq!(app.studio.selected_track, audio.track);
        app.studio.undo();
        assert_eq!(app.studio.project, before);
    }
}
