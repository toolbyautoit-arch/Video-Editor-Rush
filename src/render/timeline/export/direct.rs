//! Export opaque cuts without overlaying each one over the entire timeline.
use super::super::{
    EncodingBackend, ExportSettings, TimelineRenderPlan, VideoCodec, effects, graph, window,
};
use crate::{
    media::{self, CancelToken, Toolchain},
    timeline::{Asset, Clip, Frame, Rate, TrackKind, VideoInfo},
};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::Path,
};

pub(super) struct Direct {
    pub args: Vec<OsString>,
    pub graph: String,
    pub cuda: bool,
    pub copy_audio: Option<usize>,
}

type Layer<'a> = (usize, &'a Clip, &'a Asset, &'a VideoInfo);

struct Picture {
    seekable: bool,
    sar: String,
}

// H.264 lossless must never hide a dropped/duplicated picture behind fps or tpad.
// Probe only timestamps, once per stream. B-frames arrive in decode order.
fn exact_grid(
    path: &Path,
    tools: &Toolchain,
    cancel: &CancelToken,
    video: &VideoInfo,
    frames: i64,
) -> bool {
    let rate = video.frame_rate;
    let tb = video.time_base;
    let numerator = u64::from(tb.den) * u64::from(rate.den);
    let denominator = u64::from(tb.num) * u64::from(rate.num);
    if !numerator.is_multiple_of(denominator) || frames <= 0 {
        return false;
    }
    let step = numerator / denominator;
    let mut probe = media::JobSpec {
        executable: tools.ffprobe.clone(),
        args: [
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            &video.stream_index.to_string(),
            "-show_entries",
            "packet=pts",
            "-of",
            "csv=p=0",
            "-i",
        ]
        .map(OsString::from)
        .to_vec(),
    };
    probe.args.push(path.as_os_str().to_owned());
    let Ok(output) = media::run(&probe, cancel) else {
        return false;
    };
    let Ok(pts) = std::str::from_utf8(&output.stdout) else {
        return false;
    };
    if pts.len() < frames as usize {
        return false;
    }
    let mut seen = vec![false; frames as usize];
    for line in pts.lines() {
        let Ok(tick) = line.parse::<u64>() else {
            return false;
        };
        if !tick.is_multiple_of(step) || tick / step >= frames as u64 {
            return false;
        }
        if std::mem::replace(&mut seen[(tick / step) as usize], true) {
            return false;
        }
    }
    seen.into_iter().all(|v| v)
}

// Only a full, untouched AAC track can bypass the sample-accurate mixer.
fn original_audio(
    plan: &TimelineRenderPlan,
    layer: Layer<'_>,
    metadata: &serde_json::Value,
) -> Option<usize> {
    let (_, clip, asset, _) = layer;
    let audio = asset.audio.as_ref()?;
    let track = plan
        .project
        .tracks
        .iter()
        .find(|track| !track.clips.is_empty())?;
    if plan.inputs.len() != 1
        || track.muted
        || clip.speed.num != clip.speed.den
        || clip.effects.audio_muted
        || (clip.effects.enabled && effects::nonneutral(&clip.effects.volume, 0))
        || clip.in_frame.num != 0
        || clip.out_frame.num != asset.duration.0
        || audio.start_pts != 0
    {
        return None;
    }
    let s = metadata["streams"]
        .as_array()?
        .iter()
        .find(|s| s["index"] == audio.stream_index)?;
    let samples = graph::samples(plan.total_frames, plan.project.profile.frame_rate).ok()?;
    (s["codec_name"] == "aac"
        && s["codec_type"] == "audio"
        && s["sample_rate"] == "48000"
        && s["channels"] == 2
        && s["channel_layout"] == "stereo"
        && s["time_base"] == "1/48000"
        && s["start_pts"] == 0
        && s["duration_ts"] == samples)
        .then_some(audio.stream_index)
}

