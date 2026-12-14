use shotcut::{domain, media, render};

use domain::{AssetId, AudioInfo, Clip, Frame, MediaAsset, MediaInfo, Project, Rate, VideoInfo};
use media::{CancelToken, JobSpec, Toolchain};
use render::{RenderError, compile, preview};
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
                "render-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn project(path: &str, audio: bool) -> Project {
    let id = AssetId::new("source").unwrap();
    let mut project = Project::default();
    project.assets.insert(
        id.clone(),
        MediaAsset {
            path: path.into(),
            info: MediaInfo {
                duration: Frame(25),
                video: VideoInfo {
                    stream_index: 0,
                    width: 64,
                    height: 48,
                    frame_rate: Rate::new(25, 1).unwrap(),
                    time_base: Rate::new(1, 1000).unwrap(),
                    start_pts: 1000,
                },
                audio: audio.then(|| AudioInfo {
                    stream_index: 1,
                    codec: "pcm_s16le".into(),
                    sample_rate: 44100,
                    channels: 1,
                    time_base: Rate::new(1, 1000).unwrap(),
                    start_pts: 1250,
                }),
            },
        },
    );
    project.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(4),
        out_frame: Frame(9),
    });
    project
}
#[test]
fn inputs_are_resolved_once_per_clip_and_graph_trims_normalized_frames() {
    let f = Fixture::new();
    std::fs::write(f.0.join("source [x];.mkv"), b"fixture").unwrap();
    let mut p = project("source [x];.mkv", true);
    p.track.clips.push(p.track.clips[0].clone());
    let plan = compile(&p, &f.0).unwrap();
    assert_eq!(plan.total_frames, 10);
    assert_eq!(plan.inputs.len(), 2);
    assert_eq!(
        plan.input_args(),
        vec![
            OsString::from("-i"),
            plan.inputs[0].clone().into_os_string(),
            OsString::from("-i"),
            plan.inputs[1].clone().into_os_string()
        ]
    );
    let graph = plan.filtergraph();
    assert!(graph.find("fps=30").unwrap() < graph.find("trim=start_frame=4:end_frame=9").unwrap());
    assert!(!graph.contains("source [x]"));
    assert!(graph.contains("concat=n=2:v=1:a=1[vout][aout]"));
    assert_eq!(graph.matches("scale=1280:720").count(), 2);
    assert!(graph.contains("trim=start_frame=4:end_frame=9"));
    assert!(graph.contains("start_sample=6400:end_sample=14400"));
    assert!(graph.contains("(12000)/(48000*TB)"));
    assert!(graph.contains("setsar=1,format=yuv420p"));
}
#[test]
fn backslash_stored_paths_resolve_to_native_subdirectories() {
    let f = Fixture::new();
    let directory = f.0.join("subdir").join("media");
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("source.mkv");
    std::fs::write(&source, b"fixture").unwrap();

    for stored in [r"subdir\media\source.mkv", r".\subdir//.\media\\source.mkv"] {
        let plan = compile(&project(stored, false), &f.0).unwrap();
        assert_eq!(plan.inputs, vec![source.canonicalize().unwrap()]);
    }
}

