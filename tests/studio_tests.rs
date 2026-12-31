use shotcut::{
    domain::{AssetId, AudioInfo, VideoInfo},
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

fn video_clips(s: &Studio) -> Vec<Clip> {
    let mut clips = s.project.tracks[0].clips.clone();
    clips.sort_by_key(|c| c.start);
    clips
}

#[test]
fn paste_split_selection_at_zero_preserves_every_clip_and_repeats() {
    let mut s = populated();
    let first = s.selected.clone();
    let asset = s.selected_clip().unwrap().asset_id.clone();
    s.append(asset.clone());
    s.add_track(TrackKind::Video);
    s.append(asset);
    let other_tracks = s.project.tracks[1..].to_vec();
    s.select(first);
    s.seek(30);
    s.split_selected();
    let source = video_clips(&s)[1].clone();
    assert_eq!(source.in_frame, SourceFrame::integer(30));
    s.select(Some(Selection {
        track: s.selected_track.clone(),
        clip: source.id.clone(),
    }));
    s.copy();
    s.seek(0);
    for _ in 0..2 {
        let before = s.project.clone();
        let selection = s.selected.clone();
        let mut expected = video_clips(&s);
        s.paste();
        let pasted = s.selected_clip().unwrap().clone();
        assert!(before.find_clip(&pasted.id).is_none(), "{}", s.status);
        for clip in &mut expected {
            clip.start.0 += 60;
        }
        expected.insert(
            0,
            Clip {
                id: pasted.id.clone(),
                start: Frame(0),
                ..source.clone()
            },
        );
        assert_eq!(video_clips(&s), expected);
        assert_eq!(s.project.tracks[1..], other_tracks);
        timeline::validate(&s.project).unwrap();
        let after = s.project.clone();
        s.undo();
        assert_eq!(s.project, before);
        assert_eq!(s.selected, selection);
        s.redo();
        assert_eq!(s.project, after);
        assert_eq!(s.selected_clip(), Some(&pasted));
    }
}

#[test]
fn paste_inside_retimed_clip_preserves_fractional_cut_and_effect_clock() {
    let mut s = populated();
    s.edit(Edit::SetSpeed {
        clip: s.selected_clip().unwrap().id.clone(),
        speed: Rate::new(3, 2).unwrap(),
        ripple: false,
    });
    let mut effects = s.selected_clip().unwrap().effects.clone();
    effects.fade_in = Frame(30);
    s.set_effects(effects);
    s.seek(4);
    s.split_selected();
    s.copy();
    let before = s.project.clone();
    let clips = video_clips(&s);
    s.seek(15);
    s.paste();
    let result = video_clips(&s);
    assert_eq!(result.len(), 4, "{}", s.status);
    // Cut 11 frames into a segment already offset by 4 at 3/2 speed.
    let boundary = SourceFrame::new(45, 2).unwrap();
    let mut left = clips[1].clone();
    left.out_frame = boundary;
    let mut right = clips[1].clone();
    right.id = result[3].id.clone();
    right.start = Frame(19);
    right.in_frame = boundary;
    right.effects.offset = Frame(15);
    let mut copy = clips[0].clone();
    copy.id = result[2].id.clone();
    copy.start = Frame(15);
    assert_eq!(s.selected_clip(), Some(&copy));
    assert_eq!(result, [clips[0].clone(), left, copy, right]);
    timeline::validate(&s.project).unwrap();
    s.undo();
    assert_eq!(s.project, before);
}

#[test]
fn paste_in_gap_shifts_followers_only_by_missing_space() {
    for (start, shift) in [(30, 70), (100, 0), (115, 0)] {
        let mut s = populated();
        let source = s.selected_clip().unwrap().clone();
        s.copy();
        s.edit(Edit::Move {
            clip: source.id.clone(),
            track: s.selected_track.clone(),
            start: Frame(start),
        });
        s.append(source.asset_id.clone());
        let mut followers = video_clips(&s);
        s.seek(10);
        s.paste();
        let clips = video_clips(&s);
        assert_eq!(clips.len(), 3, "start={start}: {}", s.status);
        assert_eq!(clips[0].start, Frame(10));
        assert_eq!(clips[0].end().unwrap(), Frame(100));
        for clip in &mut followers {
            clip.start.0 += shift;
        }
        assert_eq!(clips[1..], followers);
    }
}

fn assert_paste_rejected(s: &mut Studio, reason: &str) {
    // A rejected edit must not consume a pending redo.
    s.edit(Edit::SetNotes {
        notes: "redo".into(),
    });
    s.undo();
    let before = s.project.clone();
    let selection = s.selected.clone();
    let track = s.selected_track.clone();
    let playhead = s.playhead;
    s.paste();
    assert!(s.status.starts_with("Error:"), "{}", s.status);
    assert!(s.status.contains(reason), "frame {playhead}: {}", s.status);
    assert_eq!(s.project, before);
    assert_eq!(s.selected, selection);
    assert_eq!(s.selected_track, track);
    assert_eq!(s.playhead, playhead);
    assert!(s.can_redo());
    assert!(s.can_paste());
}

#[test]
fn paste_moves_crossfade_intact_but_rejects_splitting_either_clip() {
    let mut s = populated();
    s.copy();
    let first = s.selected.clone();
    s.append(s.selected_clip().unwrap().asset_id.clone());
    s.select(first);
    s.add_crossfade(Frame(10));
    let edge = s.selected_transition().unwrap().clone();
    // Neither linked clip may be split, even outside the [80, 90) overlap.
    for at in [40, 85, 120] {
        s.seek(at);
        assert_paste_rejected(&mut s, "incident transition");
        assert_eq!(s.selected_transition(), Some(&edge));
    }
    s.seek(0);
    s.paste();
    assert_eq!(s.project.find_transition(&edge.id), Some(&edge));
    let window = s.project.transition_window(&edge.id).unwrap();
    assert_eq!((window.start, window.end), (Frame(170), Frame(180)));
    timeline::validate(&s.project).unwrap();
}

#[test]
fn paste_rejects_locked_and_incompatible_tracks_atomically() {
    let mut s = populated();
    // The audio track could accept this asset, but not a clip copied from video.
    let id = s.selected_clip().unwrap().asset_id.clone();
    s.project.assets.get_mut(&id).unwrap().audio = Some(AudioInfo {
        stream_index: 1,
        codec: "aac".into(),
        sample_rate: 48_000,
        channels: 2,
        time_base: Rate::new(1, 48_000).unwrap(),
        start_pts: 0,
    });
    s.copy();
    s.edit(Edit::SetTrackFlags {
        track: s.selected_track.clone(),
        muted: false,
        hidden: false,
        locked: true,
    });
    assert!(s.project.tracks[0].locked);
    assert_paste_rejected(&mut s, "track is locked");
    s.selected_track = "track-2".into();
    assert_paste_rejected(&mut s, "incompatible");
}
