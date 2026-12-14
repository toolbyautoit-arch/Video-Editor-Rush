use shotcut::{studio::Studio, timeline::*};
fn id() -> AssetId {
    AssetId::new("source").unwrap()
}
fn studio() -> Studio {
    let mut s = Studio::new(None, ".".into());
    s.project.assets.insert(
        id(),
        Asset {
            path: "source.mp4".into(),
            duration: Frame(240),
            duration_rate: Rate::new(24, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: Rate::new(24, 1).unwrap(),
                time_base: Rate::new(1, 24).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    s
}
fn fractional() -> SourceRange {
    SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(92, 2).unwrap(),
    }
}
#[test]
fn gesture_stamp_tracks_history_aba_and_identical_new_document() {
    let mut s = Studio::new(None, ".".into());
    let origin = s.gesture_stamp();
    assert_eq!(origin.0, s.analysis_epoch());
    s.edit(Edit::SetNotes { notes: "a".into() });
    let edited = s.gesture_stamp();
    assert_eq!(origin.0, edited.0);
    assert_ne!(origin.1, edited.1);
    s.undo();
    let undo = s.gesture_stamp();
    assert_ne!(origin, undo);
    assert_eq!(s.project, Project::default());
    s.redo();
    assert_ne!(s.gesture_stamp(), edited);
    s.new_project();
    let new = s.gesture_stamp();
    assert_ne!(new.0, origin.0);
    s.new_project();
    assert_ne!(s.gesture_stamp().0, new.0);
}
#[test]
fn range_apply_reset_and_noop_are_one_undo_each() {
    let mut s = studio();
    let full = s.project.clone();
    let stamp = s.gesture_stamp();
    s.set_source_range(id(), None);
    assert_eq!(s.gesture_stamp(), stamp);
    assert!(!s.can_undo());
    s.set_source_range(id(), Some(fractional()));
    assert!(s.can_undo());
    assert!(s.dirty);
    let trimmed = s.project.clone();
    s.undo();
    assert_eq!(s.project, full);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project, trimmed);
    s.set_source_range(id(), None);
    assert!(s.project.source_ranges.is_empty());
    s.undo();
    assert_eq!(s.project, trimmed);
}
#[test]
fn append_and_exact_insert_use_same_range_unit_speed_neutral_ceil_length_one_undo() {
    let mut s = studio();
    s.set_source_range(id(), Some(fractional()));
    let trimmed = s.project.clone();
    assert!(s.project.tracks[0].clips.is_empty());
    s.append(id());
    let first = s.selected_clip().unwrap().clone();
    assert_eq!(first.start, Frame(0));
    assert_eq!(first.in_frame, fractional().in_frame);
    assert_eq!(first.out_frame, fractional().out_frame);
    assert_eq!(first.speed, Rate::new(1, 1).unwrap());
    assert_eq!(first.duration().unwrap(), Frame(46));
    assert_eq!(first.effects, Effects::neutral(Frame(46)));
    s.undo();
    assert_eq!(s.project, trimmed);
    s.redo();
    s.insert_asset_at(id(), "track-1".into(), Frame(100));
    let second = s.selected_clip().unwrap().clone();
    assert_ne!(first.id, second.id);
    assert_eq!(second.start, Frame(100));
    assert_eq!(
        (second.in_frame, second.out_frame, second.effects.clone()),
        (first.in_frame, first.out_frame, first.effects.clone())
    );
    s.undo();
    assert_eq!(s.project.tracks[0].clips, vec![first]);
}
#[test]
fn saving_guards_append_insert_and_range_without_history_mutation() {
    let mut s = studio();
    s.saving = true;
    let before = s.project.clone();
    let stamp = s.gesture_stamp();
    s.append(id());
    assert_eq!(s.project, before);
    assert!(s.status.starts_with("Error:"));
    s.insert_asset_at(id(), "track-1".into(), Frame(5));
    assert_eq!(s.project, before);
    s.set_source_range(id(), Some(fractional()));
    assert_eq!(s.project, before);
    assert_eq!(s.gesture_stamp(), stamp);
    assert!(!s.can_undo());
    assert!(!s.dirty);
}
#[test]
fn placement_errors_are_atomic_and_keep_selection_history_and_stamp() {
    let mut s = studio();
    s.append(id());
    let before = s.project.clone();
    let selected = s.selected.clone();
    let stamp = s.gesture_stamp();
    for (asset, track, start) in [
        (id(), "track-1", 0),
        (id(), "track-1", -1),
        (id(), "track-1", i64::MAX),
        (id(), "track-2", 0),
        (id(), "absent", 0),
        (AssetId::new("absent").unwrap(), "track-1", 400),
    ] {
        s.insert_asset_at(asset, track.into(), Frame(start));
        assert_eq!(s.project, before);
        assert_eq!(s.selected, selected);
        assert_eq!(s.gesture_stamp(), stamp);
        assert!(s.status.starts_with("Error:"), "{}", s.status);
    }
    s.project.tracks[0].locked = true;
    let locked = s.project.clone();
    s.insert_asset_at(id(), "track-1".into(), Frame(400));
    assert_eq!(s.project, locked);
    s.append(id());
    assert_eq!(s.project, locked);
}

#[test]
fn append_resolves_current_range_at_track_end_and_reset_does_not_retime_existing_clips() {
    let mut s = studio();
    s.set_source_range(id(), Some(fractional()));
    s.append(id());
    s.append(id());
    let second = s.selected_clip().unwrap().clone();
    assert_eq!(second.start, Frame(46));
    assert_eq!(
        (second.in_frame, second.out_frame),
        (fractional().in_frame, fractional().out_frame)
    );
    let before_reset = s.project.clone();
    s.set_source_range(id(), None);
    assert_eq!(s.project.tracks, before_reset.tracks);
    assert_eq!(s.project.duration(), before_reset.duration());
    s.append(id());
    let full = s.selected_clip().unwrap();
    assert_eq!(full.start, Frame(92));
    assert_eq!(full.in_frame, SourceFrame::integer(0));
    assert_eq!(full.out_frame, SourceFrame::integer(300));
}

#[test]
fn invalid_range_preserves_redo_selection_and_revision() {
    let mut s = studio();
    let before = s.project.clone();
    s.set_source_range(id(), Some(fractional()));
    s.undo();
    let stamp = s.gesture_stamp();
    for (asset, range) in [
        (
            id(),
            Some(SourceRange {
                in_frame: SourceFrame::integer(1),
                out_frame: SourceFrame::integer(1),
            }),
        ),
        (AssetId::new("unknown").unwrap(), None),
        (
            id(),
            Some(SourceRange {
                in_frame: SourceFrame { num: 0, den: 2 },
                out_frame: SourceFrame::integer(10),
            }),
        ),
    ] {
        s.set_source_range(asset, range);
        assert_eq!(s.project, before);
        assert_eq!(s.gesture_stamp(), stamp);
        assert!(s.can_redo());
        assert!(!s.can_undo());
        assert!(s.status.starts_with("Error:"));
    }
    s.redo();
    assert_eq!(s.project.source_range(&id()).unwrap(), fractional());
}

#[test]
fn audio_only_video_incompatible_but_audio_track_accepts_exact_range() {
    let mut s = studio();
    let a = s.project.assets.get_mut(&id()).unwrap();
    a.video = None;
    a.audio = Some(AudioInfo {
        stream_index: 1,
        sample_rate: 48000,
        channels: 2,
        codec: "pcm_s16le".into(),
        time_base: Rate::new(1, 48000).unwrap(),
        start_pts: 0,
    });
    s.set_source_range(id(), Some(fractional()));
    let before = s.project.clone();
    let stamp = s.gesture_stamp();
    s.insert_asset_at(id(), "track-1".into(), Frame(0));
    assert_eq!(s.project, before);
    assert_eq!(s.gesture_stamp(), stamp);
    s.selected_track = "track-2".into();
    s.append(id());
    let clip = s.selected_clip().unwrap();
    assert_eq!(clip.in_frame, fractional().in_frame);
    assert_eq!(clip.out_frame, fractional().out_frame);
    assert_eq!(clip.effects, Effects::neutral(Frame(46)));
    assert_eq!(s.selected.as_ref().unwrap().track, "track-2");
}

#[test]
fn lifetime_ids_do_not_repeat_after_undo_or_new() {
    let mut s = studio();
    s.append(id());
    let first = s.selected_clip().unwrap().id.clone();
    s.undo();
    s.append(id());
    let second = s.selected_clip().unwrap().id.clone();
    assert_ne!(first, second);
    let asset = s.project.assets[&id()].clone();
    s.new_project();
    s.project.assets.insert(id(), asset);
    s.append(id());
    let third = &s.selected_clip().unwrap().id;
    assert_ne!(&first, third);
    assert_ne!(&second, third);
}
