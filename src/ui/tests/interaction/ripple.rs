use super::*;
use crate::studio::Selection;
use egui::Key;

fn select(id: &str) -> Selection {
    Selection {
        track: "track-1".into(),
        clip: id.into(),
    }
}

fn middle_selected() -> DesktopApp {
    let mut app = populated();
    app.timeline.zoom = 2.0;
    for (clip, at, right) in [("test-clip", 60, "middle"), ("middle", 100, "tail")] {
        app.studio.edit(Edit::Split {
            clip: clip.into(),
            at: Frame(at),
            right_id: right.into(),
        });
    }
    app.studio.select(Some(select("middle")));
    app
}

#[test]
fn delete_closes_the_cut_and_maps_the_playhead_in_one_undo() {
    for (at, mapped) in [(40, 40), (60, 60), (75, 60), (100, 60), (130, 90)] {
        let mut app = middle_selected();
        // An unrelated track must keep its own timing, even when the head moves.
        let mut other = app.studio.project.tracks[0].clone();
        other.id = "overlay".into();
        for clip in &mut other.clips {
            clip.id.push_str("-overlay");
        }
        app.studio.project.tracks.push(other.clone());
        app.studio.seek(at);
        let before = app.studio.project.clone();
        let mut e = PointerEditor::new(app);
        e.frame(vec![plain_press(Key::Delete)]);
        let s = &mut e.app.studio;
        assert_eq!(s.playhead, mapped, "at {at}");
        assert!(!s.can_paste());
        assert_eq!(s.project.track("overlay"), Some(&other));
        assert!(s.project.find_clip("middle").is_none());
        let mut tail = before.find_clip("tail").unwrap().1.clone();
        tail.start = s.project.find_clip("test-clip").unwrap().1.end().unwrap();
        assert_eq!(tail.start, Frame(60));
        assert_eq!(s.project.find_clip("tail").unwrap().1, &tail);
        let removed = s.project.clone();
        s.undo();
        assert_eq!(s.project, before);
        assert_eq!(s.playhead, at);
        assert!(s.is_selected("middle"));
        s.redo();
        assert_eq!(s.project, removed);
        assert_eq!(s.playhead, mapped);
    }
}

#[test]
fn toolbar_delete_and_cut_close_the_gap_while_lift_keeps_it() {
    for (action, expected) in [("Delete", 60), ("Cut", 60), ("Lift", 100)] {
        let mut e = PointerEditor::new(middle_selected());
        e.app.studio.seek(100);
        let before = e.app.studio.project.clone();
        if action == "Cut" {
            e.frame(vec![egui::Event::Cut]);
        } else {
            e.click_label(action);
        }
        let s = &mut e.app.studio;
        assert!(s.project.find_clip("middle").is_none(), "{action}");
        assert_eq!(
            s.project.find_clip("tail").unwrap().1.start,
            Frame(expected)
        );
        assert_eq!(s.playhead, expected);
        assert_eq!(s.can_paste(), action == "Cut");
        s.undo();
        assert_eq!(s.project, before);
        assert_eq!(s.playhead, 100);
    }
}

#[test]
fn delete_after_pointer_release_targets_the_new_selection() {
    let mut e = PointerEditor::new(middle_selected());
    e.app.studio.select(Some(select("tail")));
    let pos = e.video_point(75);
    e.press(pos);
    e.frame(vec![pointer_button(pos, false), plain_press(Key::Delete)]);
    let s = &e.app.studio;
    assert!(s.project.find_clip("middle").is_none());
    assert_eq!(s.project.find_clip("tail").unwrap().1.start, Frame(60));
    assert_eq!(s.playhead, 60);
}

#[test]
fn group_delete_is_atomic_and_never_overwrites_the_clipboard() {
    for key in [Key::Delete, Key::X] {
        let mut app = middle_selected();
        app.studio.copy();
        app.studio.toggle_selection(select("test-clip"));
        app.studio.seek(125);
        let before = app.studio.project.clone();
        let mut e = PointerEditor::new(app);
        e.frame(vec![plain_press(key)]);
        let s = &mut e.app.studio;
        assert_eq!(s.project.tracks[0].clips.len(), 1);
        assert_eq!(s.project.find_clip("tail").unwrap().1.start, Frame(30));
        assert_eq!(s.playhead, 55);
        s.undo();
        assert_eq!(s.project, before);
        assert_eq!(s.selection_count(), 2);
        assert_eq!(s.playhead, 125);
        s.seek(150);
        s.paste();
        assert_eq!(s.selection_count(), 1);
        assert_eq!(s.selected_clip().unwrap().duration().unwrap(), Frame(40));
    }
}
