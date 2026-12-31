//! Regression for Windows error 206 on ordinary timelines (no captions or transitions).
use shotcut::{
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{
        ExportEvent,
        timeline::{
            self, ExportContainer, ExportQuality, ExportSettings, TimelineRenderPlan, VideoCodec,
        },
    },
    timeline::{
        AssetId, Clip, Effects, Frame, Interpolation, Keyframe, Project, Rate, SourceFrame,
    },
};
use std::{fs, path::PathBuf, time::Duration};

const CUTS: i64 = 20;
const FRAMES: i64 = 8;
const RGBA: usize = 64 * 48 * 4;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> (Dir, Toolchain, TimelineRenderPlan) {
    let tools = Toolchain::discover().expect("FFmpeg and ffprobe required");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("long graph-{}-{name}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = Dir(root);
    let source = dir.0.join("av.mkv");
    let mut generate = JobSpec {
        executable: tools.ffmpeg.clone(),
        args: [
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=64x48:r=50:d=0.2",
            "-f",
            "lavfi",
            "-i",
            "sine=sample_rate=48000:duration=0.2",
            "-c:v",
            "ffv1",
            "-threads",
            "1",
            "-c:a",
            "pcm_s16le",
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
    };
    generate.args.push(source.clone().into_os_string());
    media::run(&generate, &CancelToken::default()).unwrap();
    let mut asset = media::probe_asset(&source, &tools, &CancelToken::default()).unwrap();
    asset.path = "av.mkv".into();
    let mut project = Project::default();
    project.profile.width = 64;
    project.profile.height = 48;
    project.profile.frame_rate = Rate::new(50, 1).unwrap();
    let id = AssetId::new("av").unwrap();
    project.assets.insert(id.clone(), asset);
    for i in 0..CUTS {
        let mut effects = Effects::neutral(Frame(FRAMES));
        // Rotation keeps even one-frame preview on the full compositor path.
        if i == 0 {
            effects.rotation.value = 1_000;
        }
        // Make the independent audio-only graph too large for CreateProcessW too.
        effects.volume.keys = (0..FRAMES)
            .map(|n| Keyframe {
                at: Frame(n),
                value: if n % 2 == 0 { 1_000 } else { 2_000 },
                interpolation: Interpolation::Linear,
            })
            .collect();
        project.tracks[0].clips.push(Clip {
            id: format!("cut-{i}"),
            asset_id: id.clone(),
            start: Frame(i * FRAMES),
            // Restart the source at every cut: these are not coalescible splits.
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(FRAMES),
            speed: Rate::new(1, 1).unwrap(),
            effects,
        });
    }
    let plan = timeline::compile(&project, &dir.0).unwrap();
    assert!(plan.filtergraph().encode_utf16().count() > 32_767);
    (dir, tools, plan)
}

fn play(job: JobSpec) -> Vec<u8> {
    assert!(
        !job.args.iter().any(|a| a == "-filter_complex"),
        "oversized inline graph"
    );
    let pair = job
        .args
        .windows(2)
        .find(|p| p[0] == "-/filter_complex")
        .expect("graph file");
    let graph = fs::read_to_string(&pair[1]).unwrap();
    assert!(
        graph.encode_utf16().count() > 32_767,
        "fixture no longer exercises overflow"
    );
    assert!(graph.contains("[stream]"));
    media::run(&job, &CancelToken::default()).unwrap().stdout
}

#[test]
fn long_video_playback_matches_one_frame_preview() {
    let (_dir, tools, plan) = fixture("video");
    let start = Frame(1);
    let preview = timeline::preview(&plan, &tools, start, &CancelToken::default()).unwrap();
    let video = play(plan.video_job(&tools, start).unwrap());
    assert_eq!(video.len(), (CUTS * FRAMES - start.0) as usize * RGBA);
    assert_eq!(&video[..RGBA], preview.rgba.as_slice());
    assert!(video[RGBA / 2 + 32 * 4] > 200, "expected red center pixel");
}

#[test]
fn long_audio_playback_uses_file_and_returns_stereo_pcm() {
    let (_dir, tools, plan) = fixture("audio");
    let pcm = play(plan.audio_job(&tools, Frame(0)).unwrap());
    assert_eq!(pcm.len(), (CUTS * FRAMES) as usize * (48_000 / 50) * 2 * 4);
    assert!(pcm.iter().any(|&b| b != 0));
}

#[test]
fn long_cpu_export_owns_graph_until_completion() {
    let (dir, tools, plan) = fixture("export");
    let path = dir.0.join("out.mkv");
    let settings = ExportSettings {
        container: ExportContainer::Matroska,
        video_codec: VideoCodec::Ffv1,
        quality: ExportQuality::Lossless,
        ..ExportSettings::default()
    };
    let export =
        timeline::start_export_with_settings(plan, tools.clone(), path.clone(), settings).unwrap();
    loop {
        match export.events.recv_timeout(Duration::from_secs(30)).unwrap() {
            ExportEvent::Progress(_) => continue,
            ExportEvent::Completed(_) => break,
            other => panic!("expected successful CPU export, got {other:?}"),
        }
    }
    let info = media::probe(&path, &tools).unwrap();
    assert_eq!(info.duration, Frame(CUTS * FRAMES));
    assert_eq!(info.audio.unwrap().channels, 2);
}
