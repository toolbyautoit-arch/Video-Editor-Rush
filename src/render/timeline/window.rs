//! Window source decoding and pixel work without shifting the project grid.
use super::{TimelineRenderPlan, effects, graph, subtitles};
use crate::{
    render::RenderError,
    timeline::{Asset, Clip, Rate, TrackKind},
};
use std::ffi::OsString;

/// Range-trimming rotation or animated scale changed FFmpeg pixels despite
/// retained clocks (scale combined with alpha/color can also fail mid-stream).
/// Until exact suffix parity is proven, keep these on the original path.
/// Gate the whole immutable plan, as for transitions, rather than mix clocks.
pub(super) fn eligible(plan: &TimelineRenderPlan) -> bool {
    plan.project.transitions.is_empty()
        && !plan
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video && !t.hidden)
            .flat_map(|t| &t.clips)
            .any(|c| {
                c.effects.enabled
                    && (effects::nonneutral(&c.effects.rotation, 0)
                        || !c.effects.scale.keys.is_empty())
            })
}

/// Return the input seek, skipped clip frames and remaining source range.
fn seek_range(
    asset: &Asset,
    clip: &Clip,
    rate: Rate,
    first: i64,
    grid: bool,
) -> Option<(String, i64, Clip)> {
    let video = asset.video.as_ref()?;
    if asset.still_image
        || video.start_pts != 0
        || asset.audio.as_ref().is_some_and(|a| a.start_pts != 0)
        || video.frame_rate.num < video.frame_rate.den
    {
        return None;
    }
    // One period is a second at integer rates, or 1001 ms at common NTSC
    // rates. Require an exact shift in the media and project time bases.
    let (frames, millis) = match rate.den {
        1 => (i64::from(rate.num), 1000),
        1001 if rate.num.is_multiple_of(1000) => (i64::from(rate.num / 1000), 1001),
        _ => return None,
    };
    let target = clip.integer_source_frame(first)?;
    // Keep one period of preroll for VFR holds on unverified inputs.
    let periods = target / frames - i64::from(!grid);
    let ms = periods.checked_mul(millis)?;
    if ms <= 0
        || (i128::from(ms) * i128::from(video.time_base.den))
            % (1000 * i128::from(video.time_base.num))
            != 0
    {
        return None;
    }
    let time = if ms % 1000 == 0 {
        (ms / 1000).to_string()
    } else {
        format!("{}.{:03}", ms / 1000, ms % 1000)
    };
    let origin = periods * frames;
    let mut remaining = clip.clone();
    // Restart sampling at the exact requested source picture. Rounding the
    // skipped output count at a seek boundary would change odd/even phase.
    remaining.in_frame.num = target - origin;
    remaining.out_frame.num -= origin;
    Some((time, first, remaining))
}

/// Seek video only. Audio uses the original sample clock and must never
/// share an input with these seek options.
pub(super) fn mapped_range(
    index: usize,
    asset: &Asset,
    clip: &Clip,
    rate: Rate,
    first: i64,
    args: &mut Vec<OsString>,
) -> Result<(String, i64), RenderError> {
    mapped_input(index, asset, clip, rate, first, args, false)
}

fn mapped_input(
    index: usize,
    asset: &Asset,
    clip: &Clip,
    rate: Rate,
    first: i64,
    args: &mut Vec<OsString>,
    grid: bool,
) -> Result<(String, i64), RenderError> {
    let stream = asset
        .video
        .as_ref()
        .expect("visible video layer")
        .stream_index;
    let Some((seconds, skipped, remaining)) = seek_range(asset, clip, rate, first, grid) else {
        return Ok((graph::mapped_video(index, stream, clip, rate)?, 0));
    };
    // Keep negative preroll PTS: the last frame before -ss may be held across
    // a VFR gap. Start the project grid at the seek, not the first keyframe.
    let mapped = graph::mapped_video(index, stream, &remaining, rate)?;
    let fps = format!("{}/{}", rate.num, rate.den);
    let prefix = format!("[{index}:{stream}]setpts=PTS-STARTPTS,fps={fps},");
    let tail = mapped
        .strip_prefix(&prefix)
        .ok_or_else(|| RenderError::Invalid("unexpected video mapping prefix".into()))?;
    args.extend(["-ss".into(), seconds.into(), "-noaccurate_seek".into()]);
    Ok((
        format!("[{index}:{stream}]fps={fps}:start_time=0,{tail}"),
        skipped,
    ))
}

