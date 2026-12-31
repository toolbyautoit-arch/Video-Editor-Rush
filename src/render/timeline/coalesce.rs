//! Coalesce only neutral cuts in an already validated render snapshot. The source
//! grid and the absolute timeline grid must agree at *every* audio boundary.
use super::graph;
use crate::{
    render::RenderError,
    timeline::{self, Clip, Effects, Project, Rate, TrackKind},
};

pub(super) fn snapshot(project: &Project) -> Result<Option<Project>, RenderError> {
    // Keep transition IDs, layer/routing order and the original 256-clip renderer
    // limit intact. Empty tracks (e.g. the default A1) need no input slots.
    let mut tracks = project.tracks.iter().filter(|t| !t.clips.is_empty());
    let Some(track) = tracks.next() else {
        return Ok(None);
    };
    if !project.transitions.is_empty()
        || tracks.next().is_some()
        || track.kind != TrackKind::Video
        || track.hidden
        || track.muted
        || !(2..=256).contains(&track.clips.len())
    {
        return Ok(None);
    }
    // graph::compile validates its own argument too, but a bad ID or effect
    // window in a removed clip must never escape validation.
    timeline::validate(project).map_err(|e| RenderError::Invalid(e.to_string()))?;
    let mut render = project.clone();
    Ok(compact(&mut render).then_some(render))
}

pub(super) fn compact(project: &mut Project) -> bool {
    let rate = project.profile.frame_rate;
    let mut changed = false;
    for track in &mut project.tracks {
        // dedup_by passes the later element first; only extend the retained
        // clip, never sort, shift, or bridge a source/timeline discontinuity.
        track.clips.dedup_by(|right, left| {
            if left.asset_id != right.asset_id
                || left.out_frame != right.in_frame
                || left.end().ok() != Some(right.start)
            {
                return false;
            }
            let asset = &project.assets[&left.asset_id];
            if asset.still_image
                || asset.video.is_none()
                || !compatible(left, rate, asset.audio.is_some())
                || !compatible(right, rate, asset.audio.is_some())
            {
                return false;
            }
            left.out_frame = right.out_frame;
            changed = true;
            true
        });
    }
    changed
}

fn compatible(clip: &Clip, rate: Rate, audio: bool) -> bool {
    let fx = &clip.effects;
    // A split changes offset and preserves length. Neither drives a filter for
    // neutral effects; require every other field (including routing and keys).
    let neutral = Effects {
        offset: fx.offset,
        ..Effects::neutral(fx.length)
    };
    if clip.speed.num != clip.speed.den
        || clip.in_frame.den != 1
        || clip.out_frame.den != 1
        || *fx != neutral
    {
        return false;
    }
    if !audio {
        return true;
    }
    // At fractional rates the same number of frames may span a different
    // number of samples. Merging would remove a per-cut trim or pad.
    let aligned = || {
        let sample = |n| graph::samples(n, rate).ok();
        let source = sample(clip.out_frame.num)? - sample(clip.in_frame.num)?;
        let timeline = sample(clip.end().ok()?.0)? - sample(clip.start.0)?;
        Some(source == timeline)
    };
    aligned() == Some(true)
}

#[cfg(test)]
mod tests {
    use crate::{
        media::Toolchain,
        render::timeline::{self, TimelineRenderPlan},
        timeline::{
            Asset, AssetId, AudioInfo, Clip, Effects, Frame, Interpolation, Keyframe, Project,
            Rate, SourceFrame, Transition, TransitionKind, VideoInfo,
        },
    };
    use std::path::Path;

    // Compile real plans/jobs without running a decoder. Only a regular local file is needed.
    const ROOT: &str = env!("CARGO_MANIFEST_DIR");

