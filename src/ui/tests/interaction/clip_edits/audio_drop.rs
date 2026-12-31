use super::*;
use crate::timeline::{AudioInfo, Effects, Frame, Rate, SourceFrame, SourceRange};

fn with_sound(mut app: DesktopApp) -> DesktopApp {
    app.timeline.zoom = 2.0;
    app.studio.project.assets.values_mut().next().unwrap().audio = Some(AudioInfo {
        stream_index: 1,
        codec: "aac".into(),
        sample_rate: 48000,
        channels: 2,
        time_base: Rate::new(1, 48000).unwrap(),
        start_pts: 0,
    });
    app
}

fn audio_point(e: &PointerEditor, frame: i64) -> egui::Pos2 {
    egui::pos2(e.video_point(frame).x, e.ruler().bottom() + 27.5)
}

#[test]
fn media_drag_places_only_the_selected_audio_range_without_muting_other_clips() {
    let mut app = with_sound(populated());
    let range = SourceRange {
        in_frame: SourceFrame::integer(7),
        out_frame: SourceFrame::integer(42),
    };
    let id = app.studio.selected_clip().unwrap().asset_id.clone();
    app.studio.set_source_range(id.clone(), Some(range));
    let before = app.studio.project.clone();
    let mut e = PointerEditor::new(app);
    let source = e.source_row().center();
    let drop = audio_point(&e, 85);
    e.press(source);
    e.move_to(source + egui::vec2(12.0, 0.0));
    e.move_to(drop);
    assert_eq!(e.app.studio.project, before);
    e.release(drop);
    let s = &e.app.studio;
    assert_eq!(s.project.tracks[0], before.tracks[0]);
    assert_eq!(s.selected_track, "track-2");
    let audio = s.selected_clip().unwrap();
    assert_eq!(audio.asset_id, id);
    assert_eq!(audio.start, Frame(85));
    assert_eq!(audio.in_frame, range.in_frame);
    assert_eq!(audio.out_frame, range.out_frame);
    assert_eq!(audio.effects, Effects::neutral(Frame(35)));
    assert!(s.status.contains("audio only"));
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
}

#[test]
fn vertical_drag_keeps_video_and_detaches_synced_audio_even_with_visual_effects() {
    let mut app = with_sound(populated());
    let clip = &mut app.studio.project.tracks[0].clips[0];
    clip.speed = Rate::new(2, 1).unwrap();
    clip.effects.offset = Frame(7);
    clip.effects.fade_in = Frame(9);
    clip.effects.volume.value = -6500;
    let mut expected_audio = clip.clone();
    clip.effects.grayscale = true;
    clip.effects.scale.value = 2_000_000;
    app.studio.playhead = 32;
    let before = app.studio.project.clone();
    let mut e = PointerEditor::new(app);
    e.press(e.video_point(50));
    let drop = audio_point(&e, 51);
    e.move_to(drop);
    assert_eq!(e.app.studio.project, before);
    e.release(drop);
    let s = &e.app.studio;
    let mut expected = before.clone();
    expected.tracks[0].clips[0].effects.audio_muted = true;
    expected_audio.id.clone_from(&s.selected_clip().unwrap().id);
    expected.tracks[1].clips.push(expected_audio);
    assert_eq!(s.selected_track, "track-2", "{}", s.status);
    assert_eq!(s.project, expected);
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.selected_track, "track-1");
    e.ctrl(Key::Y);
    assert_eq!(e.app.studio.project, expected);
    assert_eq!(e.app.studio.selected_track, "track-2");
}

#[test]
fn group_drag_detaches_just_the_selected_clips_with_their_spacing_and_one_undo() {
    let mut app = with_sound(three_clips());
    app.timeline.snapping = false;
    app.studio.project.tracks[0].clips.reverse();
    let mut e = PointerEditor::new(app);
    e.select_at(e.video_point(125), egui::Modifiers::CTRL);
    let before = e.app.studio.project.clone();
    e.press(e.video_point(125));
    let drop = audio_point(&e, 105);
    e.move_to(drop);
    e.release(drop);
    let s = &e.app.studio;
    assert_eq!(s.selected_track, "track-2", "{}", s.status);
    assert_eq!(s.selection_count(), 2);
    let audio = &s.project.tracks[1].clips;
    assert_eq!(audio.len(), 2);
    for clip in &s.project.tracks[0].clips {
        let (_, old) = before.find_clip(&clip.id).unwrap();
        assert_eq!(clip.start, old.start);
        if clip.id == "middle" {
            assert_eq!(clip, old);
        } else {
            assert!(clip.effects.audio_muted);
            let a = audio.iter().find(|a| a.in_frame == old.in_frame).unwrap();
            assert_eq!(a.start, Frame(old.start.0 - 20));
            assert!(!a.effects.audio_muted);
            assert!(s.is_selected(&a.id));
        }
    }
    e.ctrl(Key::Z);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.selection_count(), 2);
}

#[test]
fn leaving_the_audio_row_before_release_cancels_the_preview() {
    let mut e = PointerEditor::new(with_sound(populated()));
    let before = e.app.studio.project.clone();
    let stamp = e.app.studio.gesture_stamp();
    e.press(e.video_point(60));
    e.move_to(audio_point(&e, 100));
    let outside = e.ruler().center();
    e.move_to(outside);
    e.release(outside);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.gesture_stamp(), stamp);
}

#[test]
fn invalid_drops_never_mute_or_remove_video() {
    for case in ["no sound", "locked", "overlap", "detached", "muted"] {
        let mut app = with_sound(populated());
        let project = &mut app.studio.project;
        match case {
            "no sound" => project.assets.values_mut().next().unwrap().audio = None,
            "locked" => project.tracks[1].locked = true,
            "overlap" => {
                let mut occupied = project.tracks[0].clips[0].clone();
                occupied.id = "occupied".into();
                project.tracks[1].clips.push(occupied);
            }
            "detached" => project.tracks[0].clips[0].effects.audio_muted = true,
            "muted" => project.tracks[0].muted = true,
            _ => unreachable!(),
        }
        let before = project.clone();
        let stamp = app.studio.gesture_stamp();
        let mut e = PointerEditor::new(app);
        e.press(e.video_point(60));
        let drop = audio_point(&e, 60);
        e.move_to(drop);
        e.release(drop);
        assert_eq!(e.app.studio.project, before, "{case}");
        assert_eq!(e.app.studio.gesture_stamp(), stamp, "{case}");
        assert!(e.app.studio.status.starts_with("Error:"), "{case}");
    }
}
