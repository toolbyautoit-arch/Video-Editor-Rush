use shotcut::{
    media::{self, CancelToken, JobSpec, Toolchain},
    render::timeline,
    timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
};
use std::{fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(job: &JobSpec) -> Vec<u8> {
    media::run(job, &CancelToken::default()).unwrap().stdout
}

#[test]
fn ten_second_seek_matches_linear_preview_and_plays_audio() {
    check_seek(false);
}

#[test]
fn ten_second_seek_holds_seven_second_frame_in_sparse_vfr_gap() {
    check_seek(true);
}

fn check_seek(sparse: bool) {
    let seconds = if sparse { 12 } else { 11 };
    let frames = seconds * 30;
    let tools = Toolchain::discover().unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "playback-seek-accuracy-{}-{seconds}",
            std::process::id()
        ));
    fs::create_dir(&dir).unwrap();
    let fixture = Fixture(dir);
    let path = fixture.0.join("moving.mkv");
    // Silence before 10s makes restarting audio at zero observable.
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc=size=64x48:rate=30:duration={seconds}"),
        "-f",
        "lavfi",
        "-i",
        &format!(
            "sine=frequency=733:sample_rate=48000:duration={},adelay=10000",
            seconds - 10
        ),
        "-c:v",
        "ffv1",
        "-pix_fmt",
        "bgr0",
        "-c:a",
        "pcm_f32le",
    ]);
    if sparse {
        // Preserve timestamps so the 7s frame is followed directly by 11s.
        cmd.args([
            "-vf",
            r"select=lte(n\,210)+gte(n\,330)",
            "-fps_mode",
            "vfr",
            "-force_key_frames",
            "7",
        ]);
    }
    let output = cmd.arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let cancel = CancelToken::default();
    let mut asset = media::probe_asset(&path, &tools, &cancel).unwrap();
    asset.path = "moving.mkv".into();
    let mut project = Project::default();
    project.profile.width = 64;
    project.profile.height = 48;
    project.profile.frame_rate = Rate::new(30, 1).unwrap();
    let id = AssetId::new("moving").unwrap();
    project.assets.insert(id.clone(), asset);
    project.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(frames),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(frames)),
    });
    let plan = timeline::compile(&project, &fixture.0).unwrap();
    let at = Frame(300);
    let video = plan.video_job(&tools, at).unwrap();
    let audio = plan.audio_job(&tools, at).unwrap();

    // Select the reference from the full export graph, bypassing playback windowing.
    let reference = Command::new(&tools.ffmpeg)
        .args(["-nostdin", "-v", "error", "-filter_complex_threads", "1"])
        .args(plan.input_args())
        .arg("-filter_complex")
        .arg(format!("{};[aout]anullsink", plan.filtergraph()))
        .args([
            "-map",
            "[vout]",
            "-frames:v",
            &frames.to_string(),
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    const BYTES: usize = 64 * 48 * 4;
    assert_eq!(reference.stdout.len(), frames as usize * BYTES);
    let frame = |n: usize| &reference.stdout[n * BYTES..(n + 1) * BYTES];
    let expected = frame(300);
    if sparse {
        assert!(
            expected == frame(210),
            "full decode did not hold the 7s frame"
        );
        assert!(expected != frame(330), "11s frame must be distinct");
    }
    let preview = timeline::preview(&plan, &tools, at, &cancel).unwrap();
    assert!(preview.rgba == expected, "preview differs at 10s");
    assert!(run(&video).starts_with(expected), "playback differs at 10s");
    let pcm = run(&audio);
    assert!(
        pcm.as_chunks::<4>().0.iter().take(4800 * 2).any(|b| {
            let sample = f32::from_le_bytes(*b);
            sample.is_finite() && sample.abs() > 0.001
        }),
        "no audible PCM in the first 100ms after seeking"
    );

    // Sparse sources may require a linear fallback.
    if sparse {
        return;
    }
    let input = video.args.iter().position(|a| a == "-i").unwrap();
    let input_seek = video.args[..input].iter().any(|a| a == "-ss");
    let video_sink = audio.args.windows(2).any(|pair| {
        if pair[0] == "-/filter_complex" {
            fs::read_to_string(&pair[1]).unwrap().contains("]nullsink")
        } else {
            pair[0] == "-filter_complex" && pair[1].to_string_lossy().contains("]nullsink")
        }
    });
    assert!(
        input_seek && !video_sink,
        "simple A/V seek requires video input -ss (present: {input_seek}) and no video nullsink in audio job (present: {video_sink})"
    );
}
