use shotcut::domain::{
    AssetCatalog, AssetId, AudioInfo, AudioProfile, Clip, DomainError, Edit, Frame, MediaAsset,
    MediaInfo, Project, ProjectProfile, Rate, Track, VideoInfo, apply, validate,
};
use std::path::PathBuf;

fn id(value: &str) -> AssetId {
    AssetId::new(value).unwrap()
}

fn media(frames: i64, rate: Rate, with_audio: bool) -> MediaInfo {
    MediaInfo {
        duration: Frame(frames),
        video: VideoInfo {
            stream_index: 0,
            width: 1920,
            height: 1080,
            frame_rate: rate,
            time_base: Rate::new(1, 90_000).unwrap(),
            start_pts: 4500,
        },
        audio: with_audio.then(|| AudioInfo {
            stream_index: 1,
            codec: "aac".into(),
            sample_rate: 48_000,
            channels: 2,
            time_base: Rate::new(1, 48_000).unwrap(),
            start_pts: 2400,
        }),
    }
}

fn project() -> Project {
    let mut project = Project::default();
    project.assets.insert(
        id("video-a"),
        MediaAsset {
            path: PathBuf::from("media/đoạn phim 日本語.mp4"),
            info: media(300, Rate::new(30, 1).unwrap(), true),
        },
    );
    project.assets.insert(
        id("silent-b"),
        MediaAsset {
            path: PathBuf::from("media/silent.mp4"),
            info: media(150, Rate::new(30, 1).unwrap(), false),
        },
    );
    project
}

fn append(project: &Project, asset: &str, start: i64, end: i64) -> Project {
    apply(
        project,
        Edit::Append {
            asset_id: id(asset),
            in_frame: Frame(start),
            out_frame: Frame(end),
        },
    )
    .unwrap()
}

fn ranges(project: &Project) -> Vec<(&str, i64, i64)> {
    project
        .track
        .clips
        .iter()
        .map(|clip| (clip.asset_id.as_str(), clip.in_frame.0, clip.out_frame.0))
        .collect()
}

#[test]
fn rate_reduces_positive_fractions_including_ntsc() {
    assert_eq!(
        Rate::new(60_000, 2002).unwrap(),
        Rate {
            num: 30_000,
            den: 1001
        }
    );
    assert_eq!(Rate::new(60, 2).unwrap(), Rate { num: 30, den: 1 });
    assert_eq!(
        Rate::new(u32::MAX, u32::MAX).unwrap(),
        Rate { num: 1, den: 1 }
    );
}

#[test]
fn rate_rejects_zero_and_unreduced_raw_values() {
    for (num, den) in [(0, 1), (1, 0), (0, 0)] {
        assert!(matches!(
            Rate::new(num, den),
            Err(DomainError::InvalidRate { .. })
        ));
    }
    assert!(Rate { num: 60, den: 2 }.validate().is_err());
    assert!(Rate { num: 30, den: 1 }.validate().is_ok());
}