/// A scrub pipe may prefetch a short suffix, but must not open an unrelated
/// future video source. `plan` already has contiguous neutral cuts coalesced.
pub(super) fn scrub_end(plan: &TimelineRenderPlan, start: i64) -> i64 {
    const SCRUB_FRAMES: i64 = 30;
    let end = plan.total_frames.min(start + SCRUB_FRAMES);
    plan.project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Video && !track.hidden)
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.start.0 > start && plan.project.assets[&clip.asset_id].video.is_some())
        .map(|clip| clip.start.0)
        .fold(end, i64::min)
}

// A split at integer speed preserves sample phase only if the left cut ends
// exactly on a speed step. Fold video here, independently of per-cut atempo,
// gain, fades and audio routing. Keep original slot numbers for later inputs.
fn can_extend(left: &Clip, right: &Clip) -> bool {
    let plain = |clip: &Clip| {
        let fx = &clip.effects;
        !fx.enabled || (!effects::visual(fx) && fx.fade_in.0 == 0 && fx.fade_out.0 == 0)
    };
    left.speed.num > 1
        && left.speed.den == 1
        && left.speed == right.speed
        && left.asset_id == right.asset_id
        && left.out_frame == right.in_frame
        && left.in_frame.den == 1
        && left.out_frame.den == 1
        && right.out_frame.den == 1
        && (left.out_frame.num - left.in_frame.num) % i64::from(left.speed.num) == 0
        && left.end().ok() == Some(right.start)
        && plain(left)
        && plain(right)
}

