use shotcut::{studio::Studio, timeline::*};

fn asset(width: u32, height: u32, fps: Rate) -> Asset {
    Asset {
        path: "reference.mp4".into(),
        duration: Frame(600),
        duration_rate: fps,
        video: Some(VideoInfo {
            stream_index: 0,
            width,
            height,
            frame_rate: fps,
            time_base: Rate::new(1, 90000).unwrap(),
            start_pts: 123,
        }),
        audio: None,
        still_image: false,
    }
}
fn catalog() -> Project {
    let mut p = Project::default();
    p.assets.insert(
        AssetId::new("reference").unwrap(),
        asset(1920, 1080, Rate::new(30000, 1001).unwrap()),
    );
    p
}
fn changed_fps(p: &Project) -> Profile {
    Profile {
        frame_rate: Rate::new(24, 1).unwrap(),
        ..p.profile.clone()
    }
}
#[test]
fn catalog_only_fps_change_preserves_native_metadata() {
    let p = catalog();
    let q = apply(
        &p,
        Edit::SetProfile {
            profile: changed_fps(&p),
        },
    )
    .unwrap();
    assert_eq!(q.assets, p.assets);
    assert_eq!(q.profile.frame_rate, Rate::new(24, 1).unwrap());
}
#[test]
fn marker_only_blocks_fps_reinterpretation() {
    let mut p = Project::default();
    p.markers.push(Marker {
        at: Frame(15),
        label: "beat".into(),
    });
    assert!(matches!(
        apply(
            &p,
            Edit::SetProfile {
                profile: changed_fps(&p)
            }
        ),
        Err(Error::Unsupported(_))
    ));
}
#[test]
fn profile_change_is_one_studio_undo() {
    let mut s = Studio::new(None, ".".into());
    s.project = catalog();
    let before = s.project.clone();
    s.set_profile(changed_fps(&before));
    assert_eq!(s.project.profile.frame_rate, Rate::new(24, 1).unwrap());
    assert!(s.can_undo());
    s.undo();
    assert_eq!(s.project, before);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project.profile.frame_rate, Rate::new(24, 1).unwrap());
}
fn clip(id: &str, start: i64) -> Clip {
    let mut effects = Effects::neutral(Frame(60));
    effects.opacity.keys.push(Keyframe {
        at: Frame(10),
        value: 500,
        interpolation: Interpolation::Linear,
    });
    Clip {
        id: id.into(),
        asset_id: AssetId::new("reference").unwrap(),
        start: Frame(start),
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(121, 2).unwrap(),
        speed: Rate::new(1, 1).unwrap(),
        effects,
    }
}
fn time_bearing_projects() -> Vec<Project> {
    let mut clips = catalog();
    clips.tracks[0].hidden = true;
    clips.tracks[0].muted = true;
    clips.tracks[0].locked = true;
    clips.tracks[0].clips.push(clip("left", 5));
    let mut captions = catalog();
    let mut subtitles = SubtitleTrack::new("subtitles", "captions");
    subtitles.hidden = true;
    subtitles.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(3),
        end: Frame(12),
        text: "caption".into(),
        style: TextStyle::default(),
    });
    captions.subtitle_tracks.push(subtitles);
    let mut markers = catalog();
    markers.markers.push(Marker {
        at: Frame(0),
        label: "origin".into(),
    });
    let mut ranges = catalog();
    ranges.source_ranges.insert(
        AssetId::new("reference").unwrap(),
        SourceRange {
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(121, 2).unwrap(),
        },
    );
    let mut transitions = catalog();
    transitions.tracks[0].clips = vec![clip("left", 5), clip("right", 55)];
    transitions.transitions.push(Transition {
        id: "crossfade".into(),
        left_clip: "left".into(),
        right_clip: "right".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    });
    vec![clips, captions, markers, ranges, transitions]
}
#[test]
fn predicate_allows_catalog_and_empty_tracks_but_blocks_every_time_bearing_kind() {
    let mut p = catalog();
    p.subtitle_tracks.push(SubtitleTrack::new("empty", "empty"));
    assert!(profile_can_change_frame_rate(&Project::default()));
    assert!(profile_can_change_frame_rate(&p));
    for p in time_bearing_projects() {
        validate(&p).unwrap();
        assert!(!profile_can_change_frame_rate(&p));
        assert!(matches!(
            apply(
                &p,
                Edit::SetProfile {
                    profile: changed_fps(&p)
                }
            ),
            Err(Error::Unsupported(_))
        ));
    }
    // Predicate must conservatively notice even an orphan transition, independently of clips.
    let mut p = Project::default();
    p.transitions.push(Transition {
        id: "orphan".into(),
        left_clip: "left".into(),
        right_clip: "right".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    });
    assert!(!profile_can_change_frame_rate(&p));
}
#[test]
fn geometry_only_preserves_every_time_coordinate_and_native_asset() {
    for p in time_bearing_projects() {
        let profile = Profile {
            width: 1920,
            height: 1080,
            ..p.profile.clone()
        };
        let q = apply(
            &p,
            Edit::SetProfile {
                profile: profile.clone(),
            },
        )
        .unwrap();
        let mut expected = p.clone();
        expected.profile = profile;
        assert_eq!(q, expected);
        assert_eq!(q.duration(), p.duration());
    }
}
#[test]
fn source_profile_uses_exact_selected_reference_not_first_or_largest() {
    let mut p = catalog();
    let reference = p.assets.values().next().unwrap().clone();
    p.assets.insert(
        AssetId::new("aaa-larger").unwrap(),
        asset(3840, 2160, Rate::new(60, 1).unwrap()),
    );
    let proposal = profile_from_source(&reference, &p.profile).unwrap();
    assert_eq!(
        proposal,
        Profile {
            width: 1920,
            height: 1080,
            frame_rate: Rate::new(30000, 1001).unwrap(),
            sample_rate: 48000
        }
    );
    let other =
        profile_from_source(&p.assets[&AssetId::new("aaa-larger").unwrap()], &p.profile).unwrap();
    assert_eq!(
        (other.width, other.height, other.frame_rate),
        (3840, 2160, Rate::new(60, 1).unwrap())
    );
    // A proposal is always full: the UI, not this helper, chooses geometry-only for edited timelines.
    let edited = time_bearing_projects().remove(0);
    assert_eq!(
        profile_from_source(&reference, &edited.profile).unwrap(),
        proposal
    );
    assert_eq!(p.profile, Profile::default());
}
#[test]
fn source_profile_rejects_audio_only_and_stills() {
    let mut a = asset(1920, 1080, Rate::new(30, 1).unwrap());
    a.still_image = true;
    assert!(profile_from_source(&a, &Profile::default()).is_err());
    a.still_image = false;
    a.video = None;
    a.audio = Some(AudioInfo {
        stream_index: 1,
        codec: "pcm_s16le".into(),
        sample_rate: 48000,
        channels: 2,
        time_base: Rate::new(1, 48000).unwrap(),
        start_pts: 0,
    });
    assert!(profile_from_source(&a, &Profile::default()).is_err());
}
#[test]
fn source_profile_strictly_validates_dimensions_rational_fps_and_current_sample_rate() {
    for (width, height) in [
        (15, 720),
        (1920, 15),
        (1919, 1080),
        (1920, 1079),
        (4098, 720),
        (1280, 4098),
        (0, 720),
    ] {
        assert!(
            profile_from_source(
                &asset(width, height, Rate::new(30, 1).unwrap()),
                &Profile::default()
            )
            .is_err()
        );
    }
    for fps in [
        Rate { num: 0, den: 1 },
        Rate { num: 30, den: 0 },
        Rate { num: 60, den: 2 },
        Rate { num: 1, den: 2 },
        Rate { num: 121, den: 1 },
    ] {
        assert!(profile_from_source(&asset(1920, 1080, fps), &Profile::default()).is_err());
    }
    for fps in [Rate::new(1, 1).unwrap(), Rate::new(120, 1).unwrap()] {
        assert!(profile_from_source(&asset(16, 4096, fps), &Profile::default()).is_ok());
    }
    let invalid_current = Profile {
        sample_rate: 44100,
        ..Profile::default()
    };
    assert!(
        profile_from_source(
            &asset(1920, 1080, Rate::new(30, 1).unwrap()),
            &invalid_current
        )
        .is_err()
    );
}
#[test]
fn geometry_only_is_one_studio_undo_with_timing_intact() {
    let mut s = Studio::new(None, ".".into());
    s.project = time_bearing_projects().remove(4);
    let before = s.project.clone();
    let profile = Profile {
        width: 1920,
        height: 1080,
        ..before.profile.clone()
    };
    s.set_profile(profile.clone());
    let mut expected = before.clone();
    expected.profile = profile;
    assert_eq!(s.project, expected);
    s.undo();
    assert_eq!(s.project, before);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project, expected);
}
