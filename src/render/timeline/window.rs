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
fn seek_range(asset: &Asset, clip: &Clip, rate: Rate, first: i64) -> Option<(i64, i64, Clip)> {
    let video = asset.video.as_ref()?;
    if asset.still_image
        || video.start_pts != 0
        || asset.audio.as_ref().is_some_and(|a| a.start_pts != 0)
        || video.frame_rate.num < video.frame_rate.den
        || rate.den != 1
        || clip.speed.num != clip.speed.den
        || clip.in_frame.den != 1
        || clip.out_frame.den != 1
    {
        return None;
    }
    let fps = i64::from(rate.num);
    // Keep at least a second for native-to-project resampling before the window.
    let seconds = clip.in_frame.num.checked_add(first)? / fps - 1;
    if seconds <= 0 || seconds % i64::from(video.time_base.num) != 0 {
        return None;
    }
    let origin = seconds * fps;
    let skipped = (origin - clip.in_frame.num).max(0);
    let mut remaining = clip.clone();
    remaining.in_frame.num = (clip.in_frame.num - origin).max(0);
    remaining.out_frame.num -= origin;
    Some((seconds, skipped, remaining))
}

pub(super) fn build(
    plan: &TimelineRenderPlan,
    start: i64,
    end: i64,
    args: &mut Vec<OsString>,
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
    let mut seeks = Vec::new();
    for track in &plan.project.tracks {
        for clip in &track.clips {
            let asset = &plan.project.assets[&clip.asset_id];
            let clip_end = clip
                .end()
                .map_err(|e| RenderError::Invalid(e.to_string()))?
                .0;
            let begin = start.max(clip.start.0);
            let finish = end.min(clip_end);
            if track.kind == TrackKind::Video
                && !track.hidden
                && begin < finish
                && let Some(v) = &asset.video
            {
                let first = begin - clip.start.0;
                let last = finish - clip.start.0;
                let mut skipped = 0;
                if let Some((seconds, offset, remaining)) = seek_range(asset, clip, rate, first) {
                    let mapped = graph::mapped_video(index, v.stream_index, &remaining, rate)?;
                    // Keep negative preroll PTS: the last frame before -ss may
                    // be held across a VFR gap. Start the project grid at the
                    // requested seek, not the first decoded keyframe.
                    let prefix =
                        format!("[{index}:{}]setpts=PTS-STARTPTS,fps={fps},", v.stream_index);
                    let tail = mapped.strip_prefix(&prefix).ok_or_else(|| {
                        RenderError::Invalid("unexpected video mapping prefix".into())
                    })?;
                    parts.push(format!(
                        "[{index}:{}]fps={fps}:start_time=0,{tail}",
                        v.stream_index
                    ));
                    seeks.push((index, seconds));
                    skipped = offset;
                } else {
                    parts.push(graph::mapped_video(index, v.stream_index, clip, rate)?);
                }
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
            }
            // Keep original input indices, including hidden/audio/inactive clips.
            // Unreferenced streams are not mapped (no nullsink demanding prefixes).
            index += 1;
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
    if !seeks.is_empty() {
        let inputs: Vec<_> = args
            .iter()
            .enumerate()
            .filter_map(|(i, arg)| (arg == "-i").then_some(i))
            .collect();
        if inputs.len() != index {
            return Err(RenderError::Invalid("video input count mismatch".into()));
        }
        for (input, seconds) in seeks.into_iter().rev() {
            let pos = inputs[input];
            args.splice(
                pos..pos,
                [
                    "-ss".into(),
                    seconds.to_string().into(),
                    "-noaccurate_seek".into(),
                ],
            );
        }
    }
    Ok(graph)
}