pub(super) fn prepare(
    plan: &TimelineRenderPlan,
    tools: &Toolchain,
    settings: &ExportSettings,
    cancel: &CancelToken,
) -> Option<(Direct, Option<Direct>)> {
    // Slots include hidden and muted clips and may represent coalesced cuts.
    let render = plan.render_snapshot();
    let project = &render.project;
    let profile = &project.profile;
    let rate = profile.frame_rate;
    if settings.video_codec == VideoCodec::Ffv1
        || !project.transitions.is_empty()
        || !plan.captions.is_empty()
    {
        return None;
    }
    let mut layers: Vec<_> = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .enumerate()
        .filter_map(|(slot, (track, clip))| {
            let asset = &project.assets[&clip.asset_id];
            let video = asset.video.as_ref()?;
            (track.kind == TrackKind::Video && !track.hidden).then_some((slot, clip, asset, video))
        })
        .collect();
    layers.sort_by_key(|(_, clip, _, _)| clip.start);
    let mut next = Frame(0);
    let canvas = u64::from(profile.width) * u64::from(profile.height);
    let mut pixels = 0u64;
    let mut native = true;
    let mut retimed = false;
    let mut zoom = None;
    let mut gaps = false;
    for &(_, clip, asset, video) in &layers {
        let fx = &clip.effects;
        if asset.still_image
            || clip.start < next
            || clip.integer_source_frame(0).is_none()
            || (fx.enabled && (fx.fade_in.0 != 0 || fx.fade_out.0 != 0))
        {
            return None;
        }
        if fx.enabled && effects::visual(fx) {
            if layers.len() != 1 || fx.scale.value <= 1_000_000 || !fx.scale.keys.is_empty() {
                return None;
            }
            let mut rest = fx.clone();
            rest.scale.value = 1_000_000;
            if effects::visual(&rest) {
                return None;
            }
            zoom = Some(fx.scale.value);
        }
        gaps |= clip.start != next;
        next = clip.end().ok()?;
        retimed |= clip.speed.num > 1;
        let source = u64::from(video.width) * u64::from(video.height);
        pixels = pixels.checked_add(source.max(canvas))?;
        native &= video.width == profile.width
            && video.height == profile.height
            && video.frame_rate == rate;
    }
    let nvenc = settings.backend == EncodingBackend::Nvenc;
    let lossless = settings.source_lossless();
    gaps |= next.0 != plan.total_frames;
    if layers.is_empty() || ((!nvenc || lossless) && (!native || gaps)) {
        return None;
    }
    if zoom.is_some() && (!nvenc || lossless || !native || gaps) {
        return None;
    }
    // Every open NVDEC input retains its own frame pool, even when only one
    // cut is currently visible. Bound the number and aggregate surface area.
    let fits_device = layers.len() <= 32 && pixels <= 24 * 1920 * 1080;
    let mut can_decode = nvenc;
    let mut probes = HashMap::new();
    let mut pictures = Vec::with_capacity(layers.len());
    let mut checked = HashSet::new();
    let mut copy_audio = None;
    for &(slot, clip, asset, video) in &layers {
        if cancel.is_cancelled() {
            return None;
        }
        let path = plan.inputs.get(slot)?;
        // VideoInfo lacks codec, pixel format, SAR and display transforms.
        // Check the actual selected stream once per file on the export worker.
        let metadata: &serde_json::Value = match probes.entry(path) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let probe = media::probe_job(path, tools).ok()?;
                let output = media::run(&probe, cancel).ok()?;
                e.insert(serde_json::from_slice(&output.stdout).ok()?)
            }
        };
        let stream = metadata["streams"]
            .as_array()?
            .iter()
            .find(|s| s["index"] == video.stream_index)?;
        if !opaque_video(stream, video) {
            return None;
        }
        let sar = stream["sample_aspect_ratio"].as_str()?.to_owned();
        if !nvenc && sar != "1:1" {
            return None;
        }
        can_decode &= matches!(stream["codec_name"].as_str(), Some("h264" | "hevc"))
            && matches!(
                stream["field_order"].as_str(),
                None | Some("progressive" | "unknown")
            );
        // A shorter replacement file could leave a seek entirely past EOF.
        // Keep the full prefix (including tpad) unless the MP4 frame count
        // and zero-based clock still match the imported asset.
        let seekable = stream["start_pts"] == 0
            && asset.duration_rate == video.frame_rate
            && stream["nb_frames"]
                .as_str()
                .and_then(|n| n.parse::<i64>().ok())
                == Some(asset.duration.0)
            && stream["avg_frame_rate"] == stream["r_frame_rate"]
            && stream["time_base"] == format!("{}/{}", video.time_base.num, video.time_base.den)
            && metadata["format"]["start_time"] == "0.000000"
            && metadata["format"]["format_name"]
                .as_str()
                .is_some_and(|f| f.split(',').any(|name| name == "mp4"));
        if lossless {
            if !seekable
                || stream["field_order"] != "progressive"
                || clip.out_frame.num > asset.duration.0
                || (checked.insert((path, video.stream_index))
                    && !exact_grid(path, tools, cancel, video, asset.duration.0))
            {
                return None;
            }
            if layers.len() == 1 {
                copy_audio = original_audio(&render, layers[0], metadata);
            }
        }
        pictures.push(Picture { seekable, sar });
    }
    // Keep the source pixel grid and its display aspect ratio together. Even a
    // nearly-square SAR can otherwise force a resample and a two-pixel border.
    let preserve = native && pictures.windows(2).all(|pair| pair[0].sar == pair[1].sar);
    if let Some(scale) = zoom {
        if !can_decode || !fits_device {
            return None;
        }
        // Zoom changes the pixels. Keep the selected NVENC quality and use
        // the original compositor for a CUDA decoder/filter initialization error.
        let size = zoom_size(profile.width, profile.height, &pictures[0].sar, scale)?;
        let policy = VideoPolicy {
            preserve: false,
            lossless: false,
            copy_audio: None,
            selection: "",
            zoom: Some(size),
        };
        let gpu = build(&render, &layers, &pictures, &policy, true)?;
        let backup = Direct {
            args: graph::base_args(&render),
            graph: render.filtergraph(),
            cuda: false,
            copy_audio: None,
        };
        return Some((gpu, Some(backup)));
    }
    if (!can_decode && (!native || gaps || (retimed && !lossless))) || (lossless && !preserve) {
        return None;
    }
    // Many short cuts otherwise require a separate decoder and surface pool
    // per edit. The audio mixer must still see the original cuts and clocks.
    let single = (can_decode && !gaps && pictures[0].seekable)
        .then(|| single_pass(&layers))
        .flatten();
    let condensed;
    let (layers, selection) = if let Some((span, filter)) = &single {
        let (slot, _, asset, video) = layers[0];
        condensed = [(slot, span, asset, video)];
        (condensed.as_slice(), filter.as_str())
    } else {
        (layers.as_slice(), "")
    };
    let policy = VideoPolicy {
        preserve,
        lossless,
        copy_audio,
        selection,
        zoom: None,
    };
    // Reuse the validated cuts and probe results for both paths. If the GPU
    // runs out of surfaces, only decoding and scaling move to the CPU.
    let build_path = |cuda| build(&render, layers, &pictures, &policy, cuda);
    let software = build_path(false)?;
    if can_decode
        && (fits_device || single.is_some())
        && let Some(hardware) = build_path(true)
    {
        return Some((hardware, Some(software)));
    }
    Some((software, None))
}

