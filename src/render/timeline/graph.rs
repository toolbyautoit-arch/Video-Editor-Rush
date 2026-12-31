use super::{TimelineRenderPlan, effects, resources::RenderResources, subtitles, transitions};
use crate::{
    media::{JobSpec, Toolchain},
    render::{RenderError, absolute_file},
    timeline::{self, Frame, Project, Rate, SourceFrame, TrackKind},
};
use std::{ffi::OsString, path::Path};
fn invalid(e: impl std::fmt::Display) -> RenderError {
    RenderError::Invalid(e.to_string())
}
fn i64_checked(n: i128) -> Result<i64, RenderError> {
    i64::try_from(n).map_err(|_| invalid("timeline timing overflow"))
}
pub(super) fn samples(frame: i64, rate: Rate) -> Result<i64, RenderError> {
    i64_checked((i128::from(frame) * i128::from(rate.den) * 48000).div_euclid(i128::from(rate.num)))
}
fn source_samples(frame: SourceFrame, rate: Rate) -> Result<i64, RenderError> {
    i64_checked(
        (i128::from(frame.num) * i128::from(rate.den) * 48000)
            .div_euclid(i128::from(rate.num) * i128::from(frame.den)),
    )
}
/// Project-grid frames are zero-order-held: output k samples
/// floor(source_in + k * speed). Keep the fractional in-point in the transition
/// clock rather than trimming it away and resetting the first surviving PTS.
fn source_clock(start: SourceFrame, speed: Rate) -> String {
    fn gcd(mut a: i128, mut b: i128) -> i128 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    }
    let denominator = i128::from(start.den);
    let step = denominator * i128::from(speed.den);
    let phase = i128::from(start.num % i64::from(start.den)) * i128::from(speed.den);
    let divisor = denominator * i128::from(speed.num);
    let common = gcd(gcd(step, phase), divisor);
    let (step, phase, divisor) = (step / common, phase / common, divisor / common);
    // A double quotient is only a candidate. N < 2^34 (duration <= 1e9,
    // speed <= 16), and the quotient is < 2^38, so its error is < 1.
    // Correct ceil by comparing N*step against q*divisor+phase exactly.
    let compare = phase_compare(step, phase, divisor);
    format!(
        "if(eq(N,0),0,st(0,ceil((N*{step}-{phase})/{divisor}));\
         st(3,mod(N,65536));st(4,mod(floor(N/65536),65536));\
         st(5,floor(N/4294967296));{compare};\
         if(gt(if(lt(ld(1),0),-1,gt(ld(2),0)),0),ld(0)+1,\
         st(0,ld(0)-1);{compare};\
         if(lte(if(lt(ld(1),0),-1,gt(ld(2),0)),0),ld(0),ld(0)+1)))"
    )
}

