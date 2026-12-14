use shotcut::{
    studio::{Selection, Studio},
    timeline::*,
};
fn studio() -> Studio {
    let mut s = Studio::new(None, ".".into());
    let id = AssetId::new("media").unwrap();
    let rate = s.project.profile.frame_rate;
    s.project.assets.insert(
        id.clone(),
        Asset {
            path: "av.mp4".into(),
            duration: Frame(300),
            duration_rate: rate,
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: rate,
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: Some(AudioInfo {
                stream_index: 1,
                codec: "aac".into(),
                sample_rate: 48000,
                channels: 2,
                time_base: Rate::new(1, 48000).unwrap(),
                start_pts: 0,
            }),
            still_image: false,
        },
    );
    for (name, start) in [("first", 0), ("source", 30)] {
        s.project.tracks[0].clips.push(Clip {
            id: name.into(),
            asset_id: id.clone(),
            start: Frame(start),
            in_frame: SourceFrame::integer(5),
            out_frame: SourceFrame::integer(35),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(30)),
        });
    }
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: "source".into(),
    }));
    s
}
#[test]
fn detach_selected_audio_is_one_undo_and_redo_step() {
    let mut s = studio();
    let before = s.project.clone();
    let selection = s.selected.clone();
    assert!(s.can_detach_audio());
    s.detach_audio();
    let after = s.project.clone();
    let after_selection = s.selected.clone();
    let after_track = s.selected_track.clone();
    assert_eq!(after.tracks.len(), before.tracks.len() + 1);
    assert!(after.find_clip("source").unwrap().1.effects.audio_muted);
    assert_eq!(
        after.find_clip("first").unwrap().1,
        before.find_clip("first").unwrap().1
    );
    let audio = &after.tracks[0];
    assert_eq!(audio.kind, TrackKind::Audio);
    assert!(before.track(&audio.id).is_none());
    assert_eq!(audio.clips.len(), 1);
    assert_eq!(
        after_selection,
        Some(Selection {
            track: audio.id.clone(),
            clip: audio.clips[0].id.clone(),
        })
    );
    assert_eq!(after_track, audio.id);
    let mut expected = before.find_clip("source").unwrap().1.clone();
    assert_ne!(audio.clips[0].id, expected.id);
    expected.id = audio.clips[0].id.clone();
    assert_eq!(audio.clips[0], expected);
    assert!(!s.can_detach_audio());
    assert!(s.can_undo());
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.selected, selection);
    assert_eq!(s.selected_track, "track-1");
    assert!(s.can_detach_audio());
    assert!(!s.can_undo());
    assert!(s.can_redo());
    s.redo();
    assert_eq!(s.project, after);
    assert_eq!(s.selected, after_selection);
    assert_eq!(s.selected_track, after_track);
    assert!(!s.can_redo());
}
fn assert_guarded(s: &mut Studio) {
    let before = s.project.clone();
    let selection = s.selected.clone();
    let track = s.selected_track.clone();
    let history = (s.can_undo(), s.can_redo());
    assert!(!s.can_detach_audio());
    s.detach_audio();
    assert_eq!(s.project, before);
    assert_eq!(s.selected, selection);
    assert_eq!(s.selected_track, track);
    assert_eq!((s.can_undo(), s.can_redo()), history);
}
#[test]
fn detach_guard_preserves_project_selection_and_history() {
    let mut s = studio();
    let source = s.selected.clone();
    s.saving = true;
    assert_guarded(&mut s);
    s.saving = false;
    s.project.tracks[0].locked = true;
    assert_guarded(&mut s);
    s.project.tracks[0].locked = false;
    s.detach_audio();
    s.select(source);
    assert_guarded(&mut s);
    s.undo();
    assert!(!s.can_undo());
    assert!(s.can_redo());
    s.select(None);
    assert_guarded(&mut s);
}