// One forward decode for dense edits on a single file. Select in project
// frames *after* the native FPS conversion, with independent parity per cut.
// Reordered clips and sparse edits still use independent input seeks.
fn single_pass(layers: &[Layer<'_>]) -> Option<(Clip, String)> {
    if !(2..=128).contains(&layers.len()) {
        return None;
    }
    let mut span = layers[0].1.clone();
    let start = span.in_frame.num;
    let mut end = start;
    let mut skipped = 0;
    let mut terms = Vec::with_capacity(layers.len());
    for &(_, clip, _, _) in layers {
        if clip.asset_id != span.asset_id || clip.in_frame.num < end {
            return None;
        }
        skipped += clip.in_frame.num - end;
        end = clip.out_frame.num;
        let lo = clip.in_frame.num - start;
        let hi = end - start - 1;
        let mut term = format!("between(n,{lo},{hi})");
        if clip.speed.num > 1 {
            term.push_str(&format!("*not(mod(n-{lo},{}))", clip.speed.num));
        }
        terms.push(term);
    }
    if skipped > (end - start) / 4 || end - start > 1_000_000_000 {
        return None;
    }
    span.out_frame = layers.last()?.1.out_frame;
    span.speed = Rate { num: 1, den: 1 };
    Some((span, format!("select='{}',setpts=N,", terms.join("+"))))
}

struct VideoPolicy<'a> {
    preserve: bool,
    lossless: bool,
    copy_audio: Option<usize>,
    selection: &'a str,
    zoom: Option<(u32, u32)>,
}

// Match the two integer roundings of the native-size compositor, including
// non-square source pixels. An odd chroma offset needs the RGBA compositor.
fn zoom_size(w: u32, h: u32, sar: &str, scale: i32) -> Option<(u32, u32)> {
    let (n, d) = sar.split_once(':')?;
    let (n, d) = (n.parse::<u32>().ok()? as u64, d.parse::<u32>().ok()? as u64);
    let dimension = |size: u32, a: u64, b: u64| {
        let fit = (u64::from(size) * a.min(b) + b / 2).checked_div(b)?;
        let value = (fit * scale as u64 + 500_000) / 1_000_000;
        ((2..=8192).contains(&value) && value % 4 == u64::from(size % 4)).then_some(value as u32)
    };
    let (width, height) = (dimension(w, n, d)?, dimension(h, d, n)?);
    (u64::from(width) * u64::from(height) <= 24 * 1920 * 1080).then_some((width, height))
}

