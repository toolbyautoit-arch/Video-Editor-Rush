use shotcut::{
    media::{CancelToken, Toolchain},
    render::timeline,
    timeline::{
        Asset, AssetId, AudioInfo, Clip, Effects, Frame, Project, Rate, SourceFrame, Track,
        TrackKind, VideoInfo,
    },
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "transition-render-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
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
fn fixture(f: &Fixture, name: &str, color: &str, sample: f32) {
    let out = std::process::Command::new(tools().ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c={color}:s=64x48:r=30:d=2"),
            "-f",
            "lavfi",
            "-i",
            &format!("aevalsrc={sample}|{sample}:s=48000:d=2"),
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "bgra",
            "-c:a",
            "pcm_f32le",
        ])
        .arg(f.0.join(name))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn project(f: &Fixture) -> Project {
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    p.tracks.truncate(1);
    for (id, col, sample) in [("a", "red", 0.25), ("b", "blue", 0.75), ("g", "lime", 0.0)] {
        fixture(f, &format!("{id}.mkv"), col, sample);
        p.assets.insert(
            AssetId::new(id).unwrap(),
            Asset {
                path: format!("{id}.mkv").into(),
                duration: Frame(60),
                duration_rate: Rate::new(30, 1).unwrap(),
                video: Some(VideoInfo {
                    stream_index: 0,
                    width: 64,
                    height: 48,
                    frame_rate: Rate::new(30, 1).unwrap(),
                    time_base: Rate::new(1, 30).unwrap(),
                    start_pts: 0,
                }),
                audio: Some(AudioInfo {
                    codec: "pcm_f32le".into(),
                    stream_index: 1,
                    sample_rate: 48000,
                    channels: 2,
                    time_base: Rate::new(1, 48000).unwrap(),
                    start_pts: 0,
                }),
                still_image: false,
            },
        );
    }
    let clip = |id: &str, start, d| Clip {
        id: id.into(),
        asset_id: AssetId::new(id).unwrap(),
        start: Frame(start),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(d),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(d)),
    };
    p.tracks[0].clips = vec![clip("g", 0, 51)];
    p.tracks.push(Track {
        id: "upper".into(),
        name: "upper".into(),
        kind: TrackKind::Video,
        muted: false,
        hidden: false,
        locked: false,
        clips: vec![clip("a", 0, 31), clip("b", 31, 31)],
    });
    p
}
fn transition(mut p: Project) -> Project {
    // Deserialize the additive contract, so baseline tests compile before domain lands.
    p.tracks[1].clips[1].start = Frame(20);
    let mut json = serde_json::to_value(p).unwrap();
    json["transitions"] = serde_json::json!([{"id":"ab","left_clip":"a","right_clip":"b","duration":11,"kind":serde_json::to_value(shotcut::timeline::TransitionKind::Crossfade).unwrap()}]);
    serde_json::from_value(json).unwrap()
}
fn pixel(plan: &timeline::TimelineRenderPlan, k: i64) -> [u8; 4] {
    let image = timeline::preview(plan, &tools(), Frame(k), &CancelToken::default()).unwrap();
    image.rgba[(24 * 64 + 32) * 4..(24 * 64 + 32) * 4 + 4]
        .try_into()
        .unwrap()
}
#[test]
fn decoded_crossfade_endpoints_midpoint_lower_track_and_order() {
    let f = Fixture::new();
    let mut p = transition(project(&f));
    let plan = timeline::compile(&p, &f.0).unwrap();
    for (k, want) in [
        (19, [254, 0, 0]),
        (20, [254, 0, 0]),
        (25, [127, 0, 127]),
        (30, [0, 0, 254]),
        (31, [0, 0, 254]),
    ] {
        let got = pixel(&plan, k);
        for c in 0..3 {
            assert!(
                (i16::from(got[c]) - want[c] as i16).abs() <= 4,
                "frame {k}: {got:?}"
            );
        }
    }
    p.tracks[1].clips.reverse();
    let reversed = timeline::compile(&p, &f.0).unwrap();
    assert_eq!(pixel(&plan, 25), pixel(&reversed, 25));
}
#[test]
fn decoded_transition_pcm_is_samplewise_and_seek_is_suffix() {
    let f = Fixture::new();
    let p = transition(project(&f));
    let plan = timeline::compile(&p, &f.0).unwrap();
    let read = |at| {
        let out = shotcut::media::run(
            &plan.audio_job(&tools(), Frame(at)).unwrap(),
            &CancelToken::default(),
        )
        .unwrap();
        out.stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| f32::from_le_bytes(*x))
            .collect::<Vec<_>>()
    };
    let all = read(0);
    assert_eq!(all.len(), 51 * 1600 * 2);
    for q in 20 * 1600..31 * 1600 {
        let u = (q - 20 * 1600) as f32 / (11 * 1600 - 1) as f32;
        let want = 0.25 * (1.0 - u) + 0.75 * u;
        assert!(
            (all[2 * q] - want).abs() < 1e-5,
            "q={q}: {} vs {want}",
            all[2 * q]
        );
    }
    assert_eq!(read(25), all[25 * 1600 * 2..]);
}