#[test]
fn rate_deserialization_reduces_and_rejects_zero() {
    let rate: Rate = serde_json::from_str(r#"{"num":60000,"den":2002}"#).unwrap();
    assert_eq!(rate, Rate::new(30_000, 1001).unwrap());
    assert!(serde_json::from_str::<Rate>(r#"{"num":30,"den":0}"#).is_err());
}

#[test]
fn frame_arithmetic_is_checked_and_keeps_signed_values() {
    assert_eq!(Frame(12).checked_add(Frame(8)).unwrap(), Frame(20));
    assert_eq!(Frame(12).checked_sub(Frame(20)).unwrap(), Frame(-8));
    assert_eq!(
        Frame(i64::MAX).checked_add(Frame(1)),
        Err(DomainError::FrameOverflow)
    );
    assert_eq!(
        Frame(i64::MIN).checked_sub(Frame(1)),
        Err(DomainError::FrameOverflow)
    );
}

#[test]
fn short_media_duration_rounds_up_to_preserve_a_playable_project_frame() {
    let project_rate = Rate::new(30, 1).unwrap();
    let one_source_frame = media(1, Rate::new(60, 1).unwrap(), false);
    assert_eq!(
        one_source_frame.duration_at(project_rate).unwrap(),
        Frame(1)
    );

    let half_project_frame = media(301, Rate::new(60, 1).unwrap(), false);
    assert_eq!(
        half_project_frame.duration_at(project_rate).unwrap(),
        Frame(151)
    );
}

#[test]
fn rational_frame_conversion_is_exact_and_floors_not_rounds() {
    let source = Rate::new(30_000, 1001).unwrap();
    let target = Rate::new(30, 1).unwrap();
    assert_eq!(
        Frame(30_000).rescale_floor(source, target).unwrap(),
        Frame(30_030)
    );
    assert_eq!(
        Frame(1000).rescale_floor(source, target).unwrap(),
        Frame(1001)
    );
    assert_eq!(
        Frame(999).rescale_floor(source, target).unwrap(),
        Frame(999)
    );
    assert_eq!(Frame(-1).rescale_floor(source, target).unwrap(), Frame(-2));
    assert_eq!(Frame(-1).rescale_ceil(source, target).unwrap(), Frame(-1));
    assert_eq!(Frame(1).rescale_ceil(target, source).unwrap(), Frame(1));
    assert_eq!(
        Frame(9_007_199_254_740_993)
            .rescale_floor(target, target)
            .unwrap(),
        Frame(9_007_199_254_740_993)
    );
}

#[test]
fn rational_frame_conversion_checks_rates_and_overflow() {
    let rate = Rate::new(30, 1).unwrap();
    assert!(
        Frame(1)
            .rescale_floor(Rate { num: 0, den: 1 }, rate)
            .is_err()
    );
    assert_eq!(
        Frame(i64::MAX).rescale_floor(Rate::new(1, 1).unwrap(), rate),
        Err(DomainError::FrameOverflow)
    );
}

#[test]
fn default_project_has_the_fixed_export_profile_and_one_empty_track() {
    let project = Project::default();
    assert_eq!(
        project.profile,
        ProjectProfile {
            width: 1280,
            height: 720,
            frame_rate: Rate::new(30, 1).unwrap(),
            pixel_format: "yuv420p".into(),
            audio: AudioProfile {
                codec: "aac".into(),
                channels: 2,
                sample_rate: 48_000
            },
        }
    );
    assert_eq!(project.assets, AssetCatalog::new());
    assert_eq!(project.track, Track { clips: vec![] });
    assert_eq!(project.duration().unwrap(), Frame(0));
    assert_eq!(validate(&project), Ok(()));
}

#[test]
fn append_is_immutable_and_uses_half_open_source_ranges() {
    let original = project();
    let edited = append(&original, "video-a", 10, 100);
    let edited = append(&edited, "silent-b", 0, 75);
    assert!(original.track.clips.is_empty());
    assert_eq!(
        ranges(&edited),
        vec![("video-a", 10, 100), ("silent-b", 0, 75)]
    );
    assert_eq!(edited.track.clips[0].duration().unwrap(), Frame(90));
    assert_eq!(edited.track.duration().unwrap(), Frame(165));
    assert_eq!(edited.assets, original.assets);
    assert_eq!(validate(&edited), Ok(()));
}

#[test]
fn split_at_timeline_playhead_maps_to_trimmed_source_offset() {
    let project = append(&append(&project(), "video-a", 20, 120), "silent-b", 30, 100);
    let split = apply(&project, Edit::Split { at: Frame(125) }).unwrap();
    assert_eq!(
        ranges(&split),
        vec![
            ("video-a", 20, 120),
            ("silent-b", 30, 55),
            ("silent-b", 55, 100)
        ]
    );
    assert_eq!(split.duration().unwrap(), project.duration().unwrap());
    assert_eq!(project.track.clips.len(), 2);
    assert_eq!(split.assets, project.assets);
}

#[test]
fn trim_replaces_source_range_and_ripples_following_clips() {
    let project = append(&append(&project(), "video-a", 0, 100), "silent-b", 0, 90);
    let trimmed = apply(
        &project,
        Edit::Trim {
            clip: 0,
            in_frame: Frame(10),
            out_frame: Frame(70),
        },
    )
    .unwrap();
    assert_eq!(
        ranges(&trimmed),
        vec![("video-a", 10, 70), ("silent-b", 0, 90)]
    );
    assert_eq!(trimmed.duration().unwrap(), Frame(150));
    // Trim can also extend within the available source, not only shrink the current clip.
    let extended = apply(
        &trimmed,
        Edit::Trim {
            clip: 0,
            in_frame: Frame(0),
            out_frame: Frame(300),
        },
    )
    .unwrap();
    assert_eq!(extended.duration().unwrap(), Frame(390));
    assert_eq!(project.duration().unwrap(), Frame(190));
}

#[test]
fn reorder_uses_final_index_and_preserves_duration_and_catalog() {
    let project = append(
        &append(&append(&project(), "video-a", 0, 30), "silent-b", 0, 60),
        "video-a",
        90,
        180,
    );
    let reordered = apply(&project, Edit::Reorder { from: 0, to: 2 }).unwrap();
    assert_eq!(
        ranges(&reordered),
        vec![
            ("silent-b", 0, 60),
            ("video-a", 90, 180),
            ("video-a", 0, 30)
        ]
    );
    let restored = apply(&reordered, Edit::Reorder { from: 2, to: 0 }).unwrap();
    assert_eq!(restored, project);
    assert_eq!(reordered.duration().unwrap(), Frame(180));
    assert_eq!(
        apply(&project, Edit::Reorder { from: 1, to: 1 }).unwrap(),
        project
    );
}

#[test]
fn ripple_delete_removes_only_the_chosen_clip_without_gaps() {
    let project = append(
        &append(&append(&project(), "video-a", 0, 30), "silent-b", 0, 60),
        "video-a",
        90,
        180,
    );
    let deleted = apply(&project, Edit::RippleDelete { clip: 1 }).unwrap();
    assert_eq!(
        ranges(&deleted),
        vec![("video-a", 0, 30), ("video-a", 90, 180)]
    );
    assert_eq!(deleted.duration().unwrap(), Frame(120));
    assert_eq!(deleted.assets, project.assets);
    let deleted = apply(&deleted, Edit::RippleDelete { clip: 1 }).unwrap();
    let empty = apply(&deleted, Edit::RippleDelete { clip: 0 }).unwrap();
    assert_eq!(empty.duration().unwrap(), Frame(0));
    assert_eq!(validate(&empty), Ok(()));
}

#[test]
fn append_rejects_zero_negative_reversed_and_out_of_bounds_ranges() {
    let project = project();
    for (start, end) in [(0, 0), (30, 30), (-1, 30), (60, 30), (0, 301)] {
        assert!(
            apply(
                &project,
                Edit::Append {
                    asset_id: id("video-a"),
                    in_frame: Frame(start),
                    out_frame: Frame(end)
                }
            )
            .is_err(),
            "accepted invalid range [{start}, {end})"
        );
    }
    assert_eq!(
        append(&project, "video-a", 299, 300).duration().unwrap(),
        Frame(1)
    );
    assert!(project.track.clips.is_empty());
}

#[test]
fn split_rejects_endpoints_existing_boundaries_and_outside_playheads() {
    let project = append(&append(&project(), "video-a", 0, 100), "silent-b", 0, 50);
    for at in [-1, 0, 100, 150, 151, i64::MAX] {
        assert!(matches!(
            apply(&project, Edit::Split { at: Frame(at) }),
            Err(DomainError::InvalidSplit { .. })
        ));
    }
    assert!(apply(&Project::default(), Edit::Split { at: Frame(0) }).is_err());
    assert_eq!(project.duration().unwrap(), Frame(150));
}

#[test]
fn trim_rejects_invalid_source_ranges_and_missing_indices() {
    let project = append(&project(), "silent-b", 0, 100);
    for (start, end) in [(-1, 10), (0, 0), (20, 10), (0, 151)] {
        assert!(
            apply(
                &project,
                Edit::Trim {
                    clip: 0,
                    in_frame: Frame(start),
                    out_frame: Frame(end)
                }
            )
            .is_err()
        );
    }
    assert!(matches!(
        apply(
            &project,
            Edit::Trim {
                clip: 1,
                in_frame: Frame(0),
                out_frame: Frame(10)
            }
        ),
        Err(DomainError::ClipIndexOutOfBounds { .. })
    ));
    assert_eq!(ranges(&project), vec![("silent-b", 0, 100)]);
}

#[test]
fn reorder_and_delete_reject_out_of_bounds_indices() {
    let project = append(&project(), "video-a", 0, 100);
    for edit in [
        Edit::Reorder { from: 1, to: 0 },
        Edit::Reorder { from: 0, to: 1 },
        Edit::RippleDelete { clip: 1 },
        Edit::RippleDelete { clip: usize::MAX },
    ] {
        assert!(matches!(
            apply(&project, edit),
            Err(DomainError::ClipIndexOutOfBounds { .. })
        ));
    }
    assert!(apply(&Project::default(), Edit::Reorder { from: 0, to: 0 }).is_err());
}

#[test]
fn unknown_asset_is_a_typed_error_and_not_an_implicit_import() {
    let project = project();
    assert_eq!(
        apply(
            &project,
            Edit::Append {
                asset_id: id("missing"),
                in_frame: Frame(0),
                out_frame: Frame(1)
            }
        ),
        Err(DomainError::UnknownAsset(id("missing")))
    );
}

#[test]
fn missing_audio_remains_none_after_all_edits() {
    let original = project();
    let edited = append(&append(&original, "silent-b", 0, 100), "video-a", 0, 50);
    let edited = apply(&edited, Edit::Split { at: Frame(40) }).unwrap();
    let edited = apply(
        &edited,
        Edit::Trim {
            clip: 0,
            in_frame: Frame(5),
            out_frame: Frame(40),
        },
    )
    .unwrap();
    let edited = apply(&edited, Edit::Reorder { from: 0, to: 2 }).unwrap();
    let edited = apply(&edited, Edit::RippleDelete { clip: 1 }).unwrap();
    assert!(edited.assets[&id("silent-b")].info.audio.is_none());
    assert_eq!(edited.assets, original.assets);
    assert_eq!(validate(&edited), Ok(()));
}

#[test]
fn ntsc_asset_uses_project_frame_ranges_without_split_drift() {
    let mut project = Project::default();
    let info = media(30_000, Rate::new(30_000, 1001).unwrap(), false);
    assert_eq!(
        info.duration_at(project.profile.frame_rate).unwrap(),
        Frame(30_030)
    );
    project.assets.insert(
        id("ntsc"),
        MediaAsset {
            path: "media/ntsc.mp4".into(),
            info,
        },
    );
    let project = append(&project, "ntsc", 0, 30_030);
    let mut split = project.clone();
    for frame in [1, 999, 1000, 1001, 10_001, 30_029] {
        split = apply(&split, Edit::Split { at: Frame(frame) }).unwrap();
    }
    assert_eq!(split.duration().unwrap(), Frame(30_030));
    assert_eq!(split.track.clips.last().unwrap().out_frame, Frame(30_030));
    for pair in split.track.clips.windows(2) {
        assert_eq!(pair[0].out_frame, pair[1].in_frame);
    }
    assert!(
        apply(
            &project,
            Edit::Trim {
                clip: 0,
                in_frame: Frame(0),
                out_frame: Frame(30_031)
            }
        )
        .is_err()
    );
}

#[test]
fn total_duration_and_appending_check_for_i64_overflow() {
    let mut project = project();
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .duration = Frame(i64::MAX);
    let project = append(&project, "video-a", 0, i64::MAX);
    assert_eq!(project.duration().unwrap(), Frame(i64::MAX));
    assert_eq!(
        apply(
            &project,
            Edit::Append {
                asset_id: id("silent-b"),
                in_frame: Frame(0),
                out_frame: Frame(1)
            }
        ),
        Err(DomainError::FrameOverflow)
    );
    let mut invalid = project.clone();
    invalid.track.clips.push(Clip {
        asset_id: id("silent-b"),
        in_frame: Frame(0),
        out_frame: Frame(1),
    });
    assert_eq!(invalid.duration(), Err(DomainError::FrameOverflow));
    assert_eq!(validate(&invalid), Err(DomainError::FrameOverflow));
}

#[test]
fn validate_rejects_corrupt_clips_and_apply_cannot_repair_invalid_input_silently() {
    let mut project = append(&project(), "video-a", 0, 100);
    project.track.clips[0].out_frame = Frame(0);
    assert!(validate(&project).is_err());
    assert!(apply(&project, Edit::RippleDelete { clip: 0 }).is_err());
    project.track.clips[0].out_frame = Frame(301);
    assert!(validate(&project).is_err());
    project.track.clips[0].out_frame = Frame(100);
    project.track.clips[0].asset_id = id("missing");
    assert_eq!(
        validate(&project),
        Err(DomainError::UnknownAsset(id("missing")))
    );
}

#[test]
fn validate_rejects_non_default_profile() {
    let mut project = Project::default();
    project.profile.width = 1920;
    assert_eq!(validate(&project), Err(DomainError::UnsupportedProfile));
    project.profile = ProjectProfile::default();
    project.profile.audio.sample_rate = 44_100;
    assert_eq!(validate(&project), Err(DomainError::UnsupportedProfile));
}

#[test]
fn validate_rejects_invalid_media_metadata_but_accepts_absent_audio() {
    let mut project = project();
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .duration = Frame(0);
    assert!(validate(&project).is_err());
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .duration = Frame(300);
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .video
        .width = 0;
    assert!(validate(&project).is_err());
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .video
        .width = 1920;
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .video
        .frame_rate = Rate { num: 60, den: 2 };
    assert!(validate(&project).is_err());
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .video
        .frame_rate = Rate::new(30, 1).unwrap();
    project
        .assets
        .get_mut(&id("video-a"))
        .unwrap()
        .info
        .audio
        .as_mut()
        .unwrap()
        .channels = 0;
    assert!(validate(&project).is_err());
    project.assets.get_mut(&id("video-a")).unwrap().info.audio = None;
    assert_eq!(validate(&project), Ok(()));
}

#[test]
fn asset_paths_are_project_relative_metadata_not_filesystem_checks() {
    let mut project = project();
    for path in [
        "",
        "../escape.mp4",
        "media/../escape.mp4",
        "C:\\absolute.mp4",
        "C:drive-relative.mp4",
        "\\\\server\\share\\clip.mp4",
    ] {
        project.assets.get_mut(&id("video-a")).unwrap().path = PathBuf::from(path);
        assert!(
            matches!(
                validate(&project),
                Err(DomainError::InvalidAssetPath { .. })
            ),
            "accepted {path:?}"
        );
    }
    project.assets.get_mut(&id("video-a")).unwrap().path = "not-present/é 日本語.mp4".into();
    // File presence and missing-media diagnostics belong to project_io, not the domain.
    assert_eq!(validate(&project), Ok(()));
}

#[test]
fn stable_asset_ids_and_unicode_metadata_survive_json_round_trip() {
    let project = append(&append(&project(), "video-a", 10, 100), "silent-b", 0, 100);
    let json = serde_json::to_string(&project).unwrap();
    let reopened: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(reopened, project);
    assert_eq!(reopened.duration().unwrap(), Frame(190));
    assert!(json.contains("đoạn phim 日本語.mp4"));
    assert_eq!(
        serde_json::to_string(&id("stable-id")).unwrap(),
        "\"stable-id\""
    );
    assert_eq!(id("stable-id").to_string(), "stable-id");
    assert!(AssetId::new("").is_err());
    assert!(AssetId::new(" \t").is_err());
    assert!(serde_json::from_str::<AssetId>("\"\"").is_err());
    assert_eq!(validate(&reopened), Ok(()));
}
#[test]
fn rejects_windows_prefix_and_ads_syntax_in_every_portable_path_component() {
    for path in [
        "C:outside.mp4",
        "C:/outside.mp4",
        "C:\\outside.mp4",
        "media/C:outside.mp4",
        "media\\C:outside.mp4",
        "media/nested/D:outside.mp4",
        "media\\nested\\D:outside.mp4",
        "media/C:/outside.mp4",
        "media\\C:\\outside.mp4",
        "media/clip.mp4:stream",
        "media\\clip.mp4:stream",
        "media:stream/clip.mp4",
    ] {
        let mut p = project();
        p.assets.get_mut(&id("video-a")).unwrap().path = path.into();
        assert!(
            matches!(validate(&p), Err(DomainError::InvalidAssetPath { .. })),
            "accepted {path:?}"
        );
    }
}