fn build(
    plan: &TimelineRenderPlan,
    layers: &[Layer<'_>],
    pictures: &[Picture],
    policy: &VideoPolicy<'_>,
    cuda: bool,
) -> Option<Direct> {
    let VideoPolicy {
        preserve,
        lossless,
        copy_audio,
        selection,
        zoom,
    } = *policy;
    let project = &plan.project;
    let profile = &project.profile;
    let rate = profile.frame_rate;
    let mut args = graph::common_args();
    if lossless {
        args.push("-xerror".into());
    }
    if cuda {
        // Share one CUDA device across all inputs and the selected NVENC encoder.
        args.extend(["-init_hw_device".into(), "cuda=rush:0".into()]);
    }
    let mut parts = Vec::new();
    let mut labels = String::new();
    let mut audio_inputs = HashMap::new();
    let count = layers.len();
    let (w, h) = (profile.width, profile.height);
    let mut cursor = 0;
    let mut segments = count;
    // A faster clip can leave a hole when Ripple is off. Keep the original
    // timeline length and black frames, including a trailing audio-only tail.
    let concat = count > 1
        || (selection.is_empty()
            && (layers[0].1.start.0 != 0 || layers[0].1.end().ok()?.0 != plan.total_frames));
    let mut gap = |parts: &mut Vec<String>, labels: &mut String, from: i64, to: i64| {
        if from >= to {
            return;
        }
        let label = format!("[gap{segments}]");
        let sar = if preserve {
            pictures[0].sar.replace(':', "/")
        } else {
            "1/1".to_owned()
        };
        let format = if cuda {
            "format=nv12,hwupload"
        } else {
            "format=yuv420p"
        };
        parts.push(format!(
            "color=c=black:s={w}x{h}:r={}/{},trim=end_frame={},setsar={sar}:max=2147483647,{format}{label}",
            rate.num, rate.den, to - from
        ));
        labels.push_str(&label);
        segments += 1;
    };
    for (index, &(slot, clip, asset, video)) in layers.iter().enumerate() {
        if concat {
            gap(&mut parts, &mut labels, cursor, clip.start.0);
            cursor = clip.end().ok()?.0;
        }
        if cuda {
            args.extend(
                [
                    "-hwaccel",
                    "cuda",
                    "-hwaccel_device",
                    "rush",
                    "-hwaccel_output_format",
                    "cuda",
                ]
                .map(OsString::from),
            );
        }
        args.extend(["-threads:v".into(), graph::decoder_threads(count).into()]);
        let before = args.len();
        let mapped = if lossless {
            // Seek to a whole number of rate periods, then count actual decoded
            // pictures. Integer speed selects original pictures without synthesis.
            let periods = clip.in_frame.num / i64::from(rate.num);
            if periods > 0 {
                args.extend([
                    "-ss".into(),
                    (periods * i64::from(rate.den)).to_string().into(),
                ]);
            }
            let origin = periods * i64::from(rate.num);
            let select = if clip.speed.num > 1 {
                format!("select='not(mod(n,{}))',", clip.speed.num)
            } else {
                String::new()
            };
            format!(
                "[{index}:{}]trim=start_frame={}:end_frame={},{select}settb={}/{},setpts=N[src{index}]",
                video.stream_index,
                clip.in_frame.num - origin,
                clip.out_frame.num - origin,
                rate.den,
                rate.num
            )
        } else if pictures[index].seekable {
            window::mapped_range(index, asset, clip, rate, 0, &mut args)
                .ok()?
                .0
        } else {
            graph::mapped_video(index, video.stream_index, clip, rate).ok()?
        };
        if args.len() == before && count == 1 && selection.is_empty() {
            audio_inputs.insert(&plan.inputs[slot], index);
        }
        plan.append_input(&mut args, slot, false);
        parts.push(mapped);
        if let Some((zw, zh)) = zoom {
            // Resize the original once. A finite black canvas fixes the output
            // size while the centered overlay clips the enlarged picture.
            parts.push(format!(
                "[src{index}]scale_cuda={zw}:{zh}:format=nv12:interp_algo=bicubic,setsar=1[zoom]"
            ));
            parts.push(format!(
                "color=black:s={w}x{h}:r={}/{},trim=end_frame={},format=nv12,hwupload[canvas]",
                rate.num, rate.den, plan.total_frames
            ));
            parts.push("[canvas][zoom]overlay_cuda=x=(main_w-overlay_w)/2:y=(main_h-overlay_h)/2:shortest=1,sidedata=mode=delete:type=A53_CC[vout]".into());
            continue;
        }
        let mut filters = String::new();
        let square = pictures[index].sar == "1:1";
        if !preserve && (video.width != w || video.height != h || !square) {
            let suffix = if cuda { "_cuda" } else { "" };
            filters = format!(
                "scale{suffix}={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1,"
            );
            if !square
                || u64::from(video.width) * u64::from(h) != u64::from(video.height) * u64::from(w)
            {
                filters.push_str(&format!("pad{suffix}={w}:{h}:(ow-iw)/2:(oh-ih)/2,"));
            }
        }
        if !cuda && concat {
            filters.push_str("format=yuv420p,");
        }
        let label = if !concat {
            "[vout]".to_string()
        } else {
            format!("[cut{index}]")
        };
        // Direct mapping can retain per-frame captions absent from the stream probe.
        if !preserve || square {
            filters.push_str("setsar=1,");
        }
        parts.push(format!(
            "[src{index}]{selection}{filters}sidedata=mode=delete:type=A53_CC{label}"
        ));
        labels.push_str(&label);
    }
    if concat {
        gap(&mut parts, &mut labels, cursor, plan.total_frames);
        // concat switches to a microsecond clock. Rebuild the exact project
        // grid by frame index, including one-frame cuts and fractional rates.
        parts.push(format!(
            "{labels}concat=n={segments}:v=1:a=0,settb={}/{},setpts=N[vout]",
            rate.den, rate.num
        ));
    }
    // Audio retains the original, sample-exact mix. An unseeked input per
    // source lets multiple cuts share audio decoding without moving its clock.
    let mut next_input = count;
    if copy_audio.is_none() {
        parts.push(
            graph::audio_graph(
                project,
                graph::samples(plan.total_frames, rate).ok()?,
                Frame(0),
                |slot| {
                    *audio_inputs.entry(&plan.inputs[slot]).or_insert_with(|| {
                        args.push("-vn".into());
                        plan.append_input(&mut args, slot, false);
                        let index = next_input;
                        next_input += 1;
                        index
                    })
                },
            )
            .ok()?,
        );
    }
    let graph = parts.join(";");
    let inline_len = if plan.resources.is_none() {
        graph.len()
    } else {
        0
    };
    if graph.len() > 1_000_000
        || (cfg!(windows) && inline_len + args.iter().map(|s| s.len() + 3).sum::<usize>() > 24_000)
    {
        return None;
    }
    Some(Direct {
        args,
        graph,
        cuda,
        copy_audio,
    })
}

fn opaque_video(stream: &serde_json::Value, video: &VideoInfo) -> bool {
    let rate = video.frame_rate;
    stream["codec_type"] == "video"
        && stream["width"] == video.width
        && stream["height"] == video.height
        && stream["avg_frame_rate"] == format!("{}/{}", rate.num, rate.den)
        && stream["sample_aspect_ratio"].as_str().is_some_and(|sar| {
            sar.split_once(':').is_some_and(|(n, d)| {
                matches!((n.parse::<u32>(), d.parse::<u32>()), (Ok(1..), Ok(1..)))
            })
        })
        && matches!(stream["pix_fmt"].as_str(), Some("yuv420p" | "nv12"))
        && stream["side_data_list"].is_null()
        && stream["alpha_mode"].is_null()
        && stream["tags"].as_object().is_none_or(|tags| {
            !tags.keys().any(|key| {
                key.eq_ignore_ascii_case("rotate") || key.eq_ignore_ascii_case("alpha_mode")
            })
        })
}

#[cfg(test)]
mod tests {
    use super::super::{ExportSettings, job};
    use crate::{
        media::{self, CancelToken, JobSpec, Toolchain},
        render::timeline::{self, EncodingBackend, ExportQuality},
        timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
    };
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn accept_valid_sar_but_reject_alpha_rotated_and_unknown_streams() {
        let video = crate::timeline::VideoInfo {
            stream_index: 0,
            width: 1920,
            height: 1080,
            frame_rate: Rate::new(30, 1).unwrap(),
            time_base: Rate::new(1, 15360).unwrap(),
            start_pts: 0,
        };
        let stream = serde_json::json!({
            "codec_type": "video", "width": 1920, "height": 1080,
            "avg_frame_rate": "30/1", "sample_aspect_ratio": "1:1", "pix_fmt": "yuv420p"
        });
        assert!(super::opaque_video(&stream, &video));
        let mut anamorphic = stream.clone();
        anamorphic["sample_aspect_ratio"] = serde_json::json!("99900:99941");
        assert!(super::opaque_video(&anamorphic, &video));
        for (key, value) in [
            ("pix_fmt", serde_json::json!("yuva420p")),
            ("pix_fmt", serde_json::Value::Null),
            ("tags", serde_json::json!({"ALPHA_MODE": "1"})),
            ("tags", serde_json::json!({"rotate": "90"})),
            ("side_data_list", serde_json::json!([{"rotation": 90}])),
            ("sample_aspect_ratio", serde_json::json!("0:1")),
            ("width", serde_json::json!(1280)),
            ("avg_frame_rate", serde_json::json!("30000/1001")),
        ] {
            let mut changed = stream.clone();
            changed[key] = value;
            assert!(!super::opaque_video(&changed, &video), "{changed}");
        }
    }

    fn fixture(name: &str) -> (Fixture, Toolchain, Project) {
        let tools = Toolchain::discover().unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("direct-export-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let root = Fixture(dir);
        let path = root.0.join("source.mkv");
        let mut generate = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: [
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=64x48:r=30000/1001:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=sample_rate=48000:duration=1",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
            ]
            .map(Into::into)
            .to_vec(),
        };
        generate.args.push(path.clone().into_os_string());
        let cancel = CancelToken::default();
        media::run(&generate, &cancel).unwrap();
        let mut project = Project::default();
        project.profile.width = 64;
        project.profile.height = 48;
        project.profile.frame_rate = Rate::new(30000, 1001).unwrap();
        let mut asset = media::probe_asset(&path, &tools, &cancel).unwrap();
        asset.path = "source.mkv".into();
        let id = AssetId::new("source").unwrap();
        project.assets.insert(id.clone(), asset);
        project.tracks[0].clips.push(Clip {
            id: "clip".into(),
            asset_id: id,
            start: Frame(0),
            in_frame: SourceFrame::integer(3),
            out_frame: SourceFrame::integer(13),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(10)),
        });
        (root, tools, project)
    }

    fn mp4_fixture(name: &str) -> (Fixture, Toolchain, Project) {
        let (root, tools, mut project) = fixture(name);
        let source = root.0.join("cuts.mp4");
        let mut generate = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: [
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=4",
                "-f",
                "lavfi",
                "-i",
                "sine=sample_rate=48000:duration=4",
                "-vf",
                "setsar=4/3",
                "-c:v",
                "libx264",
                "-threads:v",
                "2",
                "-g",
                "30",
                "-ac",
                "2",
                "-c:a",
                "aac",
            ]
            .map(Into::into)
            .to_vec(),
        };
        generate.args.push(source.clone().into_os_string());
        let cancel = CancelToken::default();
        media::run(&generate, &cancel).unwrap();
        let mut asset = media::probe_asset(&source, &tools, &cancel).unwrap();
        asset.path = "cuts.mp4".into();
        let id = AssetId::new("source").unwrap();
        project.assets.insert(id.clone(), asset);
        project.profile = Default::default();
        project.profile.width = 320;
        project.profile.height = 180;
        (root, tools, project)
    }

    #[test]
    fn nvenc_zoom_keeps_the_center_and_falls_back_for_other_effects() {
        assert_eq!(
            super::zoom_size(1438, 2160, "99900:99941", 2_000_000),
            Some((2874, 4320))
        );
        assert_eq!(
            super::zoom_size(1920, 1080, "1:1", 2_000_000),
            Some((3840, 2160))
        );
        assert_eq!(super::zoom_size(1920, 1080, "1:1", 1_250_000), None);
        let (root, tools, mut project) = mp4_fixture("zoom");
        let cancel = CancelToken::default();
        let mut settings = ExportSettings {
            backend: EncodingBackend::Nvenc,
            ..Default::default()
        };
        let clip = &mut project.tracks[0].clips[0];
        clip.speed = Rate::new(2, 1).unwrap();
        clip.effects.scale.value = 3_200_000;
        let plan = timeline::compile(&project, &root.0).unwrap();
        let (gpu, backup) = super::prepare(&plan, &tools, &settings, &cancel).unwrap();
        assert!(
            gpu.cuda
                && gpu.graph.contains("scale_cuda=1024:432:")
                && gpu.graph.contains("overlay_cuda=")
        );
        assert!(gpu.graph.contains("trim=end_frame=5,format=nv12,hwupload"));
        let backup = backup.unwrap();
        assert!(!backup.cuda && backup.graph == plan.filtergraph());
        settings.quality = ExportQuality::Lossless;
        assert!(super::prepare(&plan, &tools, &settings, &cancel).is_none());
        settings.quality = ExportQuality::High;
        project.tracks[0].clips[0].effects.x.value = 1;
        let moved = timeline::compile(&project, &root.0).unwrap();
        assert!(super::prepare(&moved, &tools, &settings, &cancel).is_none());
    }

    #[test]
    fn nvenc_speed_selects_original_frames_once_and_retains_each_audio_cut() {
        let (root, tools, mut project) = mp4_fixture("speed");
        let cancel = CancelToken::default();
        let source = root.0.join("cuts.mp4");
        let mut raw = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: vec!["-i".into(), source.into_os_string()],
        };
        raw.args
            .extend(["-an", "-f", "rawvideo", "pipe:1"].map(Into::into));
        let all = media::run(&raw, &cancel).unwrap().stdout;
        let frame = 320 * 180 * 3 / 2;
        let settings = ExportSettings {
            backend: EncodingBackend::Nvenc,
            quality: ExportQuality::Lossless,
            ..Default::default()
        };
        let sample = project.tracks[0].clips[0].clone();
        let mut pictures = Vec::new();
        let clips = &mut project.tracks[0].clips;
        clips.clear();
        for (lo, hi, speed) in [(31, 62, 2), (65, 80, 4), (80, 87, 1), (89, 118, 16)] {
            let mut clip = sample.clone();
            clip.id = format!("clip{lo}");
            clip.start = Frame(pictures.len() as i64);
            clip.in_frame = SourceFrame::integer(lo);
            clip.out_frame = SourceFrame::integer(hi);
            clip.speed = Rate::new(speed, 1).unwrap();
            clips.push(clip);
            pictures.extend((lo as usize..hi as usize).step_by(speed as usize));
        }
        let plan = timeline::compile(&project, &root.0).unwrap();
        let (gpu, cpu) = super::prepare(&plan, &tools, &settings, &cancel).unwrap();
        assert!(gpu.cuda && gpu.copy_audio.is_none());
        assert_eq!(gpu.args.iter().filter(|a| *a == "-hwaccel").count(), 1);
        assert!(gpu.graph.contains("amix=inputs=5") && !gpu.graph.contains("concat="));
        assert!(!gpu.graph.contains("tpad=") && !gpu.graph.contains("fps="));
        let cpu = cpu.unwrap();
        let mut args = cpu.args;
        let pcm = root.0.join("mixed.pcm");
        args.extend(
            [
                "-filter_complex",
                &cpu.graph,
                "-map",
                "[aout]",
                "-f",
                "f32le",
            ]
            .map(Into::into),
        );
        args.push(pcm.clone().into_os_string());
        args.extend(
            [
                "-map",
                "[vout]",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ]
            .map(Into::into),
        );
        let bytes = media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            },
            &cancel,
        )
        .unwrap()
        .stdout;
        assert_eq!(bytes.len(), pictures.len() * frame);
        for (got, index) in bytes.chunks_exact(frame).zip(pictures) {
            assert!(
                got == &all[index * frame..(index + 1) * frame],
                "source frame {index}"
            );
        }
        let expected = media::run(&plan.audio_job(&tools, Frame(0)).unwrap(), &cancel)
            .unwrap()
            .stdout;
        assert!(fs::read(pcm).unwrap() == expected);
        let c = &mut project.tracks[0].clips[0];
        c.speed = Rate::new(2, 1).unwrap();
        c.in_frame = SourceFrame::integer(0);
        c.out_frame = SourceFrame::integer(120);
        project.tracks[0].clips.truncate(1);
        let plan = timeline::compile(&project, &root.0).unwrap();
        let (gpu, _) = super::prepare(&plan, &tools, &settings, &cancel).unwrap();
        assert!(gpu.cuda && gpu.copy_audio.is_none() && gpu.graph.contains("atempo=2"));
    }

    #[test]
    fn nvenc_keeps_non_ripple_gaps_black_and_rejects_gaps_for_source_lossless() {
        let (root, tools, mut p) = mp4_fixture("gap");
        let c = &mut p.tracks[0].clips[0];
        c.start = Frame(3);
        c.speed = Rate::new(2, 1).unwrap();
        let mut next = c.clone();
        next.id = "next".into();
        next.start = Frame(13);
        p.tracks[0].clips.push(next);
        let plan = timeline::compile(&p, &root.0).unwrap();
        let mut settings = ExportSettings {
            backend: EncodingBackend::Nvenc,
            ..Default::default()
        };
        let cancel = CancelToken::default();
        let (gpu, cpu) = super::prepare(&plan, &tools, &settings, &cancel).unwrap();
        assert!(gpu.cuda && gpu.graph.contains("hwupload") && gpu.graph.contains("concat=n=4"));
        settings.quality = ExportQuality::Lossless;
        assert!(super::prepare(&plan, &tools, &settings, &cancel).is_none());
        let cpu = cpu.unwrap();
        let mut args = cpu.args;
        args.extend(
            [
                "-filter_complex",
                &format!("{};[aout]anullsink", cpu.graph),
                "-map",
                "[vout]",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ]
            .map(Into::into),
        );
        let bytes = media::run(
            &JobSpec {
                executable: tools.ffmpeg,
                args,
            },
            &cancel,
        )
        .unwrap()
        .stdout;
        let frame = 320 * 180 * 3 / 2;
        assert_eq!(bytes.len(), 18 * frame);
        for (i, image) in bytes.chunks_exact(frame).enumerate() {
            assert_eq!(
                image[..320 * 180].iter().all(|y| *y == 16),
                i < 3 || (8..13).contains(&i)
            );
        }
    }

    #[test]
    fn nvenc_keeps_reordered_h264_cuts_on_device_and_seeks_only_video() {
        let (root, tools, mut project) = mp4_fixture("nvenc-cuts");
        let id = AssetId::new("source").unwrap();
        let cancel = CancelToken::default();
        project.profile = Default::default();
        // Stored backwards, with non-adjacent source cuts. The full graph requires a file.
        project.tracks[0].clips = (0..10)
            .rev()
            .map(|i| {
                let start = 90 - i * 10;
                Clip {
                    id: format!("cut{i}"),
                    asset_id: id.clone(),
                    start: Frame(i * 5),
                    in_frame: SourceFrame::integer(start),
                    out_frame: SourceFrame::integer(start + 5),
                    speed: Rate::new(1, 1).unwrap(),
                    effects: Effects::neutral(Frame(5)),
                }
            })
            .collect();
        let plan = timeline::compile(&project, &root.0).unwrap();
        assert!(plan.graph_files.is_some());
        let settings = ExportSettings {
            backend: EncodingBackend::Nvenc,
            ..Default::default()
        };
        let lossless = ExportSettings {
            quality: ExportQuality::Lossless,
            ..settings.clone()
        };
        let stage = root.0.join("lossless.mp4");
        // An explicit source-preserving request must never silently scale.
        assert!(job(&plan, &tools, &stage, &lossless, &cancel).is_err());
        let mut native = project.clone();
        native.profile.width = 320;
        native.profile.height = 180;
        let native_plan = timeline::compile(&native, &root.0).unwrap();
        let prepared = job(&native_plan, &tools, &stage, &lossless, &cancel).unwrap();
        for args in [
            &prepared.primary.args,
            prepared.software_decode.as_ref().unwrap(),
        ] {
            let pair = |k: &str, v: &str| args.windows(2).any(|p| p[0] == k && p[1] == v);
            assert!(pair("-tune", "lossless") && pair("-qp", "0") && pair("-c:v", "h264_nvenc"));
            assert!(pair("-c:a", "aac") && pair("-fps_mode:v", "passthrough"));
            let file = &args
                .windows(2)
                .find(|p| p[0] == "-/filter_complex")
                .unwrap()[1];
            let graph = fs::read_to_string(file).unwrap();
            assert!(graph.contains("concat=n=10"));
            for filter in [
                "scale=",
                "scale_cuda=",
                "setsar=",
                "fps=",
                "tpad=",
                "overlay=",
            ] {
                assert!(!graph.contains(filter), "unexpected {filter}");
            }
        }
        native.tracks[0].clips.truncate(1);
        let clip = &mut native.tracks[0].clips[0];
        clip.start = Frame(0);
        clip.in_frame = SourceFrame::integer(0);
        clip.out_frame = SourceFrame::integer(120);
        clip.effects = Effects::neutral(Frame(120));
        let check_audio = |project: &Project, expected: &str| {
            let plan = timeline::compile(project, &root.0).unwrap();
            let spec = job(&plan, &tools, &stage, &lossless, &cancel).unwrap();
            assert!(
                spec.primary
                    .args
                    .windows(2)
                    .any(|a| a[0] == "-c:a" && a[1] == expected)
            );
        };
        check_audio(&native, "copy");
        native.tracks[0].muted = true;
        check_audio(&native, "aac");
        native.tracks[0].muted = false;
        native.tracks[0].clips[0].effects.volume.value = -3000;
        check_audio(&native, "aac");
        native.tracks[0].clips[0].effects.volume.value = 0;
        native.tracks[0].clips[0].out_frame = SourceFrame::integer(119);
        check_audio(&native, "aac");
        native.tracks[0].clips[0].effects.grayscale = true;
        let fx_plan = timeline::compile(&native, &root.0).unwrap();
        assert!(job(&fx_plan, &tools, &stage, &lossless, &cancel).is_err());
        let spec = job(&plan, &tools, &root.0.join("out.mp4"), &settings, &cancel).unwrap();
        let args = &spec.primary.args;
        let pair = |key: &str, value: &str| args.windows(2).any(|p| p[0] == key && p[1] == value);
        assert!(pair("-hwaccel", "cuda"), "NVENC still decodes H.264 on CPU");
        assert!(pair("-hwaccel_output_format", "cuda") && pair("-pix_fmt", "cuda"));
        assert!(pair("-c:v", "h264_nvenc") && pair("-c:a", "aac") && pair("-frames:v", "50"));
        assert!(pair("-ss", "2"));
        let file = &args
            .windows(2)
            .find(|p| p[0] == "-/filter_complex")
            .unwrap()[1];
        let graph = fs::read_to_string(file).unwrap();
        assert!(graph.contains("concat=n=10") && graph.contains("scale_cuda=1280:720"));
        assert!(graph.contains("pad_cuda=1280:720"));
        assert!(
            !graph.contains("overlay") && !graph.contains("rgba") && !graph.contains("hwdownload")
        );
        assert!(graph.contains("atrim=start_sample=144000:end_sample=152000"));
        assert!(graph.contains("amix=inputs=11"));
        let retry = spec.software_decode.as_ref().unwrap();
        assert!(!retry.iter().any(|a| a == "-hwaccel"));
        assert!(
            retry
                .windows(2)
                .any(|a| a[0] == "-c:v" && a[1] == "h264_nvenc")
        );
        let file = &retry
            .windows(2)
            .find(|a| a[0] == "-/filter_complex")
            .unwrap()[1];
        let fallback = fs::read_to_string(file).unwrap();
        assert!(fallback.contains("concat=n=10") && fallback.contains("scale=1280:720"));
        assert!(!fallback.contains("cuda") && !fallback.contains("overlay"));
        // Exercise the retry graph even on machines without an NVENC device.
        let encoder = retry.iter().position(|a| a == "-c:v").unwrap();
        let mut retry_job = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: retry[..encoder].to_vec(),
        };
        retry_job
            .args
            .extend(["-progress", "pipe:1", "-nostats", "-f", "null", "-"].map(Into::into));
        let progress = media::run(&retry_job, &cancel).unwrap().stdout;
        assert!(
            String::from_utf8_lossy(&progress)
                .lines()
                .any(|line| line == "frame=50")
        );
        // Replacing an imported source with a shorter file must not lead to
        // seeking past EOF and silently omitting that cut from the result.
        let mut stale = project.clone();
        stale.assets.get_mut(&id).unwrap().duration = Frame(180);
        let last = &mut stale.tracks[0].clips[0];
        last.in_frame = SourceFrame::integer(170);
        last.out_frame = SourceFrame::integer(175);
        let stale_plan = timeline::compile(&stale, &root.0).unwrap();
        let safe = job(
            &stale_plan,
            &tools,
            &root.0.join("stale.mp4"),
            &settings,
            &cancel,
        )
        .unwrap();
        assert!(!safe.primary.args.iter().any(|a| a == "-ss"));
        // Small inputs can also fill the device if each has a large output pool.
        let mut large = project.clone();
        large.profile.width = 3840;
        large.profile.height = 2160;
        let large_plan = timeline::compile(&large, &root.0).unwrap();
        let safe = job(
            &large_plan,
            &tools,
            &root.0.join("4k.mp4"),
            &settings,
            &cancel,
        )
        .unwrap();
        assert!(!safe.primary.args.iter().any(|a| a == "-hwaccel"));
        assert!(safe.software_decode.is_none());
        let file = &safe
            .primary
            .args
            .windows(2)
            .find(|a| a[0] == "-/filter_complex")
            .unwrap()[1];
        assert!(fs::read_to_string(file).unwrap().contains("concat=n=10"));
        let sw = job(
            &plan,
            &tools,
            &root.0.join("cpu.mp4"),
            &ExportSettings::default(),
            &cancel,
        )
        .unwrap();
        assert!(!sw.primary.args.iter().any(|s| s == "cuda"));
        project.tracks[0].clips[0].effects.grayscale = true;
        let composite = timeline::compile(&project, &root.0).unwrap();
        let fx = job(
            &composite,
            &tools,
            &root.0.join("fx.mp4"),
            &settings,
            &cancel,
        )
        .unwrap();
        assert!(!fx.primary.args.iter().any(|s| s == "cuda"));
        assert!(
            fx.primary
                .args
                .iter()
                .any(|s| s == &composite.graph_files.as_ref().unwrap()[0])
        );
        assert_eq!(
            fx.primary
                .args
                .iter()
                .filter(|s| *s == "-threads:v")
                .count(),
            10
        );
    }

    #[test]
    fn reordered_fractional_rate_cuts_match_source_pixels_and_original_audio_mix() {
        let (root, tools, mut p) = fixture("ntsc-cuts");
        let clip = p.tracks[0].clips[0].clone();
        let ranges = [(11, 12), (1, 7), (17, 18), (5, 9)];
        let mut start = 0;
        p.tracks[0].clips.clear();
        for (lo, hi) in ranges {
            p.tracks[0].clips.push(Clip {
                id: format!("clip{lo}"),
                start: Frame(start),
                in_frame: SourceFrame::integer(lo),
                out_frame: SourceFrame::integer(hi),
                effects: Effects::neutral(Frame(hi - lo)),
                ..clip.clone()
            });
            start += hi - lo;
        }
        p.tracks[0].clips.reverse();
        let plan = timeline::compile(&p, &root.0).unwrap();
        let cancel = CancelToken::default();
        let spec = job(
            &plan,
            &tools,
            &root.0.join("out.mp4"),
            &ExportSettings::default(),
            &cancel,
        )
        .unwrap();
        let mut raw = spec.primary;
        let maps = raw.args.iter().position(|a| a == "-map").unwrap();
        assert!(raw.args[maps - 1].to_string_lossy().contains("concat=n=4"));
        raw.args.truncate(maps);
        let pcm = root.0.join("audio.pcm");
        raw.args
            .extend(["-map", "[aout]", "-f", "f32le"].map(Into::into));
        raw.args.push(pcm.clone().into_os_string());
        raw.args.extend(
            [
                "-map",
                "[vout]",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ]
            .map(Into::into),
        );
        let actual = media::run(&raw, &cancel).unwrap().stdout;
        let reference = media::run(&plan.audio_job(&tools, Frame(0)).unwrap(), &cancel)
            .unwrap()
            .stdout;
        assert!(
            fs::read(pcm).unwrap() == reference,
            "shared audio input altered PCM"
        );
        let mut source = JobSpec {
            executable: tools.ffmpeg,
            args: vec!["-i".into(), plan.inputs[0].clone().into_os_string()],
        };
        source.args.extend(
            [
                "-an",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ]
            .map(Into::into),
        );
        let all = media::run(&source, &cancel).unwrap().stdout;
        let frame = 64 * 48 * 3 / 2;
        let expected: Vec<_> = ranges
            .into_iter()
            .flat_map(|(lo, hi)| &all[lo as usize * frame..hi as usize * frame])
            .copied()
            .collect();
        assert_eq!(actual.len(), expected.len());
        assert!(
            actual == expected,
            "wrong source frames after concatenation"
        );
    }

    #[test]
    fn plain_export_retains_sampling_audio_and_encoder_but_not_compositing() {
        let (root, tools, project) = fixture("args");
        let cancel = CancelToken::default();
        let plan = timeline::compile(&project, &root.0).unwrap();
        let settings = ExportSettings {
            backend: EncodingBackend::Nvenc,
            ..Default::default()
        };
        let spec = job(&plan, &tools, &root.0.join("out.mp4"), &settings, &cancel).unwrap();
        let args = &spec.primary.args;
        let graph = args
            .windows(2)
            .find(|pair| pair[0] == "-filter_complex")
            .unwrap()[1]
            .to_str()
            .unwrap();
        assert!(!graph.contains("overlay") && !graph.contains("rgba") && !graph.contains("scale="));
        let (video, audio) = graph.split_once("[vout];").unwrap();
        assert!(video.starts_with("[0:0]setpts=PTS-STARTPTS,fps=30000/1001,"));
        assert!(video.contains("trim=start_frame=3:end_frame=13"));
        assert!(video.contains("fps=30000/1001:start_time=0:round=up"));
        assert!(video.contains("trim=end_frame=10,settb=1001/30000,setpts=N"));
        assert!(video.ends_with("setsar=1,sidedata=mode=delete:type=A53_CC"));
        assert_eq!(audio, plan.filtergraph().split_once("[vout];").unwrap().1);
        assert!(audio.contains("[0:1]") && audio.ends_with("[aout]"));
        for (key, value) in [
            ("-c:v", "h264_nvenc"),
            ("-pix_fmt", "yuv420p"),
            ("-qp", "18"),
            ("-frames:v", "10"),
            ("-map", "[aout]"),
            ("-c:a", "aac"),
        ] {
            assert!(
                args.windows(2)
                    .any(|pair| pair[0] == key && pair[1] == value)
            );
        }
        assert!(!args.iter().any(|a| a == "copy"));

        // Two adjoining five-frame cuts at this rate also align on audio samples.
        let mut cuts = project.clone();
        let mut right = cuts.tracks[0].clips[0].clone();
        cuts.tracks[0].clips[0].out_frame = SourceFrame::integer(8);
        right.id = "second".into();
        right.in_frame = SourceFrame::integer(8);
        right.start = Frame(5);
        right.effects.offset = Frame(5);
        cuts.tracks[0].clips.push(right);
        let merged = timeline::compile(&cuts, &root.0).unwrap();
        assert_eq!(merged.inputs().len(), 1);
        let merged_job = job(&merged, &tools, &root.0.join("out.mp4"), &settings, &cancel).unwrap();
        assert!(
            merged_job.primary.args == *args,
            "coalesced and single-clip exports must match"
        );
    }

    #[test]
    fn composite_or_uncertain_sources_keep_the_shared_graph() {
        let (root, tools, project) = fixture("fallback");
        let settings = ExportSettings::default();
        let cancel = CancelToken::default();
        let changes: &[fn(&mut Project)] = &[
            |p| p.tracks[0].clips[0].effects.fade_out = Frame(1),
            |p| p.tracks[0].clips[0].effects.opacity.value = 999_999,
            |p| p.tracks[0].clips[0].effects.x.value = 1,
            |p| p.tracks[0].clips[0].start = Frame(1),
            |p| p.tracks[0].clips[0].speed = Rate::new(2, 1).unwrap(),
            |p| p.profile.width *= 2,
            |p| p.profile.frame_rate = Rate::new(30, 1).unwrap(),
            |p| {
                let mut overlay = p.tracks[0].clone();
                overlay.id = "overlay".into();
                overlay.clips[0].id = "other".into();
                p.tracks.push(overlay);
            },
        ];
        for change in changes {
            let mut changed = project.clone();
            change(&mut changed);
            let fallback = timeline::compile(&changed, &root.0).unwrap();
            assert!(super::prepare(&fallback, &tools, &settings, &cancel).is_none());
        }
        let plan = timeline::compile(&project, &root.0).unwrap();
        let unknown = Toolchain {
            ffprobe: root.0.join("missing"),
            ..tools
        };
        let spec = job(&plan, &unknown, &root.0.join("out.mp4"), &settings, &cancel).unwrap();
        assert!(spec.primary.args.iter().any(|a| a == plan.graph.as_str()));
    }
}