/// Exact sign of N*step-q*divisor-phase. Registers 3..5 hold N's limbs,
/// 6..8 hold q's limbs, 1 is signed carry, 2 the sum of normalized digits,
/// and 9 scratch. Seven base-2^16 limbs cover the < 2^103 products. Every
/// convolution/carry intermediate is an integer of magnitude < 2^35, hence
/// exactly representable in binary64. A negative result ends with carry -1;
/// otherwise carry is 0 and the digit sum distinguishes zero from positive.
fn phase_compare(step: i128, phase: i128, divisor: i128) -> String {
    const BASE: i128 = 65536;
    let digit = |value: i128, index: usize| (value >> (16 * index)) & (BASE - 1);
    let mut statements = vec![
        "st(6,mod(ld(0),65536))".to_string(),
        "st(7,mod(floor(ld(0)/65536),65536))".into(),
        "st(8,floor(ld(0)/4294967296))".into(),
        "st(1,0)".into(),
        "st(2,0)".into(),
    ];
    for column in 0_usize..7 {
        let mut terms = "ld(1)".to_string();
        for limb in 0..3 {
            if let Some(constant) = column.checked_sub(limb).filter(|&i| i < 4) {
                let a = digit(step, constant);
                let b = digit(divisor, constant);
                if a != 0 {
                    terms.push_str(&format!("+ld({})*{a}", limb + 3));
                }
                if b != 0 {
                    terms.push_str(&format!("-ld({})*{b}", limb + 6));
                }
            }
        }
        if column < 4 {
            terms.push_str(&format!("-{}", digit(phase, column)));
        }
        statements.push(format!("st(9,{terms})"));
        statements.push("st(1,floor(ld(9)/65536))".into());
        statements.push("st(2,ld(2)+ld(9)-ld(1)*65536)".into());
    }
    statements.join(";")
}
fn offset_samples(asset: &timeline::Asset) -> Result<i64, RenderError> {
    let Some(a) = &asset.audio else { return Ok(0) };
    let Some(v) = &asset.video else { return Ok(0) };
    let an = i128::from(a.start_pts) * i128::from(a.time_base.num);
    let vn = i128::from(v.start_pts) * i128::from(v.time_base.num);
    let delta = an
        .checked_mul(i128::from(v.time_base.den))
        .and_then(|x| {
            vn.checked_mul(i128::from(a.time_base.den))
                .and_then(|y| x.checked_sub(y))
        })
        .ok_or_else(|| invalid("audio/video offset overflow"))?;
    let num = delta
        .checked_mul(48000)
        .ok_or_else(|| invalid("audio/video offset overflow"))?;
    let den = i128::from(a.time_base.den) * i128::from(v.time_base.den);
    let rounded = if num >= 0 {
        (num + den / 2) / den
    } else {
        -((-num + den / 2) / den)
    };
    i64_checked(rounded)
}
/// Keep source decode, native-to-project sampling and rational speed phase identical
/// for full export and video windows. Windowing must happen AFTER this chain.
pub(super) fn mapped_video(
    index: usize,
    stream: usize,
    clip: &timeline::Clip,
    rate: Rate,
) -> Result<String, RenderError> {
    let fps = format!("{}/{}", rate.num, rate.den);
    let duration = clip.duration().map_err(invalid)?.0;
    let source_pad = i64_checked(
        (i128::from(clip.out_frame.num) + i128::from(clip.out_frame.den) - 1)
            / i128::from(clip.out_frame.den),
    )?;
    let first_source = clip.in_frame.num / i64::from(clip.in_frame.den);
    // On an integer grid, decimation starts at the trimmed in-point. This
    // works on opaque CUDA frames too and avoids a second FPS conversion.
    if clip.speed.num > 1 && clip.integer_source_frame(0).is_some() {
        return Ok(format!(
            "[{index}:{stream}]setpts=PTS-STARTPTS,fps={fps},tpad=stop_mode=clone:stop={source_pad},trim=start_frame={first_source}:end_frame={source_pad},select='not(mod(n,{}))',settb={}/{},setpts=N[src{index}]",
            clip.speed.num, rate.den, rate.num
        ));
    }
    let clock = source_clock(clip.in_frame, clip.speed);
    Ok(format!(
        "[{index}:{stream}]setpts=PTS-STARTPTS,fps={fps},tpad=stop_mode=clone:stop={source_pad},trim=start_frame={first_source}:end_frame={source_pad},settb={}/{},setpts='{clock}',fps={fps}:start_time=0:round=up,tpad=stop_mode=clone:stop={duration},trim=end_frame={duration},settb={}/{},setpts=N[src{index}]",
        rate.den, rate.num, rate.den, rate.num
    ))
}
/// Trim only after mixing so tempo, effect and transition clocks see the entire prefix.
pub(super) fn audio_graph(
    project: &Project,
    total_samples: i64,
    from: Frame,
    mut input_index: impl FnMut(usize) -> usize,
) -> Result<String, RenderError> {
    let rate = project.profile.frame_rate;
    let fps = format!("{}/{}", rate.num, rate.den);
    let mut parts = Vec::new();
    parts.push(format!(
        "anullsrc=r=48000:cl=stereo,atrim=end_sample={total_samples},asetpts=N/SR/TB[silence]"
    ));
    let mut audios = vec!["[silence]".to_string()];
    // Match input_args: muted and video-only clips also occupy input slots.
    let mut input = 0_usize;
    for track in &project.tracks {
        for clip in &track.clips {
            let slot = input;
            input += 1;
            let asset = &project.assets[&clip.asset_id];
            let end = clip.end().map_err(invalid)?.0;
            let start_samples = samples(clip.start.0, rate)?;
            let count_samples = samples(end, rate)?
                .checked_sub(start_samples)
                .ok_or_else(|| invalid("sample arithmetic overflow"))?;
            let e = &clip.effects;
            // Detachment routes audio independently of the effects bypass switch.
            if end > from.0
                && !track.muted
                && !e.audio_muted
                && let Some(a) = &asset.audio
            {
                // Each branch is trimmed to its exact length before delay. The unnormalized
                // mix keeps surviving branches on the original clock.
                let index = input_index(slot);
                let mut f = vec![
                    "asetpts=PTS-STARTPTS".into(),
                    "aresample=48000".into(),
                    "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
                ];
                let offset = offset_samples(asset)?;
                if offset > 0 {
                    f.push(format!("adelay={offset}S:all=1"));
                } else if offset < 0 {
                    f.push(format!(
                        "atrim=start_sample={}",
                        offset
                            .checked_neg()
                            .ok_or_else(|| invalid("AV offset overflow"))?
                    ));
                    f.push("asetpts=N/SR/TB".into());
                }
                let sin = source_samples(clip.in_frame, rate)?;
                let sout = source_samples(clip.out_frame, rate)?;
                f.push(format!("apad=whole_len={sout},atrim=start_sample={sin}:end_sample={sout},asetpts=N/SR/TB"));
                let mut speed = f64::from(clip.speed.num) / f64::from(clip.speed.den);
                while speed < 0.5 {
                    f.push("atempo=0.5".into());
                    speed /= 0.5;
                }
                while speed > 2.0 {
                    f.push("atempo=2".into());
                    speed /= 2.0;
                }
                if (speed - 1.0).abs() > f64::EPSILON {
                    f.push(format!("atempo={speed:.12}"));
                }
                f.push(format!("apad=whole_len={count_samples},atrim=end_sample={count_samples},asetpts=N/SR/TB"));
                if e.enabled
                    && (effects::nonneutral(&e.volume, 0) || e.fade_in.0 > 0 || e.fade_out.0 > 0)
                {
                    let c = effects::clock(e, &format!("n*({fps})/48000"));
                    let gain = format!(
                        "pow(10,({})/20000)*({})",
                        effects::scalar(&e.volume, &c),
                        effects::envelope(e, &c)
                    );
                    f.push(format!(
                        "aeval=exprs='val(0)*({gain})|val(1)*({gain})':c=stereo"
                    ));
                }
                if let Some(gain) = transitions::gain(project, clip, rate)? {
                    f.push(format!(
                        "aeval=exprs='val(0)*({gain})|val(1)*({gain})':c=stereo"
                    ));
                }
                if start_samples > 0 {
                    f.push(format!("adelay={start_samples}S:all=1"));
                }
                // Several export cuts can read one unseeked audio stream. Each
                // branch still needs a distinct label for its own sample range.
                parts.push(format!(
                    "[{index}:{}]{}[a{slot}]",
                    a.stream_index,
                    f.join(",")
                ));
                audios.push(format!("[a{slot}]"));
            }
        }
    }
    parts.push(format!("{}amix=inputs={}:duration=first:dropout_transition=0:normalize=0,atrim=end_sample={total_samples},asetpts=N/SR/TB[aout]",audios.join(""),audios.len()));
    Ok(parts.join(";"))
}