pub(super) fn build(
    plan: &TimelineRenderPlan,
    start: i64,
    end: i64,
    args: &mut Vec<OsString>,
    stream: graph::Stream,
) -> Result<String, RenderError> {
    debug_assert!(plan.project.transitions.is_empty());
    let p = &plan.project.profile;
    let rate = p.frame_rate;
    let fps = format!("{}/{}", rate.num, rate.den);
    let count = end - start;
    let mut parts = vec![format!(
        "color=c=black:s={}x{}:r={fps},trim=end_frame={count},settb={}/{},setpts=N+{start}[base0]",
        p.width, p.height, rate.den, rate.num
    )];
    let mut index = 0;
    let mut layer = 0;
    let mut slot = 0;
    for track in &plan.project.tracks {
        let mut clips = track.clips.iter().peekable();
        while let Some(clip) = clips.next() {
            let original = slot;
            slot += 1;
            let asset = &plan.project.assets[&clip.asset_id];
            let mut run = std::borrow::Cow::Borrowed(clip);
            if stream == graph::Stream::Video
                && track.kind == TrackKind::Video
                && !asset.still_image
            {
                while let Some(next) = clips.next_if(|next| can_extend(&run, next)) {
                    run.to_mut().out_frame = next.out_frame;
                    slot += 1;
                }
            }
            let clip = run.as_ref();
            let clip_end = clip
                .end()
                .map_err(|e| RenderError::Invalid(e.to_string()))?
                .0;
            let begin = start.max(clip.start.0);
            let finish = end.min(clip_end);
            if track.kind == TrackKind::Video
                && !track.hidden
                && begin < finish
                && asset.video.is_some()
            {
                let first = begin - clip.start.0;
                let last = finish - clip.start.0;
                let grid = stream == graph::Stream::GridScrub;
                let (mapped, skipped) = mapped_input(index, asset, clip, rate, first, args, grid)?;
                parts.push(mapped);
                // Rebase only the trim; effects still use the original clip clock.
                parts.push(format!("[src{index}]trim=start_frame={}:end_frame={},settb={}/{},setpts=N[window{index}]", first - skipped, last - skipped, rate.den, rate.num));
                effects::video_at(
                    &mut parts,
                    &format!("window{index}"),
                    &format!("fx{index}"),
                    &clip.effects,
                    (p.width, p.height),
                    &fps,
                    (index, first),
                );
                parts.push(format!(
                    "[fx{index}]settb={}/{},setpts=N+{begin}[placed{index}]",
                    rate.den, rate.num
                ));
                // Overlay t is already ABSOLUTE. Subtract the ORIGINAL clip start,
                // not begin; adding `first` again would double-count the seek.
                let c =
                    effects::clock(&clip.effects, &format!("round(t*({fps}))-{}", clip.start.0));
                let (x, y) = if clip.effects.enabled {
                    (
                        effects::scalar(&clip.effects.x, &c),
                        effects::scalar(&clip.effects.y, &c),
                    )
                } else {
                    ("0".into(), "0".into())
                };
                parts.push(format!("[base{layer}][placed{index}]overlay=x='(main_w-overlay_w)/2+({x})':y='(main_h-overlay_h)/2+({y})':eval=frame:eof_action=pass:repeatlast=0:format=auto:enable='gte(round(t*({fps})),{begin})*lt(round(t*({fps})),{finish})'[base{}]",layer+1));
                layer += 1;
                if grid {
                    // Only one visible video input is admitted in this mode.
                    args.extend(["-threads:v".into(), "6".into()]);
                } else if stream == graph::Stream::Video && plan.inputs.len() > 2 {
                    // Don't allocate a machine-sized thread pool for every
                    // future clip while the first one is starting up.
                    args.extend(["-threads:v".into(), "2".into()]);
                }
                plan.append_input(args, original, stream == graph::Stream::Scrub);
                index += 1;
            }
        }
    }
    let output = subtitles::append(&mut parts, &format!("base{layer}"), &plan.captions, start);
    parts.push(format!(
        "[{output}]trim=end_frame={count},format=rgba[vout]"
    ));
    let graph = parts.join(";");
    if graph.len() > 1_000_000 {
        return Err(RenderError::Invalid(
            "filtergraph exceeds 1MB resource bound".into(),
        ));
    }
    Ok(graph)
}