    fn cuts(count: i64, frames: i64) -> Project {
        let mut p = Project::default();
        let rate = p.profile.frame_rate;
        let id = AssetId::new("av").unwrap();
        p.assets.insert(
            id.clone(),
            Asset {
                path: "Cargo.toml".into(),
                duration: Frame(1000),
                duration_rate: rate,
                video: Some(VideoInfo {
                    stream_index: 0,
                    width: 1280,
                    height: 720,
                    frame_rate: rate,
                    time_base: Rate::new(1, 15360).unwrap(),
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
        for i in 0..count {
            let start = i * frames;
            p.tracks[0].clips.push(Clip {
                id: format!("cut{i}"),
                asset_id: id.clone(),
                start: Frame(start),
                in_frame: SourceFrame::integer(start),
                out_frame: SourceFrame::integer(start + frames),
                speed: Rate::new(1, 1).unwrap(),
                effects: Effects {
                    offset: Frame(start),
                    ..Effects::neutral(Frame(count * frames))
                },
            });
        }
        p
    }

    fn compile(p: &Project) -> TimelineRenderPlan {
        timeline::compile(p, Path::new(ROOT)).unwrap()
    }

    #[test]
    fn twenty_splits_match_one_input_for_export_and_both_playback_jobs() {
        let p = cuts(20, 30);
        let original = p.clone();
        let plan = compile(&p);
        let single = compile(&cuts(1, 600));
        assert_eq!(p, original);
        assert_eq!(plan.project(), &original);
        assert_eq!(plan.total_frames(), 600);
        assert_eq!(plan.inputs(), single.inputs());
        assert_eq!(plan.input_args(), single.input_args());
        assert_eq!(plan.filtergraph(), single.filtergraph());
        assert!(plan.filtergraph().contains("atrim=end_sample=960000"));
        let tools = Toolchain {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        for at in [Frame(0), Frame(30), Frame(571)] {
            assert_eq!(
                plan.video_job(&tools, at).unwrap().args,
                single.video_job(&tools, at).unwrap().args
            );
            assert_eq!(
                plan.audio_job(&tools, at).unwrap().args,
                single.audio_job(&tools, at).unwrap().args
            );
        }
    }

    #[test]
    fn playback_shares_decoders_for_aligned_fast_forward_cuts_and_keeps_audio_edges() {
        let tools = Toolchain {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        let mut p = cuts(20, 30);
        for clip in &mut p.tracks[0].clips {
            clip.start.0 /= 2;
            clip.speed = Rate::new(2, 1).unwrap();
        }
        let plan = compile(&p);
        assert_eq!(plan.inputs().len(), 20);
        for at in [Frame(0), Frame(98), Frame(292)] {
            let video = plan.video_job(&tools, at).unwrap();
            let audio = plan.audio_job(&tools, at).unwrap();
            assert_eq!(video.args.iter().filter(|a| *a == "-i").count(), 1);
            assert_eq!(audio.args.iter().filter(|a| *a == "-i").count(), 1);
            let filter = audio
                .args
                .windows(2)
                .find(|p| p[0] == "-/filter_complex" || p[0] == "-filter_complex")
                .unwrap();
            let audio = if filter[0] == "-/filter_complex" {
                std::fs::read_to_string(&filter[1]).unwrap()
            } else {
                filter[1].to_string_lossy().into_owned()
            };
            assert_eq!(audio.matches("atempo=2").count(), (20 - at.0 / 15) as usize);
        }
        p.tracks[0].clips[3].effects.scale.value = 1_500_000;
        let video = compile(&p).video_job(&tools, Frame(0)).unwrap();
        assert_eq!(video.args.iter().filter(|a| *a == "-i").count(), 3);
    }

    #[test]
    fn respects_cuts_on_either_side_of_effects_and_audio_routing() {
        let mut p = cuts(5, 10);
        for change in [
            (|e: &mut Effects| e.volume.value = -1000) as fn(&mut Effects),
            |e| e.fade_in = Frame(1),
            |e| e.fade_out = Frame(1),
            |e| e.audio_muted = true,
            |e| e.enabled = false,
            |e| e.crop.left = 1,
            |e| {
                e.opacity.keys.push(Keyframe {
                    at: Frame(1),
                    value: 1_000_000,
                    interpolation: Interpolation::Linear,
                })
            },
        ] {
            let e = &mut p.tracks[0].clips[2].effects;
            *e = Effects::neutral(Frame(10));
            change(e);
            assert_eq!(compile(&p).inputs().len(), 3);
        }
    }

    #[test]
    fn mixed_runs_preserve_later_input_slots_and_audio_routing_on_seek() {
        let mut p = cuts(5, 10);
        let id = AssetId::new("middle").unwrap();
        let mut asset = p.assets.values().next().unwrap().clone();
        asset.path = "Cargo.lock".into();
        p.assets.insert(id.clone(), asset);
        p.tracks[0].clips[2].asset_id = id;
        p.tracks[0].clips[2].effects.audio_muted = true;
        let plan = compile(&p);
        let tools = Toolchain {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        };
        // Reference has explicit runs [0,20), [20,30), [30,50).
        let clips = &mut p.tracks[0].clips;
        clips[0].out_frame = SourceFrame::integer(20);
        clips[3].out_frame = SourceFrame::integer(50);
        clips.remove(4);
        clips.remove(1);
        let reference = compile(&p);
        assert_eq!(plan.inputs().len(), 3);
        assert_eq!(plan.inputs(), reference.inputs());
        assert_eq!(plan.filtergraph(), reference.filtergraph());
        let at = Frame(20);
        assert_eq!(
            plan.video_job(&tools, at).unwrap().args,
            reference.video_job(&tools, at).unwrap().args
        );
        assert_eq!(
            plan.audio_job(&tools, at).unwrap().args,
            reference.audio_job(&tools, at).unwrap().args
        );
    }

    #[test]
    fn rejects_discontinuous_assets_ranges_and_speed() {
        let p = cuts(2, 10);
        for change in [
            (|p: &mut Project| p.tracks[0].clips[1].start = Frame(11)) as fn(&mut Project),
            |p| p.tracks[0].clips[1].in_frame = SourceFrame::integer(11),
            |p| p.tracks[0].clips[0].in_frame = SourceFrame::new(1, 2).unwrap(),
            |p| p.tracks[0].clips[1].out_frame = SourceFrame::new(39, 2).unwrap(),
            |p| p.tracks[0].clips[1].speed = Rate::new(2, 1).unwrap(),
            |p| p.assets.values_mut().next().unwrap().still_image = true,
            |p| {
                let other = AssetId::new("other").unwrap();
                p.assets
                    .insert(other.clone(), p.assets.values().next().unwrap().clone());
                p.tracks[0].clips[1].asset_id = other;
            },
        ] {
            let mut variant = p.clone();
            change(&mut variant);
            assert_eq!(compile(&variant).inputs().len(), 2);
        }
    }

    #[test]
    fn checks_each_sample_span_not_just_the_sum_at_ntsc() {
        // Samples per frame repeat as 1601,1602,1601,1602,1602. A shift of one
        // can cancel in the total while removing one clip's padding/trimming.
        for (source, start, expected) in [(1, 0, 2), (3, 0, 2), (3, 1, 2), (5, 0, 1)] {
            let mut p = cuts(2, 1);
            p.profile.frame_rate = Rate::new(30_000, 1001).unwrap();
            for c in &mut p.tracks[0].clips {
                c.in_frame.num += source;
                c.out_frame.num += source;
                c.start.0 += start;
            }
            assert_eq!(compile(&p).inputs().len(), expected);
        }
    }

    #[test]
    fn leaves_transition_neighbors_intact() {
        let mut p = cuts(3, 10);
        p.tracks[0].clips[2].start = Frame(17);
        p.transitions.push(Transition {
            id: "mix".into(),
            left_clip: "cut1".into(),
            right_clip: "cut2".into(),
            duration: Frame(3),
            kind: TransitionKind::Crossfade,
        });
        assert_eq!(compile(&p).inputs().len(), 3);
    }

    #[test]
    fn validates_original_before_any_cut_can_disappear() {
        let mut duplicate = cuts(3, 10);
        duplicate.tracks[0].clips[2].id = "cut0".into();
        let mut invalid_effect = cuts(3, 10);
        invalid_effect.tracks[0].clips[2].effects.length = Frame(0);
        let mut overlap = cuts(3, 10);
        overlap.tracks[0].clips[2].start = Frame(19);
        for p in [duplicate, invalid_effect, overlap, cuts(257, 1)] {
            assert!(timeline::compile(&p, Path::new(ROOT)).is_err());
        }
    }
}