#[test]
fn silent_video_gets_stereo_48k_audio() {
    let f = Fixture::new();
    std::fs::write(f.0.join("silent.mkv"), b"x").unwrap();
    let plan = compile(&project("silent.mkv", false), &f.0).unwrap();
    assert!(plan.filtergraph().contains("anullsrc=r=48000:cl=stereo"));
    assert!(plan.filtergraph().contains("end_sample=8000"));
}
#[test]
fn empty_missing_and_unsafe_inputs_are_rejected() {
    let f = Fixture::new();
    assert!(matches!(
        compile(&Project::default(), &f.0),
        Err(RenderError::Invalid(_))
    ));
    assert!(compile(&project("missing.mkv", false), &f.0).is_err());
    assert!(compile(&project("../outside.mkv", false), &f.0).is_err());
}
#[test]
fn duplicate_stream_metadata_is_rejected_without_panicking() {
    let f = Fixture::new();
    std::fs::write(f.0.join("x"), b"x").unwrap();
    let mut p = project("x", true);
    p.assets
        .values_mut()
        .next()
        .unwrap()
        .info
        .audio
        .as_mut()
        .unwrap()
        .stream_index = 0;
    assert!(matches!(compile(&p, &f.0), Err(RenderError::Invalid(_))));
}
#[test]
fn frame_sample_arithmetic_overflow_is_rejected_during_compile() {
    let f = Fixture::new();
    std::fs::write(f.0.join("x"), b"x").unwrap();
    let mut p = project("x", false);
    let clip = &mut p.track.clips[0];
    clip.in_frame = Frame(i64::MAX - 1);
    clip.out_frame = Frame(i64::MAX);
    p.assets.values_mut().next().unwrap().info.duration = Frame(i64::MAX);
    assert!(compile(&p, &f.0).is_err());
}
#[test]
fn preview_rejects_half_open_bounds_before_spawning() {
    let f = Fixture::new();
    std::fs::write(f.0.join("x"), b"x").unwrap();
    let plan = compile(&project("x", false), &f.0).unwrap();
    let tools = Toolchain {
        ffmpeg: "does-not-exist".into(),
        ffprobe: "does-not-exist".into(),
    };
    for frame in [-1, 5] {
        assert!(matches!(
            preview(&plan, &tools, Frame(frame), &CancelToken::default()),
            Err(RenderError::Invalid(_))
        ));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(matches!(
        preview(&plan, &tools, Frame(0), &cancel),
        Err(RenderError::Cancelled)
    ));
}

fn tools() -> Option<Toolchain> {
    match Toolchain::discover() {
        Ok(tools) => Some(tools),
        Err(error) => {
            eprintln!("SKIP: FFmpeg unavailable: {error}");
            None
        }
    }
}
#[test]
fn real_ffmpeg_preview_normalizes_trim_concat_audio_and_silent_video() {
    let f = Fixture::new();
    let Some(tools) = tools() else { return };
    for (name, color, rate, audio) in [
        ("red.mkv", "red", "25", true),
        ("blue.mkv", "blue", "24", false),
        ("green.mkv", "green", "60", false),
    ] {
        let mut args: Vec<OsString> = [
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c={color}:s=64x48:r={rate}:d=1"),
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        if audio {
            args.extend(
                [
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=44100:duration=1",
                    "-c:a",
                    "pcm_s16le",
                ]
                .map(Into::into),
            );
        }
        if name == "green.mkv" {
            args.extend(["-frames:v", "1"].map(Into::into));
        }
        args.extend(["-c:v", "ffv1", "-y"].map(Into::into));
        args.push(f.0.join(name).into_os_string());
        media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            },
            &CancelToken::default(),
        )
        .unwrap();
    }
    let mut p = Project::default();
    for (name, start, end) in [("red.mkv", 5, 8), ("blue.mkv", 1, 3), ("green.mkv", 0, 1)] {
        let id = AssetId::new(name).unwrap();
        p.assets.insert(
            id.clone(),
            MediaAsset {
                path: name.into(),
                info: media::probe(&f.0.join(name), &tools).unwrap(),
            },
        );
        p.track.clips.push(Clip {
            asset_id: id,
            in_frame: Frame(start),
            out_frame: Frame(end),
        });
    }
    let plan = compile(&p, &f.0).unwrap();
    assert_eq!(plan.total_frames, 6);
    for (frame, expected) in [
        (0, "red"),
        (2, "red"),
        (3, "blue"),
        (4, "blue"),
        (5, "green"),
    ] {
        let result = preview(&plan, &tools, Frame(frame), &CancelToken::default()).unwrap();
        assert_eq!(
            (result.width, result.height, result.rgba.len()),
            (1280, 720, 1280 * 720 * 4)
        );
        let pixel = &result.rgba[(360 * 1280 + 640) * 4..][..4];
        assert_eq!(pixel[3], 255);
        match expected {
            "red" => assert!(
                pixel[0] > 200 && pixel[1] < 30 && pixel[2] < 30,
                "{expected}: {pixel:?}"
            ),
            "blue" => assert!(
                pixel[2] > 200 && pixel[0] < 30 && pixel[1] < 30,
                "{expected}: {pixel:?}"
            ),
            _ => assert!(
                pixel[1] > 100 && pixel[1] < 150 && pixel[0] < 30 && pixel[2] < 30,
                "{expected}: {pixel:?}"
            ),
        }
    }
    // Consume BOTH shared outputs to check audio is finite and exactly five 30fps frames.
    let mut args: Vec<OsString> = ["-v", "error", "-nostdin"].map(Into::into).to_vec();
    args.extend(plan.input_args());
    args.extend([
        OsString::from("-filter_complex"),
        plan.filtergraph().into(),
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        "[aout]".into(),
        "-c:v".into(),
        "ffv1".into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        "-y".into(),
        f.0.join("joined.mkv").into_os_string(),
    ]);
    media::run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    let info = media::probe(&f.0.join("joined.mkv"), &tools).unwrap();
    assert!(info.audio.is_some());
    assert_eq!(info.video.frame_rate, Rate::new(30, 1).unwrap());
    assert_eq!(info.duration, Frame(6));
}
#[test]
fn real_anamorphic_preview_and_export_preserve_display_aspect() {
    let Some(tools) = tools() else { return };
    let f = Fixture::new();
    let source = f.0.join("anamorphic.mkv");
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=720x576:r=30:d=0.1,setsar=16/15",
        "-c:v",
        "ffv1",
        "-y",
    ]
    .map(Into::into)
    .to_vec();
    args.push(source.clone().into_os_string());
    media::run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=sample_aspect_ratio,display_aspect_ratio",
        "-of",
        "default=noprint_wrappers=1",
    ]
    .map(Into::into)
    .to_vec();
    args.push(source.clone().into_os_string());
    let metadata = media::run(
        &JobSpec {
            executable: tools.ffprobe.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    let metadata = String::from_utf8(metadata.stdout).unwrap();
    assert!(metadata.contains("sample_aspect_ratio=16:15"), "{metadata}");
    assert!(metadata.contains("display_aspect_ratio=4:3"), "{metadata}");
    let id = AssetId::new("anamorphic").unwrap();
    let mut p = Project::default();
    p.assets.insert(
        id.clone(),
        MediaAsset {
            path: "anamorphic.mkv".into(),
            info: media::probe(&source, &tools).unwrap(),
        },
    );
    p.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(0),
        out_frame: Frame(3),
    });
    let plan = compile(&p, &f.0).unwrap();
    let frame = preview(&plan, &tools, Frame(0), &CancelToken::default()).unwrap();
    assert_blue_display_aspect(&frame.rgba, "preview");
    // Exercise the actual MP4 worker, not a second hand-copied filter graph.
    let destination = f.0.join("anamorphic.mp4");
    let handle = render::start_export(plan, tools.clone(), destination.clone()).unwrap();
    loop {
        match handle
            .events
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
        {
            render::ExportEvent::Progress(_) => {}
            render::ExportEvent::Completed(path) => {
                assert_eq!(path, destination);
                break;
            }
            event => panic!("export failed: {event:?}"),
        }
    }
    let info = media::probe(&destination, &tools).unwrap();
    assert_eq!((info.video.width, info.video.height), (1280, 720));
    assert_eq!(info.video.frame_rate, Rate::new(30, 1).unwrap());
    assert_eq!(info.duration, Frame(3));
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=sample_aspect_ratio,display_aspect_ratio",
        "-of",
        "default=noprint_wrappers=1",
    ]
    .map(Into::into)
    .to_vec();
    args.push(destination.clone().into_os_string());
    let metadata = media::run(
        &JobSpec {
            executable: tools.ffprobe.clone(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    let metadata = String::from_utf8(metadata.stdout).unwrap();
    assert!(metadata.contains("sample_aspect_ratio=1:1"), "{metadata}");
    assert!(metadata.contains("display_aspect_ratio=16:9"), "{metadata}");
    let mut args: Vec<OsString> = ["-v", "error", "-nostdin", "-i"].map(Into::into).to_vec();
    args.push(destination.into_os_string());
    args.extend(
        [
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ]
        .map(Into::into),
    );
    let decoded = media::run(
        &JobSpec {
            executable: tools.ffmpeg,
            args,
        },
        &CancelToken::default(),
    )
    .unwrap();
    assert_blue_display_aspect(&decoded.stdout, "export");
}
fn assert_blue_display_aspect(rgba: &[u8], context: &str) {
    assert_eq!(rgba.len(), 1280 * 720 * 4);
    let row = &rgba[360 * 1280 * 4..361 * 1280 * 4];
    let blue: Vec<_> = row
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(x, pixel)| (pixel[2] > 200 && pixel[0] < 30 && pixel[1] < 30).then_some(x))
        .collect();
    eprintln!(
        "{context}: blue width {}, x={:?}..{:?}",
        blue.len(),
        blue.first(),
        blue.last()
    );
    assert_eq!(
        blue.len(),
        960,
        "{context}: 4:3 content must fill 960 pixels at 720 high"
    );
    assert_eq!(
        (blue.first(), blue.last()),
        (Some(&160), Some(&1119)),
        "{context}: content must be centered"
    );
    for x in [0, 159, 1120, 1279] {
        assert!(
            row[x * 4..x * 4 + 3].iter().all(|&channel| channel < 30),
            "{context}: expected black pillarbox at x={x}"
        );
    }
}