#[cfg(test)]
mod scrub_tests {
    use super::*;
    use crate::{
        media::{self, CancelToken, JobSpec, Toolchain},
        render::timeline,
        timeline::{AssetId, Effects, Frame, Project, SourceFrame, Transition, TransitionKind},
    };
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn moving(name: &str) -> (Fixture, Toolchain, Project) {
        let tools = Toolchain::discover().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("scrub-window-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let fixture = Fixture(root);
        let path = fixture.0.join("moving.mp4");
        let mut create = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: [
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=64x48:r=30:d=4",
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-g",
                "24",
            ]
            .map(Into::into)
            .to_vec(),
        };
        create.args.push(path.clone().into_os_string());
        run(&create);
        let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
        asset.path = "moving.mp4".into();
        let mut p = Project::default();
        p.profile.width = 64;
        p.profile.height = 48;
        let id = AssetId::new("moving").unwrap();
        p.assets.insert(id.clone(), asset);
        p.tracks[0].clips.push(Clip {
            id: "first".into(),
            asset_id: id,
            start: Frame(0),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(90),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(90)),
        });
        (fixture, tools, p)
    }

    fn run(job: &JobSpec) -> Vec<u8> {
        media::run(job, &CancelToken::default()).unwrap().stdout
    }

    fn check_prefix(plan: &TimelineRenderPlan, tools: &Toolchain, at: i64, frames: usize) {
        let video = plan.video_job(tools, Frame(at)).unwrap();
        let scrub = plan.scrub_job(tools, at).unwrap();
        let count = |job: &JobSpec| {
            job.args.windows(2).find(|a| a[0] == "-frames:v").unwrap()[1]
                .to_str()
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        assert_eq!(count(&video), (plan.total_frames() - at) as usize);
        assert_eq!(count(&scrub), frames);
        let expected = run(&video);
        let actual = run(&scrub);
        assert_eq!(actual.len(), frames * 64 * 48 * 4);
        assert!(actual == expected[..actual.len()], "wrong pixels at {at}");
    }

    #[test]
    fn scrub_crosses_coalesced_cuts_but_never_opens_the_next_source() {
        let (dir, tools, mut p) = moving("cuts");
        let mut right = p.tracks[0].clips[0].clone();
        p.tracks[0].clips[0].out_frame = SourceFrame::integer(20);
        right.id = "right".into();
        right.start = Frame(20);
        right.in_frame = SourceFrame::integer(20);
        right.effects.offset = Frame(20);
        let mut future = right.clone();
        let mut asset = p.assets[&right.asset_id].clone();
        asset.path = "later.mp4".into();
        fs::copy(dir.0.join("moving.mp4"), dir.0.join(&asset.path)).unwrap();
        future.asset_id = AssetId::new("future").unwrap();
        p.assets.insert(future.asset_id.clone(), asset);
        future.id = "future".into();
        future.start = Frame(100);
        future.out_frame = SourceFrame::integer(40);
        p.tracks[0].clips.extend([right, future]);
        let plan = timeline::compile(&p, &dir.0).unwrap();
        assert_eq!(plan.inputs().len(), 2);
        for at in [i64::MIN, -1, 120, i64::MAX] {
            assert!(plan.scrub_job(&tools, at).is_err());
        }
        for (at, frames) in [(15, 30), (73, 27), (90, 10), (100, 20), (119, 1)] {
            check_prefix(&plan, &tools, at, frames);
        }
        fs::remove_file(dir.0.join("later.mp4")).unwrap();
        let job = plan.scrub_job(&tools, 73).unwrap();
        assert_eq!(job.args.iter().filter(|a| *a == "-i").count(), 1);
        assert!(
            job.args
                .windows(3)
                .any(|a| a[0] == "-threads:v" && a[1] == "2" && a[2] == "-i")
        );
        assert_eq!(run(&job).len(), 27 * 64 * 48 * 4);
    }

    #[test]
    fn scrub_transition_uses_distinct_file_from_preview_and_full_playback() {
        let (dir, tools, mut p) = moving("transition");
        let mut right = p.tracks[0].clips[0].clone();
        right.id = "right".into();
        right.start = Frame(80);
        right.out_frame = SourceFrame::integer(40);
        p.tracks[0].clips.push(right);
        p.transitions.push(Transition {
            id: "mix".into(),
            left_clip: "first".into(),
            right_clip: "right".into(),
            duration: Frame(10),
            kind: TransitionKind::Crossfade,
        });
        let plan = timeline::compile(&p, &dir.0).unwrap();
        for (at, frames) in [(73, 7), (80, 30)] {
            let preview =
                timeline::preview(&plan, &tools, Frame(at), &CancelToken::default()).unwrap();
            check_prefix(&plan, &tools, at, frames);
            let scrub = plan.scrub_job(&tools, at).unwrap();
            let graph_path = scrub
                .args
                .windows(2)
                .find(|a| a[0] == "-/filter_complex")
                .unwrap();
            let graph = fs::read_to_string(&graph_path[1]).unwrap();
            assert!(graph.contains(&format!(
                "trim=start_frame={at}:end_frame={},setpts=PTS-STARTPTS[stream]",
                at + frames as i64
            )));
            assert!(run(&scrub).starts_with(&preview.rgba));
        }
    }
}
