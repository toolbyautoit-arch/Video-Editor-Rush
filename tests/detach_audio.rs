use shotcut::timeline::*;

fn project() -> Project {
    let mut p = Project::default();
    let id = AssetId::new("media").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "av.mp4".into(),
            duration: Frame(300),
            duration_rate: p.profile.frame_rate,
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: p.profile.frame_rate,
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
    for (name, start) in [("source", 10), ("next", 30)] {
        p.tracks[0].clips.push(Clip {
            id: name.into(),
            asset_id: id.clone(),
            start: Frame(start),
            in_frame: SourceFrame::new(7, 2).unwrap(),
            out_frame: SourceFrame::new(67, 2).unwrap(),
            speed: Rate::new(3, 2).unwrap(),
            effects: Effects::neutral(Frame(40)),
        });
    }
    p
}

fn detach(clip: &str, track_id: &str, audio_id: &str) -> Edit {
    Edit::DetachAudio {
        clip: clip.into(),
        track_id: track_id.into(),
        audio_id: audio_id.into(),
    }
}

#[test]
fn inserts_below_source_and_copies_only_audio_effects_even_when_bypassed() {
    for enabled in [true, false] {
        let mut p = project();
        p.tracks
            .insert(0, Track::new("lower", "Lower", TrackKind::Video));
        p.tracks[1].hidden = true;
        let source = &mut p.tracks[1].clips[0];
        source.effects.enabled = enabled;
        source.effects.offset = Frame(8);
        source.effects.fade_in = Frame(10);
        source.effects.fade_out = Frame(14);
        source.effects.volume.value = -3200;
        source.effects.volume.keys.push(Keyframe {
            at: Frame(12),
            value: -6100,
            interpolation: Interpolation::Linear,
        });
        let mut audio = source.clone();
        audio.id = "audio".into();
        source.effects.opacity.value = 500_000;
        source.effects.blur = 4;
        source.effects.crop.left = 3;
        source.effects.sepia = true;

        assert!(p.can_detach_audio("source"));
        let q = apply(&p, detach("source", "new", "audio")).unwrap();
        let mut expected = p.clone();
        expected.tracks[1].clips[0].effects.audio_muted = true;
        let mut track = Track::new("new", "A2", TrackKind::Audio);
        track.clips.push(audio);
        expected.tracks.insert(1, track);
        assert_eq!(q, expected);
        assert!(q.can_detach_audio("next"));
        assert_refused(&q, "source");
        assert_refused(&q, "audio");
    }
}

#[test]
fn split_keeps_both_video_halves_muted_and_audio_independent() {
    let p = apply(&project(), detach("source", "new", "audio")).unwrap();
    let split = apply(
        &p,
        Edit::Split {
            clip: "source".into(),
            at: Frame(17),
            right_id: "right".into(),
        },
    )
    .unwrap();
    for id in ["source", "right"] {
        assert!(split.find_clip(id).unwrap().1.effects.audio_muted);
        assert!(!split.can_detach_audio(id));
    }
    assert_eq!(split.track("new"), p.track("new"));
    assert!(!split.find_clip("audio").unwrap().1.effects.audio_muted);
}

#[test]
fn old_json_round_trips_without_extra_fields_and_true_mute_persists() {
    let old = serde_json::to_string(&project()).unwrap();
    assert!(!old.contains("audio_muted"));
    let p: Project = serde_json::from_str(&old).unwrap();
    assert!(!p.tracks[0].clips[0].effects.audio_muted);
    assert_eq!(serde_json::to_string(&p).unwrap(), old);
    let q = apply(&p, detach("source", "new", "audio")).unwrap();
    let json = serde_json::to_string(&q).unwrap();
    assert_eq!(json.matches("\"audio_muted\":true").count(), 1);
    assert_eq!(serde_json::from_str::<Project>(&json).unwrap(), q);
}

fn assert_refused(p: &Project, clip: &str) {
    validate(p).unwrap();
    let before = p.clone();
    assert!(!p.can_detach_audio(clip));
    assert!(apply(p, detach(clip, "unused-track", "unused-audio")).is_err());
    assert_eq!(p, &before);
}

