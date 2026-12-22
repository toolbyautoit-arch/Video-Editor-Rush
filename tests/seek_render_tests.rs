use shotcut::{
    media::{CancelToken, JobSpec, Toolchain},
    render::timeline::{self, TimelineRenderPlan},
    timeline::{
        Asset, AssetId, AudioInfo, Clip, Effects, Frame, Interpolation, Keyframe, Project, Rate,
        SourceFrame, Track, TrackKind, VideoInfo,
    },
};
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "seek-render-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn moving(&self, tools: &Toolchain) {
        let out = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x48:rate=24:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=733:sample_rate=48000:duration=2",
                "-c:v",
                "ffv1",
                "-pix_fmt",
                "bgr0",
                "-c:a",
                "pcm_f32le",
            ])
            .arg(self.0.join("moving.mkv"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn tools() -> Toolchain {
    Toolchain::discover().unwrap()
}
fn project() -> Project {
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    let id = AssetId::new("moving").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "moving.mkv".into(),
            duration: Frame(60),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 64,
                height: 48,
                frame_rate: Rate::new(24, 1).unwrap(),
                time_base: Rate::new(1, 1000).unwrap(),
                start_pts: 0,
            }),
            audio: Some(AudioInfo {
                stream_index: 1,
                codec: "pcm_f32le".into(),
                sample_rate: 48000,
                channels: 1,
                time_base: Rate::new(1, 1000).unwrap(),
                start_pts: 0,
            }),
            still_image: false,
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(60),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(60)),
    });
    p
}
fn run(job: &JobSpec) -> Vec<u8> {
    shotcut::media::run(job, &CancelToken::default())
        .unwrap()
        .stdout
}
// This deliberately maps the unchanged ORIGINAL compile/export graph, never video_job(0).
fn original(plan: &TimelineRenderPlan, tools: &Toolchain, video: bool) -> Vec<u8> {
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-v",
        "error",
        "-nostdin",
        "-filter_complex_threads",
        "1",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.extend(plan.input_args());
    let graph = if video {
        format!("{};[aout]anullsink", plan.filtergraph())
    } else {
        format!("{};[vout]nullsink", plan.filtergraph())
    };
    args.extend([
        "-filter_complex".into(),
        graph.into(),
        "-map".into(),
        if video { "[vout]" } else { "[aout]" }.into(),
    ]);
    if video {
        args.extend([
            "-frames:v".into(),
            plan.total_frames().to_string().into(),
            "-threads".into(),
            "1".into(),
            "-pix_fmt".into(),
            "rgba".into(),
            "-f".into(),
            "rawvideo".into(),
        ]);
    } else {
        args.extend([
            "-ac".into(),
            "2".into(),
            "-ar".into(),
            "48000".into(),
            "-f".into(),
            "f32le".into(),
        ]);
    }
    args.push("pipe:1".into());
    run(&JobSpec {
        executable: tools.ffmpeg.clone(),
        args,
    })
}
fn graph(job: &JobSpec) -> String {
    let i = job
        .args
        .iter()
        .position(|a| a == "-filter_complex" || a == "-/filter_complex")
        .unwrap();
    if job.args[i] == "-/filter_complex" {
        std::fs::read_to_string(&job.args[i + 1]).unwrap()
    } else {
        job.args[i + 1].to_str().unwrap().to_owned()
    }
}
fn assert_oracle(p: &Project, f: &Fixture, tools: &Toolchain, targets: &[i64]) {
    let plan = timeline::compile(p, &f.0).unwrap();
    let frozen = plan.filtergraph();
    let golden = original(&plan, tools, true);
    let bytes = (p.profile.width * p.profile.height * 4) as usize;
    assert_eq!(golden.len(), plan.total_frames() as usize * bytes);
    assert!(
        golden
            .chunks_exact(bytes)
            .collect::<Vec<_>>()
            .windows(2)
            .any(|v| v[0] != v[1]),
        "oracle fixture must change"
    );
    for &at in targets {
        let suffix = run(&plan.video_job(tools, Frame(at)).unwrap());
        let differing: Vec<_> = suffix
            .chunks_exact(bytes)
            .zip(golden[at as usize * bytes..].chunks_exact(bytes))
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i as i64 + at))
            .collect();
        assert!(
            suffix == golden[at as usize * bytes..],
            "suffix differs at seek {at}, absolute frames {differing:?}, rate {:?}",
            p.profile.frame_rate
        );
        let preview = timeline::preview(&plan, tools, Frame(at), &CancelToken::default()).unwrap();
        assert!(
            preview.rgba == golden[at as usize * bytes..(at as usize + 1) * bytes],
            "preview differs at {at}"
        );
    }
    assert_eq!(
        plan.filtergraph(),
        frozen,
        "stream windows mutated export graph"
    );
    assert_eq!(plan.project(), p);
}
#[test]
fn late_seek_bounds_real_effect_work_not_just_output_frames() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    let mut p = project();
    p.tracks[0].clips[0].effects.brightness.value = 100_000;
    let plan = timeline::compile(&p, &f.0).unwrap();
    let mut job = plan.video_job(&tools, Frame(50)).unwrap();
    let text = graph(&job);
    assert!(
        text.starts_with(
            "color=c=black:s=64x48:r=30/1,trim=end_frame=10,settb=1/30,setpts=N+50[base0]"
        ),
        "composition base must be bounded too"
    );
    assert!(text.contains("[src0]trim=start_frame=50:end_frame=60,settb=1/30,setpts=N[window0]"));
    assert!(text.contains("[fx0]settb="));
    let instrumented = text.replace("[fx0]settb=", "[fx0]showinfo,settb=");
    let i = job
        .args
        .iter()
        .position(|a| a == "-filter_complex" || a == "-/filter_complex")
        .unwrap();
    job.args[i] = "-filter_complex".into();
    job.args[i + 1] = instrumented.into();
    let v = job.args.iter().position(|a| a == "-v").unwrap();
    job.args[v + 1] = "info".into();
    let out = std::process::Command::new(&job.executable)
        .args(&job.args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.len(), 10 * 64 * 48 * 4);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let processed = stderr
        .lines()
        .filter(|l| l.contains("Parsed_showinfo") && l.contains(" n:"))
        .count();
    assert!(
        processed > 0 && processed <= 12,
        "late seek evaluated {processed} expensive effect frames for 10 output frames (prefix-composition regression)"
    );
}
#[test]
fn moving_fractional_native_grid_and_ntsc_match_original_full_graph() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    for rate in [Rate::new(30, 1).unwrap(), Rate::new(30000, 1001).unwrap()] {
        for speed in [
            Rate::new(1, 2).unwrap(),
            Rate::new(2, 3).unwrap(),
            Rate::new(3, 2).unwrap(),
            Rate::new(u32::MAX - 2, u32::MAX - 1).unwrap(),
        ] {
            let mut p = project();
            p.profile.frame_rate = rate;
            let c = &mut p.tracks[0].clips[0];
            c.start = Frame(3);
            c.in_frame = SourceFrame::new(7, 3).unwrap();
            c.out_frame = SourceFrame::new(43, 3).unwrap();
            c.speed = speed;
            c.effects = Effects::neutral(c.duration().unwrap());
            let end = c.end().unwrap().0;
            assert_oracle(&p, &f, &tools, &[0, 2, 3, 4, 7, end - 1]);
        }
    }
}
fn keys(a: i32, b: i32) -> Vec<Keyframe> {
    vec![
        Keyframe {
            at: Frame(3),
            value: a,
            interpolation: Interpolation::Linear,
        },
        Keyframe {
            at: Frame(9),
            value: b,
            interpolation: Interpolation::Hold,
        },
    ]
}
// Persistent reproduction of the review P1. Each scalar alone matched; their
// combination changed both preview pixels and the full suffix after range trim.
#[test]
fn keyed_scale_keyed_opacity_seek8_matches_original() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    let mut p = project();
    let c = &mut p.tracks[0].clips[0];
    c.start = Frame(3);
    c.out_frame = SourceFrame::integer(24);
    c.effects = Effects::neutral(Frame(30));
    c.effects.offset = Frame(2);
    c.effects.scale.keys = keys(400_000, 950_000);
    c.effects.opacity.keys = keys(400_000, 800_000);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let golden = original(&plan, &tools, true);
    let bytes = 64 * 48 * 4;
    assert_eq!(golden.len(), 27 * bytes);
    let job = plan.video_job(&tools, Frame(8)).unwrap();
    // The original graph plus its legacy suffix must also match the raw oracle;
    // do not blame the oracle or accept a graph that already fails in FFmpeg.
    let mut legacy = job.clone();
    let i = legacy
        .args
        .iter()
        .position(|a| a == "-filter_complex")
        .unwrap();
    legacy.args[i + 1] = format!(
        "{};[aout]anullsink;[vout]trim=start_frame=8:end_frame=27,setpts=PTS-STARTPTS[stream]",
        plan.filtergraph()
    )
    .into();
    assert!(
        run(&legacy) == golden[8 * bytes..],
        "original legacy suffix differs"
    );
    let actual = run(&job);
    let preview = timeline::preview(&plan, &tools, Frame(8), &CancelToken::default()).unwrap();
    let expected = &golden[8 * bytes..9 * bytes];
    let preview_diff = preview
        .rgba
        .iter()
        .zip(expected)
        .filter(|(a, b)| a != b)
        .count();
    let suffix_diff = actual
        .iter()
        .zip(&golden[8 * bytes..])
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        preview.rgba == expected,
        "preview at 8 differs by {preview_diff} bytes; suffix differs by {suffix_diff} bytes"
    );
    assert!(
        actual == golden[8 * bytes..],
        "suffix at 8 differs by {suffix_diff} bytes"
    );
    assert!(
        graph(&job).starts_with(&plan.filtergraph()),
        "animated scale must retain the original graph"
    );
}
#[test]
fn animated_scale_fallback_preserves_color_alpha_fades_and_key_boundaries() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    for rate in [Rate::new(30, 1).unwrap(), Rate::new(30000, 1001).unwrap()] {
        for case in [
            "scale-alpha",
            "scale-color-alpha-fades",
            "neutral-scale-keys",
        ] {
            let mut p = project();
            p.profile.frame_rate = rate;
            let c = &mut p.tracks[0].clips[0];
            c.start = Frame(3);
            c.out_frame = SourceFrame::integer(24);
            c.effects = Effects::neutral(Frame(30));
            c.effects.offset = Frame(2);
            c.effects.scale.keys = keys(400_000, 950_000);
            if case == "neutral-scale-keys" {
                // Eligibility is ANY nonempty keys, not nonneutral() or linear-only.
                c.effects.scale.keys = keys(1_000_000, 1_000_000);
                c.effects.scale.keys[0].interpolation = Interpolation::Hold;
            } else {
                c.effects.opacity.keys = keys(400_000, 800_000);
            }
            if case == "scale-color-alpha-fades" {
                c.effects.fade_in = Frame(3);
                c.effects.fade_out = Frame(7);
                // The original single-layer scale+color graph has an alphaextract format
                // error on this FFmpeg. Do not accept that failure as pixel parity. Keep
                // scale+alpha+fades on the upper layer and color on a real lower layer so
                // this composition has a successful full original-graph oracle.
                let mut color = c.clone();
                color.id = "colored-underlay".into();
                color.effects = Effects::neutral(Frame(30));
                color.effects.offset = Frame(2);
                color.effects.brightness.keys = keys(-70_000, 120_000);
                color.effects.contrast.keys = keys(800_000, 1_100_000);
                color.effects.saturation.keys = keys(300_000, 1_000_000);
                p.tracks.insert(
                    0,
                    Track {
                        id: "color-underlay".into(),
                        name: "color-underlay".into(),
                        kind: TrackKind::Video,
                        hidden: false,
                        muted: true,
                        locked: false,
                        clips: vec![color],
                    },
                );
            }
            let plan = timeline::compile(&p, &f.0).unwrap();
            for at in [2, 3, 4, 8, 9, 10, 11, 26] {
                assert!(
                    graph(&plan.video_job(&tools, Frame(at)).unwrap())
                        .starts_with(&plan.filtergraph()),
                    "{case} at {at}, rate {rate:?} must retain the original graph"
                );
            }
            // Offset 2 shifts key boundaries to timeline 4 and 10. Include both
            // sides of those boundaries, the initial gap, fade tail and EOF.
            assert_oracle(
                &p,
                &f,
                &tools,
                &[0, 2, 3, 4, 5, 7, 8, 9, 10, 11, 23, 24, 25, 26],
            );
        }
    }
    // Disabled/hidden scale keys must not unnecessarily disable ordinary seeks.
    for hidden in [false, true] {
        let mut p = project();
        let c = &mut p.tracks[0].clips[0];
        c.effects.scale.keys = keys(400_000, 950_000);
        c.effects.enabled = false;
        if hidden {
            c.effects.enabled = true;
            let mut inactive = p.tracks[0].clone();
            inactive.id = "hidden".into();
            inactive.hidden = true;
            inactive.clips[0].id = "hidden-clip".into();
            p.tracks[0].clips[0].effects.scale.keys.clear();
            p.tracks.push(inactive);
        }
        let plan = timeline::compile(&p, &f.0).unwrap();
        assert!(
            !graph(&plan.video_job(&tools, Frame(8)).unwrap()).starts_with(&plan.filtergraph()),
            "disabled or hidden scale keys should not force fallback"
        );
        assert_oracle(&p, &f, &tools, &[0, 8, 59]);
    }
}
#[test]
fn layered_effect_offsets_geometry_fades_and_caption_clocks_match_original() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    let mut p = project();
    let c = &mut p.tracks[0].clips[0];
    c.start = Frame(3);
    c.in_frame = SourceFrame::new(1, 2).unwrap();
    c.out_frame = SourceFrame::new(25, 2).unwrap();
    c.speed = Rate::new(2, 3).unwrap();
    c.effects = Effects::neutral(Frame(24));
    let e = &mut c.effects;
    e.offset = Frame(2);
    e.fade_in = Frame(5);
    e.fade_out = Frame(7);
    e.opacity.keys = keys(450_000, 900_000);
    e.x.keys = keys(-9, 6);
    e.y.keys = keys(7, -4);
    e.scale.value = 700_000;
    e.rotation.keys = keys(-15_000, 32_000);
    e.brightness.keys = keys(-70_000, 120_000);
    e.contrast.keys = keys(800_000, 1_100_000);
    e.saturation.keys = keys(300_000, 1_000_000);
    e.crop.left = 2;
    e.blur = 1;
    e.sharpen = 100;
    let mut upper = c.clone();
    upper.id = "upper".into();
    upper.start = Frame(6);
    upper.out_frame = SourceFrame::new(13, 2).unwrap();
    upper.effects = Effects::neutral(Frame(20));
    upper.effects.offset = Frame(3);
    upper.effects.scale.keys = keys(400_000, 850_000);
    upper.effects.opacity.value = 500_000;
    upper.effects.x.keys = keys(8, -5);
    p.tracks.push(Track {
        id: "upper-track".into(),
        name: "upper".into(),
        kind: TrackKind::Video,
        hidden: false,
        muted: true,
        locked: false,
        clips: vec![upper],
    });
    let mut json = serde_json::to_value(&p).unwrap();
    json["subtitle_tracks"] = serde_json::json!([{"id":"captions","name":"captions","hidden":false,"locked":false,"cues":[{"id":"cue","start":7,"end":11,"text":"seek","style":{"font":"sans","font_size":12,"color":[255,255,255,255],"outline_color":[0,0,0,255],"outline_width":0,"anchor":"center","margin":0}}]}]);
    // Enum representation is taken from the model, not guessed by the fixture.
    json["subtitle_tracks"][0]["cues"][0]["style"]["font"] =
        serde_json::to_value(shotcut::timeline::TextFont::Sans).unwrap();
    json["subtitle_tracks"][0]["cues"][0]["style"]["anchor"] =
        serde_json::to_value(shotcut::timeline::TextAnchor::Center).unwrap();
    p = serde_json::from_value(json).unwrap();
    // Range-trimming rotation changed pixels despite the original clock.
    // Keep its original prefix graph, including constant rotation, until proven.
    let plan = timeline::compile(&p, &f.0).unwrap();
    let fallback = graph(&plan.video_job(&tools, Frame(5)).unwrap());
    assert!(
        fallback.starts_with(&plan.filtergraph()),
        "rotated plans must retain the original graph"
    );
    assert_oracle(&p, &f, &tools, &[0, 2, 3, 5, 6, 7, 9, 10, 11, 14, 20]);
    let rotation = &mut p.tracks[0].clips[0].effects.rotation;
    rotation.keys.clear();
    rotation.value = 21_000;
    let static_plan = timeline::compile(&p, &f.0).unwrap();
    assert!(
        graph(&static_plan.video_job(&tools, Frame(5)).unwrap())
            .starts_with(&static_plan.filtergraph())
    );
    assert_oracle(&p, &f, &tools, &[5, 9, 20]);
    p.tracks[0].clips[0].effects.rotation.value = 0;
    // Keep the fast case within the existing full graph's format negotiation:
    // constant rescale + color + no rotation cannot negotiate alphaextract on FFmpeg 9.
    p.tracks[0].clips[0].effects.scale.value = 1_000_000;
    let scale_plan = timeline::compile(&p, &f.0).unwrap();
    assert!(
        graph(&scale_plan.video_job(&tools, Frame(5)).unwrap())
            .starts_with(&scale_plan.filtergraph()),
        "animated scale on any visible layer must keep the original graph"
    );
    assert_oracle(&p, &f, &tools, &[0, 2, 3, 5, 6, 7, 9, 10, 11, 14, 20]);
    // Check the ordinary fast path separately; the animated case above stays a
    // strict full-graph oracle, not an unsupported render silently accepted.
    p.tracks[2].clips[0].effects.scale.keys.clear();
    p.tracks[2].clips[0].effects.scale.value = 700_000;
    let fast_plan = timeline::compile(&p, &f.0).unwrap();
    assert!(
        !graph(&fast_plan.video_job(&tools, Frame(5)).unwrap())
            .starts_with(&fast_plan.filtergraph()),
        "ordinary keyed layers must use the bounded path"
    );
    assert_oracle(&p, &f, &tools, &[0, 2, 3, 5, 6, 7, 9, 10, 11, 14, 20]);
    // Transition plans retain the exact original graph at every boundary.
    let mut crossfade = project();
    crossfade.tracks[0].clips[0].out_frame = SourceFrame::integer(12);
    crossfade.tracks[0].clips[0].effects = Effects::neutral(Frame(12));
    let mut right = crossfade.tracks[0].clips[0].clone();
    right.id = "right".into();
    right.start = Frame(8);
    crossfade.tracks[0].clips.push(right);
    let mut json = serde_json::to_value(crossfade).unwrap();
    json["transitions"] = serde_json::json!([{"id":"crossfade","left_clip":"clip","right_clip":"right","duration":4,"kind":serde_json::to_value(shotcut::timeline::TransitionKind::Crossfade).unwrap()}]);
    let crossfade: Project = serde_json::from_value(json).unwrap();
    let transition_plan = timeline::compile(&crossfade, &f.0).unwrap();
    assert!(
        graph(&transition_plan.video_job(&tools, Frame(10)).unwrap())
            .starts_with(&transition_plan.filtergraph())
    );
    assert_oracle(&crossfade, &f, &tools, &[7, 8, 10, 11, 12, 19]);
}
#[test]
fn unchanged_audio_is_exact_original_suffix_including_ntsc_sample_residues() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    let mut p = project();
    p.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    let c = &mut p.tracks[0].clips[0];
    c.start = Frame(3);
    c.in_frame = SourceFrame::new(7, 3).unwrap();
    c.out_frame = SourceFrame::new(67, 3).unwrap();
    c.speed = Rate::new(3, 2).unwrap();
    c.effects = Effects::neutral(c.duration().unwrap());
    c.effects.volume.keys = keys(-9000, 0);
    c.effects.fade_in = Frame(3);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let golden = original(&plan, &tools, false);
    let q = |n: i64| (n * 1001 * 48000 / 30000) as usize;
    assert_eq!(golden.len(), q(plan.total_frames()) * 8);
    for at in [0, 1, 3, 7, plan.total_frames() - 1] {
        assert_eq!(
            run(&plan.audio_job(&tools, Frame(at)).unwrap()),
            golden[q(at) * 8..]
        );
    }
}
#[test]
fn still_and_short_source_padding_match_original_at_end() {
    let f = Fixture::new();
    let tools = tools();
    f.moving(&tools);
    let out = std::process::Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(f.0.join("moving.mkv"))
        .args(["-frames:v", "1"])
        .arg(f.0.join("still.png"))
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut p = project();
    let id = AssetId::new("still").unwrap();
    let mut asset = p.assets.values().next().unwrap().clone();
    asset.path = "still.png".into();
    asset.still_image = true;
    asset.audio = None;
    p.assets.insert(id.clone(), asset);
    let mut c = p.tracks[0].clips[0].clone();
    c.id = "still".into();
    c.asset_id = id;
    c.start = Frame(65);
    c.out_frame = SourceFrame::integer(5);
    c.effects = Effects::neutral(Frame(5));
    p.tracks[0].clips.push(c);
    // Asset metadata deliberately overstates actual source length to exercise finite last-frame padding.
    p.assets
        .get_mut(&AssetId::new("moving").unwrap())
        .unwrap()
        .duration = Frame(65);
    p.tracks[0].clips[0].out_frame = SourceFrame::integer(63);
    let plan = timeline::compile(&p, &f.0).unwrap();
    let job = plan.video_job(&tools, Frame(65)).unwrap();
    assert_eq!(input_count(&job), 1);
    assert!(graph(&job).contains("[0:0]"));
    assert!(job.args.iter().any(|arg| arg == "image2"));
    assert_eq!(input_count(&plan.audio_job(&tools, Frame(65)).unwrap()), 0);
    assert_oracle(&p, &f, &tools, &[59, 60, 62, 63, 64, 65, 69]);
}
fn input_count(job: &JobSpec) -> usize {
    job.args.iter().filter(|arg| *arg == "-i").count()
}
#[test]
fn playback_prunes_completed_cuts_but_keeps_future_inputs_and_exact_clocks() {
    let tools = tools();
    let f = Fixture::new();
    f.moving(&tools);
    let mut p = project();
    let template = p.tracks[0].clips[0].clone();
    p.tracks[0].clips = (0..4)
        .map(|i| {
            let mut c = template.clone();
            c.id = format!("cut{i}");
            c.start = Frame(i * 12);
            c.in_frame = SourceFrame::integer(i * 5);
            c.out_frame = SourceFrame::integer(i * 5 + 10);
            c.effects = Effects::neutral(Frame(10));
            c
        })
        .collect();
    let plan = timeline::compile(&p, &f.0).unwrap();
    let audio = original(&plan, &tools, false);
    for (at, expected) in [(22, 2), (24, 2), (33, 2), (34, 1), (40, 1)] {
        let video = plan.video_job(&tools, Frame(at)).unwrap();
        let sound = plan.audio_job(&tools, Frame(at)).unwrap();
        assert_eq!(input_count(&video), expected);
        assert_eq!(input_count(&sound), expected);
        assert!(run(&sound) == audio[at as usize * 1600 * 8..]);
    }
    assert_eq!(plan.input_args().iter().filter(|a| *a == "-i").count(), 4);
    assert_oracle(&p, &f, &tools, &[22, 24, 33, 34, 40]);
}
#[test]
fn preview_does_not_open_past_or_future_media() {
    let tools = tools();
    let f = Fixture::new();
    f.moving(&tools);
    let mut p = project();
    let mut middle = p.tracks[0].clips[0].clone();
    let mut asset = p.assets[&middle.asset_id].clone();
    asset.path = "middle.mkv".into();
    std::fs::copy(f.0.join("moving.mkv"), f.0.join("middle.mkv")).unwrap();
    middle.asset_id = AssetId::new("middle").unwrap();
    p.assets.insert(middle.asset_id.clone(), asset);
    middle.id = "middle".into();
    middle.start = Frame(61);
    let mut last = p.tracks[0].clips[0].clone();
    last.id = "last".into();
    last.start = Frame(121);
    p.tracks[0].clips.extend([middle, last]);
    let plan = timeline::compile(&p, &f.0).unwrap();
    std::fs::remove_file(f.0.join("moving.mkv")).unwrap();
    for at in [60, 61] {
        timeline::preview(&plan, &tools, Frame(at), &CancelToken::default()).unwrap();
    }
}
