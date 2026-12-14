use shotcut::{
    render::{
        RenderError,
        timeline::{ExportResolution, export_source_candidates, project_for_export},
    },
    timeline::*,
};
fn id(value: &str) -> AssetId {
    AssetId::new(value).unwrap()
}
fn asset(width: u32, height: u32) -> Asset {
    Asset {
        path: "deliberately-not-created/reference.mp4".into(),
        duration: Frame(2400),
        duration_rate: Rate::new(30, 1).unwrap(),
        video: Some(VideoInfo {
            stream_index: 0,
            width,
            height,
            frame_rate: Rate::new(30, 1).unwrap(),
            time_base: Rate::new(1, 90000).unwrap(),
            start_pts: 123,
        }),
        audio: Some(AudioInfo {
            stream_index: 1,
            codec: "aac".into(),
            sample_rate: 48000,
            channels: 2,
            time_base: Rate::new(1, 48000).unwrap(),
            start_pts: 456,
        }),
        still_image: false,
    }
}
fn clip(name: &str, source: &str, start: i64) -> Clip {
    let mut effects = Effects::neutral(Frame(60));
    effects.opacity.keys.push(Keyframe {
        at: Frame(10),
        value: 500000,
        interpolation: Interpolation::Linear,
    });
    Clip {
        id: name.into(),
        asset_id: id(source),
        start: Frame(start),
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(121, 2).unwrap(),
        speed: Rate::new(1, 1).unwrap(),
        effects,
    }
}
fn project() -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    p.assets.insert(id("reference"), asset(2048, 1080));
    p.tracks[0].clips = vec![
        clip("left-cut", "reference", 5),
        clip("right-cut", "reference", 55),
    ];
    p.transitions.push(Transition {
        id: "crossfade".into(),
        left_clip: "left-cut".into(),
        right_clip: "right-cut".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    });
    let mut subtitles = SubtitleTrack::new("captions", "Captions");
    subtitles.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(3),
        end: Frame(12),
        text: "Caption".into(),
        style: TextStyle::default(),
    });
    p.subtitle_tracks.push(subtitles);
    p.markers.push(Marker {
        at: Frame(17),
        label: "Beat".into(),
    });
    p.source_ranges.insert(
        id("reference"),
        SourceRange {
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(121, 2).unwrap(),
        },
    );
    p.notes = "Export must not change edits".into();
    validate(&p).unwrap();
    p
}
fn assert_invalid(p: &Project, resolution: ExportResolution) {
    let before = p.clone();
    let bytes = serde_json::to_vec(p).unwrap();
    assert!(matches!(
        project_for_export(p, &resolution),
        Err(RenderError::Invalid(_))
    ));
    assert_eq!(p, &before);
    assert_eq!(serde_json::to_vec(p).unwrap(), bytes);
}
#[test]
fn source_geometry_changes_only_clone_profile_dimensions() {
    let p = project();
    let before = p.clone();
    let bytes = serde_json::to_vec(&p).unwrap();
    let q = project_for_export(&p, &ExportResolution::Source(id("reference"))).unwrap();
    let mut expected = before.clone();
    expected.profile.width = 2048;
    expected.profile.height = 1080;
    assert_eq!(q, expected);
    assert_eq!(q.duration(), p.duration());
    assert_eq!(p, before);
    assert_eq!(serde_json::to_vec(&p).unwrap(), bytes);
    validate(&q).unwrap();
}
#[test]
fn project_override_is_an_independent_unchanged_clone() {
    let p = project();
    let before = p.clone();
    let mut q = project_for_export(&p, &ExportResolution::Project).unwrap();
    assert_eq!(q, p);
    q.tracks[0].clips.clear();
    q.notes.push_str("changed clone");
    q.assets
        .get_mut(&id("reference"))
        .unwrap()
        .video
        .as_mut()
        .unwrap()
        .width = 16;
    assert_eq!(p, before);
}
#[test]
fn candidates_are_sorted_distinct_used_moving_video() {
    let mut p = project();
    p.assets.insert(id("z-video"), asset(2560, 1440));
    p.assets.insert(id("a-hidden"), asset(1080, 1920));
    p.assets.insert(id("b-audio-track"), asset(1920, 1080));
    p.assets.insert(id("catalog-only"), asset(3840, 2160));
    p.assets.insert(id("range-only"), asset(1280, 720));
    p.source_ranges.insert(
        id("range-only"),
        SourceRange {
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(20),
        },
    );
    let mut still = asset(1920, 1080);
    still.still_image = true;
    p.assets.insert(id("still"), still);
    let mut audio = asset(1920, 1080);
    audio.video = None;
    p.assets.insert(id("audio-only"), audio);
    let mut hidden = Track::new("hidden", "Hidden", TrackKind::Video);
    hidden.hidden = true;
    hidden.muted = true;
    hidden.locked = true;
    hidden.clips = vec![
        clip("hidden-a", "a-hidden", 0),
        clip("hidden-z", "z-video", 60),
    ];
    p.tracks.push(hidden);
    let mut audio_clip = clip("audio-video", "b-audio-track", 0);
    audio_clip.effects = Effects::neutral(Frame(60));
    p.tracks[1].clips.push(audio_clip);
    p.tracks[0].clips.extend([
        clip("repeat-z", "z-video", 130),
        clip("still", "still", 200),
        clip("audio", "audio-only", 270),
        clip("dangling", "missing", 340),
    ]);
    let expected = vec![
        id("a-hidden"),
        id("b-audio-track"),
        id("reference"),
        id("z-video"),
    ];
    assert_eq!(export_source_candidates(&p), expected);
    p.tracks.reverse();
    for track in &mut p.tracks {
        track.clips.reverse();
    }
    assert_eq!(export_source_candidates(&p), expected);
    // Candidate discovery deliberately tolerates a dangling clip; export validation does not.
}
#[test]
fn mixed_portrait_and_landscape_require_the_exact_selected_source() {
    let mut p = project();
    p.assets.insert(id("portrait"), asset(1080, 1920));
    p.assets.insert(id("landscape"), asset(2560, 1440));
    let mut hidden = Track::new("hidden", "Hidden", TrackKind::Video);
    hidden.hidden = true;
    hidden.muted = true;
    hidden.locked = true;
    hidden.clips = vec![
        clip("portrait", "portrait", 0),
        clip("landscape", "landscape", 60),
    ];
    p.tracks.push(hidden);
    let before = p.clone();
    for (source, width, height) in [("portrait", 1080, 1920), ("landscape", 2560, 1440)] {
        let q = project_for_export(&p, &ExportResolution::Source(id(source))).unwrap();
        let mut expected = p.clone();
        expected.profile.width = width;
        expected.profile.height = height;
        assert_eq!(q, expected);
    }
    assert_eq!(p, before);
}
#[test]
fn high_native_source_fps_does_not_reinterpret_project_time() {
    let mut p = project();
    let a = p.assets.get_mut(&id("reference")).unwrap();
    a.duration_rate = Rate::new(240, 1).unwrap();
    a.video.as_mut().unwrap().frame_rate = Rate::new(240, 1).unwrap();
    validate(&p).unwrap();
    let q = project_for_export(&p, &ExportResolution::Source(id("reference"))).unwrap();
    let mut expected = p.clone();
    expected.profile.width = 2048;
    expected.profile.height = 1080;
    assert_eq!(q, expected);
    assert_eq!(q.profile.frame_rate, Rate::new(30000, 1001).unwrap());
    assert_eq!(q.profile.sample_rate, 48000);
}
#[test]
fn source_selection_rejects_unknown_unused_and_removed_references() {
    let mut p = project();
    p.assets.insert(id("unused"), asset(2560, 1440));
    assert_invalid(&p, ExportResolution::Source(id("unknown")));
    assert_invalid(&p, ExportResolution::Source(id("unused")));
    p.tracks[0].clips.clear();
    p.transitions.clear();
    assert!(export_source_candidates(&p).is_empty());
    assert_invalid(&p, ExportResolution::Source(id("reference")));
}
#[test]
fn source_selection_rejects_stills_audio_only_and_missing_video_metadata() {
    for kind in ["still", "audio-only", "no-streams"] {
        let mut p = project();
        let a = p.assets.get_mut(&id("reference")).unwrap();
        match kind {
            "still" => a.still_image = true,
            "audio-only" => a.video = None,
            _ => {
                a.video = None;
                a.audio = None;
            }
        }
        assert!(export_source_candidates(&p).is_empty());
        assert_invalid(&p, ExportResolution::Source(id("reference")));
    }
}
#[test]
fn invalid_dimensions_error_without_rounding_or_fallback() {
    for (width, height) in [
        (2049, 1080),
        (2048, 1079),
        (4098, 2160),
        (2160, 4098),
        (14, 1080),
        (1080, 14),
        (0, 1080),
    ] {
        let mut p = project();
        let v = p
            .assets
            .get_mut(&id("reference"))
            .unwrap()
            .video
            .as_mut()
            .unwrap();
        v.width = width;
        v.height = height;
        assert_eq!(export_source_candidates(&p), vec![id("reference")]);
        assert_invalid(&p, ExportResolution::Source(id("reference")));
    }
}
#[test]
fn even_boundary_dimensions_are_preserved_exactly() {
    for (width, height) in [(16, 4096), (4096, 16)] {
        let mut p = project();
        let v = p
            .assets
            .get_mut(&id("reference"))
            .unwrap()
            .video
            .as_mut()
            .unwrap();
        v.width = width;
        v.height = height;
        let q = project_for_export(&p, &ExportResolution::Source(id("reference"))).unwrap();
        assert_eq!((q.profile.width, q.profile.height), (width, height));
    }
}
#[test]
fn prepared_project_is_validated_in_both_resolution_modes() {
    let mut p = project();
    p.markers[0].at = Frame(-1);
    assert_invalid(&p, ExportResolution::Project);
    assert_invalid(&p, ExportResolution::Source(id("reference")));
    let mut p = project();
    p.profile.sample_rate = 44100;
    assert_invalid(&p, ExportResolution::Source(id("reference")));
}
