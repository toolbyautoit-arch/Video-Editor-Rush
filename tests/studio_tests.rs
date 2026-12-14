use shotcut::{
    domain::{AssetId, VideoInfo},
    studio::{Selection, Studio},
    timeline::{self, Asset, Clip, Edit, Effects, Frame, Rate, SourceFrame, TrackKind},
};
use std::path::PathBuf;

fn studio() -> Studio {
    Studio::new(None, PathBuf::from("."))
}
fn asset() -> Asset {
    Asset {
        path: "clip.mp4".into(),
        duration: Frame(90),
        duration_rate: Rate::new(30, 1).unwrap(),
        video: Some(VideoInfo {
            stream_index: 0,
            width: 1280,
            height: 720,
            frame_rate: Rate::new(30, 1).unwrap(),
            time_base: Rate::new(1, 30).unwrap(),
            start_pts: 0,
        }),
        audio: None,
        still_image: false,
    }
}
fn populated() -> Studio {
    let mut s = studio();
    let id = AssetId::new("fixture").unwrap();
    s.project.assets.insert(id.clone(), asset());
    s.append(id);
    s
}

#[test]
fn default_state_is_canonical_clean_and_tracks_are_public() {
    let s = studio();
    assert_eq!(s.project, timeline::Project::default());
    assert_eq!(s.selected_track, "track-1");
    assert!(!s.dirty);
    assert!(!s.can_undo());
    assert!(!s.can_redo());
    assert!(!s.can_paste());
}
#[test]
fn edits_history_redo_and_failures_use_real_project() {
    let mut s = studio();
    s.edit(Edit::SetNotes {
        notes: "one".into(),
    });
    assert!(s.dirty && s.can_undo());
    s.undo();
    assert_eq!(s.project.notes, "");
    assert!(!s.dirty);
    assert!(s.can_redo());
    s.redo();
    assert_eq!(s.project.notes, "one");
    s.undo();
    s.edit(Edit::Remove {
        clip: "missing".into(),
        ripple: false,
    });
    assert!(s.can_redo());
    assert!(!s.can_undo());
    s.edit(Edit::SetNotes {
        notes: "two".into(),
    });
    assert!(!s.can_redo());
}
#[test]
fn history_is_bounded_to_one_hundred_snapshots() {
    let mut s = studio();
    for n in 0..110 {
        s.edit(Edit::SetNotes {
            notes: n.to_string(),
        });
    }
    let mut n = 0;
    while s.can_undo() {
        s.undo();
        n += 1;
    }
    assert_eq!(n, 100);
    assert_eq!(s.project.notes, "9");
}
#[test]
fn append_uses_selected_track_end_and_neutral_effects() {
    let mut s = populated();
    s.add_track(TrackKind::Video);
    let track = s.selected_track.clone();
    let id = AssetId::new("fixture").unwrap();
    s.append(id.clone());
    s.append(id);
    let t = s.project.track(&track).unwrap();
    assert_eq!(t.clips.len(), 2);
    assert_eq!(t.clips[0].start, Frame(0));
    assert_eq!(t.clips[1].start, Frame(90));
    assert_eq!(t.clips[0].effects, Effects::neutral(Frame(90)));
    assert!(s.selected_clip().is_some());
}
#[test]
fn copy_paste_uses_unique_ids_even_after_undo() {
    let mut s = populated();
    let original = s.selected_clip().unwrap().id.clone();
    s.copy();
    s.seek(90);
    s.paste();
    let first = s.selected_clip().unwrap().id.clone();
    assert_ne!(first, original);
    s.undo();
    s.paste();
    let second = s.selected_clip().unwrap().id.clone();
    assert_ne!(first, second);
    assert_ne!(second, original);
    assert_eq!(s.project.tracks[0].clips.len(), 2);
}
#[test]
fn split_delete_and_effects_are_regular_undoable_edits() {
    let mut s = populated();
    s.seek(30);
    s.split_selected();
    assert_eq!(s.project.tracks[0].clips.len(), 2);
    s.undo();
    assert_eq!(s.project.tracks[0].clips.len(), 1);
    let mut effects = s.selected_clip().unwrap().effects.clone();
    effects.grayscale = true;
    s.set_effects(effects);
    assert!(s.selected_clip().unwrap().effects.grayscale);
    s.undo();
    assert!(!s.selected_clip().unwrap().effects.grayscale);
    s.delete_selected(false);
    assert!(s.project.tracks[0].clips.is_empty());
    s.undo();
    assert_eq!(s.project.tracks[0].clips.len(), 1);
}
#[test]
fn selection_checks_clip_and_track_and_new_clears_history_clipboard() {
    let mut s = populated();
    s.copy();
    s.select(Some(Selection {
        track: "track-2".into(),
        clip: s.selected_clip().unwrap().id.clone(),
    }));
    assert!(s.selected_clip().is_none());
    s.new_project();
    assert!(!s.dirty);
    assert!(!s.can_undo());
    assert!(!s.can_paste());
    assert!(s.document_path.is_none());
}
#[test]
fn append_rejects_incompatible_audio_track_without_history() {
    let mut s = studio();
    s.project
        .assets
        .insert(AssetId::new("fixture").unwrap(), asset());
    s.selected_track = "track-2".into();
    s.append(AssetId::new("fixture").unwrap());
    assert!(s.project.tracks[1].clips.is_empty());
    assert!(!s.can_undo());
    assert!(s.status.starts_with("Error:"));
}
#[test]
fn explicit_insert_move_obeys_domain_and_is_undoable() {
    let mut s = studio();
    let id = AssetId::new("fixture").unwrap();
    s.project.assets.insert(id.clone(), asset());
    s.edit(Edit::Insert {
        track: "track-1".into(),
        clip: Clip {
            id: "external".into(),
            asset_id: id,
            start: Frame(10),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(30),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(30)),
        },
    });
    s.edit(Edit::Move {
        clip: "external".into(),
        track: "track-1".into(),
        start: Frame(40),
    });
    assert_eq!(s.project.find_clip("external").unwrap().1.start, Frame(40));
    s.undo();
    assert_eq!(s.project.find_clip("external").unwrap().1.start, Frame(10));
}