#[test]
fn refuses_missing_locked_muted_wrong_media_and_either_transition_endpoint() {
    let mut p = project();
    assert_refused(&p, "missing");
    p.tracks[0].locked = true;
    assert_refused(&p, "source");
    p.tracks[0].locked = false;
    p.tracks[0].muted = true;
    assert_refused(&p, "source");
    p.tracks[0].muted = false;
    p.tracks[0].kind = TrackKind::Audio;
    assert_refused(&p, "source");
    let mut audio_only = project();
    audio_only.assets.values_mut().next().unwrap().video = None;
    assert_refused(&audio_only, "source");
    let mut video_only = project();
    video_only.assets.values_mut().next().unwrap().audio = None;
    assert_refused(&video_only, "source");
    let edge = apply(
        &project(),
        Edit::AddTransition {
            transition: Transition {
                id: "fade".into(),
                left_clip: "source".into(),
                right_clip: "next".into(),
                duration: Frame(5),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    assert_refused(&edge, "source");
    assert_refused(&edge, "next");
}

#[test]
fn invalid_or_duplicate_ids_and_failed_batches_are_atomic() {
    let p = project();
    for (track, audio) in [
        ("track-2", "audio"),
        ("new", "next"),
        ("same", "same"),
        (" ", "audio"),
        ("new", ""),
    ] {
        assert!(apply(&p, detach("source", track, audio)).is_err());
    }
    let batch = Edit::Batch(vec![
        detach("source", "new", "audio"),
        detach("source", "another", "other"),
    ]);
    assert!(apply(&p, batch).is_err());
    assert_eq!(p, project());
}

#[test]
fn eligibility_and_apply_observe_project_wide_track_and_clip_limits() {
    let mut p = project();
    for i in 2..127 {
        p.tracks
            .push(Track::new(format!("extra-{i}"), "Extra", TrackKind::Video));
    }
    assert!(p.can_detach_audio("source"));
    let full = apply(&p, detach("source", "new", "audio")).unwrap();
    assert_refused(&full, "next");

    let mut p = project();
    let template = p.tracks[0].clips[0].clone();
    for i in 2..16_384 {
        p.tracks[1].clips.push(Clip {
            id: format!("extra-{i}"),
            start: Frame(i * 20),
            ..template.clone()
        });
    }
    assert_refused(&p, "source");
    p.tracks[1].clips.pop();
    assert!(p.can_detach_audio("source"));
}

#[test]
fn audio_drop_uses_an_existing_track_at_the_track_limit_and_rejects_invalid_groups() {
    let request = |clips: &[(&str, &str)], destination: &str, start| Edit::DetachAudioToTrack {
        track: "track-1".into(),
        clips: clips
            .iter()
            .map(|&(id, audio)| (id.into(), audio.into()))
            .collect(),
        destination: destination.into(),
        start: Frame(start),
    };
    let mut p = project();
    for i in 2..128 {
        p.tracks
            .push(Track::new(format!("extra-{i}"), "Extra", TrackKind::Video));
    }
    let group = [("next", "b"), ("source", "a")];
    assert!(!p.can_detach_audio("source"));
    let q = apply(&p, request(&group, "track-2", 5)).unwrap();
    assert_eq!(q.tracks.len(), p.tracks.len());
    assert_eq!(q.find_clip("a").unwrap().1.start, Frame(5));
    assert_eq!(q.find_clip("b").unwrap().1.start, Frame(25));
    for edit in [
        request(&[], "track-2", 0),
        request(&[("source", "a"), ("source", "b")], "track-2", 0),
        request(&[("source", "a"), ("next", "a")], "track-2", 0),
        request(&[("source", "a"), ("missing", "b")], "track-2", 0),
        request(&[("source", "track-1")], "track-2", 0),
        request(&group, "track-1", 0),
        request(&group, "track-2", -1),
        request(&group, "track-2", i64::MAX),
    ] {
        assert!(apply(&p, edit).is_err());
    }
    p.tracks[0].locked = true;
    assert!(apply(&p, request(&group, "track-2", 0)).is_err());
    p.tracks[0].locked = false;
    p.tracks[0].clips[1].effects.audio_muted = true;
    assert!(apply(&p, request(&group, "track-2", 0)).is_err());
    p.tracks[0].clips[1].effects.audio_muted = false;
    let edge = apply(
        &p,
        Edit::AddTransition {
            transition: Transition {
                id: "fade".into(),
                left_clip: "source".into(),
                right_clip: "next".into(),
                duration: Frame(5),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    assert!(apply(&edge, request(&group, "track-2", 0)).is_err());
}