#[test]
fn decoded_premultiplied_half_alpha_and_transformed_canvas() {
    let f = Fixture::new();
    let mut p = transition(project(&f));
    p.tracks[1].clips[0].effects.opacity.value = 500_000;
    p.tracks[1].clips[0].effects.scale.value = 500_000;
    p.tracks[1].clips[0].effects.x.value = 8;
    let plan = timeline::compile(&p, &f.0).unwrap();
    let center = pixel(&plan, 25); // (.5*.5 red + .5 blue), alpha .75 over green
    for (got, want) in center[..3].iter().zip([64_i16, 64, 127]) {
        assert!((i16::from(*got) - want).abs() <= 4, "{center:?}");
    }
    let image = timeline::preview(&plan, &tools(), Frame(25), &CancelToken::default()).unwrap();
    let outside = &image.rgba[(2 * 64 + 2) * 4..(2 * 64 + 2) * 4 + 4];
    for (got, want) in outside[..3].iter().zip([0_i16, 128, 127]) {
        assert!((i16::from(*got) - want).abs() <= 4, "{outside:?}");
    }
}
#[test]
fn ntsc_sample_window_and_existing_volume_multiply_exactly() {
    let f = Fixture::new();
    let mut p = transition(project(&f));
    p.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    // Make Q(E)-Q(S) differ from Q(D), while preserving a valid explicit overlap.
    p.tracks[1].clips[0].start = Frame(1);
    p.tracks[1].clips[1].start = Frame(21);
    p.tracks[1].clips[0].effects.volume.value = -6000;
    let plan = timeline::compile(&p, &f.0).unwrap();
    let read = |at| {
        shotcut::media::run(
            &plan.audio_job(&tools(), Frame(at)).unwrap(),
            &CancelToken::default(),
        )
        .unwrap()
        .stdout
    };
    let raw = read(0);
    let q = |f: i64| f * 1001 * 48000 / 30000;
    assert_eq!(raw.len(), q(52) as usize * 8);
    let a = q(21);
    let b = q(32);
    let volume = 10_f64.powf(-0.3) as f32;
    for sample in a..b {
        let u = (sample - a) as f32 / (b - a - 1) as f32;
        let got = f32::from_le_bytes(
            raw[sample as usize * 8..sample as usize * 8 + 4]
                .try_into()
                .unwrap(),
        );
        let want = 0.25 * volume * (1.0 - u) + 0.75 * u;
        assert!(
            (got - want).abs() < 1e-5,
            "sample {sample} got {got} want {want}"
        );
    }
    assert_eq!(read(26), raw[q(26) as usize * 8..]);
}