pub(super) fn compile(project: &Project, base: &Path) -> Result<TimelineRenderPlan, RenderError> {
    timeline::validate(project).map_err(invalid)?;
    let total = project.duration().map_err(invalid)?.0;
    if total <= 0 {
        return Err(invalid("timeline is empty"));
    }
    let rate = project.profile.frame_rate;
    let total_samples = samples(total, rate)?;
    // Restrict expression timestamps to the exact-integer range of FFmpeg's evaluator.
    if total > 1_000_000_000 || total_samples > 1_i64 << 52 {
        return Err(invalid("timeline exceeds renderer timing resource bound"));
    }
    let count: usize = project.tracks.iter().map(|t| t.clips.len()).sum();
    if count > 256 {
        return Err(invalid("renderer supports at most 256 clips per plan"));
    }
    let root = base.canonicalize()?;
    let mut inputs = Vec::with_capacity(count);
    let mut stills = Vec::with_capacity(count);
    let mut parts = Vec::new();
    let p = &project.profile;
    let fps = format!("{}/{}", rate.num, rate.den);
    parts.push(format!(
        "color=c=black:s={}x{}:r={fps},trim=end_frame={total},settb={}/{},setpts=N[base0]",
        p.width, p.height, rate.den, rate.num
    ));
    let mut layer = 0;
    for track in &project.tracks {
        let transition_track = !track.hidden
            && track.kind == TrackKind::Video
            && project
                .transitions
                .iter()
                .any(|t| track.clips.iter().any(|c| c.id == t.left_clip));
        let mut transition_clips = Vec::new();
        for clip in &track.clips {
            let asset = &project.assets[&clip.asset_id];
            let stored = asset
                .path
                .to_str()
                .ok_or_else(|| invalid("input path must be Unicode"))?;
            if stored.is_empty()
                || stored.starts_with(['/', '\\'])
                || stored.contains(':')
                || stored.split(['/', '\\']).any(|s| s == "..")
            {
                return Err(invalid(
                    "input must be a descendant project-relative local path",
                ));
            }
            let relative = stored
                .split(['/', '\\'])
                .filter(|s| !s.is_empty() && *s != ".")
                .collect::<std::path::PathBuf>();
            let resolved = absolute_file(root.join(relative))?;
            if !resolved.starts_with(&root) {
                return Err(invalid("input escapes project directory"));
            }
            let index = inputs.len();
            inputs.push(resolved);
            stills.push(asset.still_image);
            let duration = clip.duration().map_err(invalid)?.0;
            let end = clip.end().map_err(invalid)?.0;
            let e = &clip.effects;
            effects::validate(e, p.width, p.height)?;
            if e.enabled {
                for s in [
                    &e.opacity,
                    &e.volume,
                    &e.x,
                    &e.y,
                    &e.scale,
                    &e.rotation,
                    &e.brightness,
                    &e.contrast,
                    &e.saturation,
                ] {
                    if s.keys.len() > 64 {
                        return Err(invalid("renderer supports at most 64 keyframes per scalar"));
                    }
                }
            }
            if track.kind == TrackKind::Audio && e.enabled && effects::visual(e) {
                return Err(invalid("visual effects on audio tracks are unsupported"));
            }
            if let (Some(v), Some(a)) = (&asset.video, &asset.audio)
                && v.stream_index == a.stream_index
            {
                return Err(invalid("audio/video stream index collision"));
            }
            if track.kind == TrackKind::Video
                && !track.hidden
                && let Some(v) = &asset.video
            {
                parts.push(mapped_video(index, v.stream_index, clip, rate)?);
                effects::video(
                    &mut parts,
                    &format!("src{index}"),
                    &format!("fx{index}"),
                    e,
                    (p.width, p.height),
                    &fps,
                    index,
                );
                if transition_track {
                    transition_clips.push((index, clip));
                } else {
                    parts.push(format!(
                        "[fx{index}]settb={}/{},setpts=N+{}[placed{index}]",
                        rate.den, rate.num, clip.start.0
                    ));
                    let local = format!("round(t*({fps}))-{}", clip.start.0);
                    let c = effects::clock(e, &local);
                    let x = if e.enabled {
                        effects::scalar(&e.x, &c)
                    } else {
                        "0".into()
                    };
                    let y = if e.enabled {
                        effects::scalar(&e.y, &c)
                    } else {
                        "0".into()
                    };
                    parts.push(format!("[base{layer}][placed{index}]overlay=x='(main_w-overlay_w)/2+({x})':y='(main_h-overlay_h)/2+({y})':eval=frame:eof_action=pass:repeatlast=0:format=auto:enable='gte(round(t*({fps})),{})*lt(round(t*({fps})),{end})'[base{}]",clip.start.0,layer+1));
                    layer += 1;
                }
            }
            if transition_track && asset.video.is_none() {
                parts.push(format!("color=c=black@0:s={}x{}:r={fps},format=rgba,trim=end_frame={duration},settb={}/{},setpts=N[fx{index}]",p.width,p.height,rate.den,rate.num));
                transition_clips.push((index, clip));
            }
        }
        if transition_track {
            transitions::compose(&mut parts, project, track, &transition_clips, &mut layer)?;
        }
    }
    let resources = if project
        .subtitle_tracks
        .iter()
        .any(|t| !t.hidden && !t.cues.is_empty())
        || !project.transitions.is_empty()
    {
        Some(std::sync::Arc::new(RenderResources::new(&root)?))
    } else {
        None
    };
    let captions = resources
        .as_ref()
        .map(|r| subtitles::prepare(project, r))
        .transpose()?
        .unwrap_or_default();
    let output = subtitles::append(&mut parts, &format!("base{layer}"), &captions, 0);
    parts.push(format!(
        "[{output}]trim=end_frame={total},format=rgba[vout]"
    ));
    parts.push(audio_graph(project, total_samples, Frame(0), |slot| slot)?);
    let graph = parts.join(";");
    if graph.len() > 1_000_000 {
        return Err(invalid("filtergraph exceeds 1MB resource bound"));
    }
    // Reserve the same plan-owned files for oversized media-only graphs. Both
    // stream_job and export consume this decision, including audio-only jobs.
    let resources = match resources {
        Some(existing) => Some(existing),
        None => RenderResources::for_media_graph(&root, &graph, &inputs)?.map(std::sync::Arc::new),
    };
    let graph_files = resources
        .as_ref()
        .map(|r| -> Result<_, RenderError> { Ok([r.write("graph", &graph)?]) })
        .transpose()?;
    Ok(TimelineRenderPlan {
        project: project.clone(),
        inputs,
        graph,
        total_frames: total,
        stills,
        resources,
        graph_files,
        captions,
    })
}
pub(super) fn base_args(plan: &TimelineRenderPlan) -> Vec<OsString> {
    let mut a = common_args();
    for slot in 0..plan.inputs.len() {
        // Output -threads affects the encoder only. Avoid a full decoder
        // thread pool per clip, especially for overlapping layers.
        a.extend([
            "-threads:v".into(),
            decoder_threads(plan.inputs.len()).into(),
        ]);
        plan.append_input(&mut a, slot, false);
    }
    a
}
pub(super) fn decoder_threads(inputs: usize) -> &'static str {
    if inputs > 2 { "1" } else { "2" }
}
pub(super) fn common_args() -> Vec<OsString> {
    filter_args("1")
}
fn filter_args(threads: &str) -> Vec<OsString> {
    [
        "-hide_banner",
        "-v",
        "error",
        "-nostdin",
        "-filter_complex_threads",
        threads,
    ]
    .into_iter()
    .map(Into::into)
    .collect()
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Stream {
    Audio,
    Video,
    Preview,
    Scrub,
    GridScrub,
}

pub(super) fn stream_job(
    plan: &TimelineRenderPlan,
    tools: &Toolchain,
    start: Frame,
    stream: Stream,
) -> Result<JobSpec, RenderError> {
    if start.0 < 0 || start.0 >= plan.total_frames {
        return Err(invalid(format!(
            "frame {} outside [0,{})",
            start.0, plan.total_frames
        )));
    }
    let video = stream != Stream::Audio;
    let scrub = matches!(stream, Stream::Scrub | Stream::GridScrub);
    let end = match stream {
        Stream::Audio | Stream::Video => plan.total_frames,
        Stream::Preview => start.0 + 1,
        Stream::Scrub | Stream::GridScrub => super::window::scrub_end(plan, start.0),
    };
    let count = end - start.0;
    let windowed = video && super::window::eligible(plan);
    let mut a = if windowed && stream == Stream::GridScrub {
        filter_args("6")
    } else {
        common_args()
    };
    let mut graph = if !video {
        let rate = plan.project.profile.frame_rate;
        let mut next = 0;
        let mut streams = std::collections::HashMap::new();
        let share = plan.inputs.len() > 1
            && plan
                .project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .any(|c| c.speed.num > c.speed.den);
        audio_graph(
            &plan.project,
            samples(plan.total_frames, rate)?,
            start,
            |slot| {
                // Retimed cuts still apply per-clip atempo and exact trim.
                // Their audio inputs all start at zero and can share a decoder.
                if share && !plan.stills[slot] {
                    match streams.entry(&plan.inputs[slot]) {
                        std::collections::hash_map::Entry::Occupied(e) => return *e.get(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(next);
                        }
                    }
                }
                plan.append_input(&mut a, slot, false);
                let index = next;
                next += 1;
                index
            },
        )?
    } else if windowed {
        super::window::build(plan, start.0, end, &mut a, stream)?
    } else {
        // Keep the full compositor for transitions and non-windowable effects.
        for slot in 0..plan.inputs.len() {
            plan.append_input(&mut a, slot, scrub);
        }
        plan.filtergraph()
    };
    if windowed {
        graph.push_str(";[vout]setpts=PTS-STARTPTS[stream]");
    } else if video {
        graph.push_str(&format!(
            ";[aout]anullsink;[vout]trim=start_frame={}:end_frame={end},setpts=PTS-STARTPTS[stream]",
            start.0
        ));
    } else {
        let s = samples(start.0, plan.project.profile.frame_rate)?;
        graph.push_str(&format!(
            ";[aout]atrim=start_sample={s},asetpts=N/SR/TB[stream]"
        ));
    }
    let (option, value) = if let Some(resources) = &plan.resources {
        // Never pair a cached graph with a different input seek strategy.
        let key = (start.0, stream);
        (
            "-/filter_complex",
            resources.stream_graph(key, &graph)?.into_os_string(),
        )
    } else {
        ("-filter_complex", graph.into())
    };
    a.extend([option.into(), value, "-map".into(), "[stream]".into()]);
    if video {
        a.extend([
            "-frames:v".into(),
            count.to_string().into(),
            "-threads".into(),
            "1".into(),
            "-pix_fmt".into(),
            "rgba".into(),
            "-f".into(),
            "rawvideo".into(),
        ]);
    } else {
        a.extend([
            "-ac".into(),
            "2".into(),
            "-ar".into(),
            "48000".into(),
            "-f".into(),
            "f32le".into(),
        ]);
    }
    a.push("pipe:1".into());
    Ok(JobSpec {
        executable: tools.ffmpeg.clone(),
        args: a,
    })
}
