use shotcut::timeline::*;

fn project() -> Project {
    let mut p = Project::default();
    let asset = AssetId::new("asset").unwrap();
    p.assets.insert(
        asset.clone(),
        Asset {
            path: "never-opened.mp4".into(),
            duration: Frame(300),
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
        },
    );
    p.tracks[1].kind = TrackKind::Video;
    for (t, ids) in [(0, vec!["a", "b", "c"]), (1, vec!["u", "v"])] {
        for (n, id) in ids.into_iter().enumerate() {
            p.tracks[t].clips.push(Clip {
                id: id.into(),
                asset_id: asset.clone(),
                start: Frame(n as i64 * 20),
                in_frame: SourceFrame::integer(0),
                out_frame: SourceFrame::integer(30),
                speed: Rate::new(1, 1).unwrap(),
                effects: Effects::neutral(Frame(30)),
            });
        }
    }
    for (id, left, right) in [("ab", "a", "b"), ("bc", "b", "c"), ("uv", "u", "v")] {
        p.transitions.push(Transition {
            id: id.into(),
            left_clip: left.into(),
            right_clip: right.into(),
            duration: Frame(10),
            kind: TransitionKind::Crossfade,
        });
    }
    p.source_ranges.insert(
        asset.clone(),
        SourceRange {
            in_frame: SourceFrame::integer(5),
            out_frame: SourceFrame::integer(80),
        },
    );
    p.media_bins.push(MediaBin {
        id: "bin".into(),
        name: "Keep".into(),
    });
    p.asset_bins.insert(asset, "bin".into());
    let mut subtitles = SubtitleTrack::new("subtitles", "Captions");
    subtitles.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(0),
        end: Frame(10),
        text: "Keep".into(),
        style: TextStyle::default(),
    });
    p.subtitle_tracks.push(subtitles);
    p.markers.push(Marker {
        at: Frame(12),
        label: "Keep".into(),
    });
    p.notes = "Preserve document metadata".into();
    validate(&p).unwrap();
    p
}

#[test]
fn remove_with_contents_removes_incident_transitions_not_assets() {
    let p = project();
    let original = p.clone();
    let q = apply(
        &p,
        Edit::RemoveTrackWithContents {
            track: "track-1".into(),
        },
    )
    .unwrap();
    let mut expected = p.clone();
    expected.tracks.remove(0);
    expected.transitions.retain(|e| e.id == "uv");
    assert_eq!(
        q, expected,
        "only the target track and its incident transitions leave the document"
    );
    assert_eq!(p, original, "immutable apply must not touch its input");
    validate(&q).unwrap();
}

#[test]
fn legacy_remove_track_rejects_contents() {
    let p = project();
    assert!(matches!(
        apply(
            &p,
            Edit::RemoveTrack {
                track: "track-1".into()
            }
        ),
        Err(Error::Invalid(_))
    ));
    let mut empty = Project::default();
    let q = apply(
        &empty,
        Edit::RemoveTrack {
            track: "track-1".into(),
        },
    )
    .unwrap();
    empty.tracks.remove(0);
    assert_eq!(q, empty);
}

#[test]
fn unknown_and_locked_tracks_reject_without_mutation() {
    let mut p = project();
    p.tracks[0].locked = true;
    let original = p.clone();
    for edit in [
        Edit::RemoveTrackWithContents {
            track: "missing".into(),
        },
        Edit::RemoveTrack {
            track: "missing".into(),
        },
    ] {
        assert!(matches!(apply(&p, edit), Err(Error::NotFound(_))));
    }
    for edit in [
        Edit::RemoveTrackWithContents {
            track: "track-1".into(),
        },
        Edit::RemoveTrack {
            track: "track-1".into(),
        },
    ] {
        assert!(matches!(apply(&p, edit), Err(Error::Locked(_))));
    }
    assert_eq!(p, original);
}

#[test]
fn last_media_track_can_be_removed_with_or_without_contents() {
    for populated in [false, true] {
        let mut p = project();
        p.tracks.truncate(1);
        p.transitions.retain(|e| e.id != "uv");
        if !populated {
            p.tracks[0].clips.clear();
            p.transitions.clear();
        }
        let q = apply(
            &p,
            Edit::RemoveTrackWithContents {
                track: "track-1".into(),
            },
        )
        .unwrap();
        assert!(q.tracks.is_empty());
        assert!(q.transitions.is_empty());
        assert_eq!(q.assets, p.assets);
        assert_eq!(q.subtitle_tracks, p.subtitle_tracks);
        validate(&q).unwrap();
    }
}

#[test]
fn removal_in_failed_batch_is_atomic() {
    let p = project();
    let original = p.clone();
    assert!(
        apply(
            &p,
            Edit::Batch(vec![
                Edit::RemoveTrackWithContents {
                    track: "track-1".into()
                },
                Edit::RemoveTrackWithContents {
                    track: "missing".into()
                },
            ])
        )
        .is_err()
    );
    assert_eq!(p, original);
}
