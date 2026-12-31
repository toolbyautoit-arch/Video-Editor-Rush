use shotcut::{
    domain::{AssetId, AudioInfo, Frame, Rate, VideoInfo},
    media::{self, CancelToken, Toolchain},
    render::{
        ExportEvent, ExportHandle,
        timeline::{
            self, EncodingBackend as B, ExportContainer as C, ExportOptions, ExportPreset,
            ExportQuality as Q, ExportSettings, VideoCodec as V,
        },
    },
    timeline::{Asset, Clip, Effects, Project, SourceFrame},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn settings(container: C, video_codec: V, backend: B, quality: Q) -> ExportSettings {
    ExportSettings {
        container,
        video_codec,
        backend,
        quality,
        audio_bitrate_kbps: 320,
    }
}
fn args(s: &ExportSettings) -> Vec<String> {
    s.video_args()
        .unwrap()
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect()
}
fn pair(a: &[String], key: &str, value: &str) -> bool {
    a.windows(2).any(|p| p[0] == key && p[1] == value)
}
#[test]
fn defaults_legacy_mapping_and_exact_cpu_arguments() {
    assert_eq!(
        ExportOptions::default(),
        ExportOptions {
            preset: ExportPreset::H264Mp4,
            crf: 20,
            audio_bitrate_kbps: 192
        }
    );
    assert_eq!(
        ExportSettings::default(),
        settings(C::Mp4, V::H264, B::Cpu, Q::High)
    );
    for (preset, container, codec, encoder, tail) in [
        (
            ExportPreset::H264Mp4,
            C::Mp4,
            V::H264,
            "libx264",
            vec!["-preset", "medium"],
        ),
        (
            ExportPreset::HevcMp4,
            C::Mp4,
            V::Hevc,
            "libx265",
            vec![
                "-preset",
                "medium",
                "-x265-params",
                "pools=none:frame-threads=2:log-level=error",
                "-tag:v",
                "hvc1",
            ],
        ),
        (
            ExportPreset::Vp9Webm,
            C::WebM,
            V::Vp9,
            "libvpx-vp9",
            vec!["-b:v", "0", "-row-mt", "1", "-cpu-used", "4"],
        ),
    ] {
        let old = ExportOptions {
            preset,
            crf: 27,
            audio_bitrate_kbps: 224,
        };
        let converted = ExportSettings::from(old);
        assert_eq!(
            converted,
            ExportSettings {
                container,
                video_codec: codec,
                backend: B::Cpu,
                quality: Q::Quantizer(27),
                audio_bitrate_kbps: 224
            }
        );
        let mut expected = vec![
            "-c:v", encoder, "-threads", "2", "-pix_fmt", "yuv420p", "-crf", "27",
        ];
        expected.extend(tail);
        assert_eq!(args(&converted), expected);
    }
}
#[test]
fn encoder_specific_argument_matrix_and_named_quality() {
    for codec in [V::H264, V::Hevc] {
        for (backend, suffix) in [
            (B::Cpu, ""),
            (B::Nvenc, "nvenc"),
            (B::Qsv, "qsv"),
            (B::Amf, "amf"),
        ] {
            let s = settings(C::Mp4, codec, backend, Q::High);
            s.validate().unwrap();
            let a = args(&s);
            let prefix = if codec == V::H264 { "h264" } else { "hevc" };
            let encoder = if backend == B::Cpu {
                if codec == V::H264 {
                    "libx264".into()
                } else {
                    "libx265".into()
                }
            } else {
                format!("{prefix}_{suffix}")
            };
            assert_eq!(s.encoder_name(), encoder);
            assert!(pair(&a, "-c:v", &encoder));
            assert_eq!(a.iter().any(|x| x == "-crf"), backend == B::Cpu);
            if codec == V::Hevc {
                assert!(pair(&a, "-tag:v", "hvc1"));
            }
            match backend {
                B::Cpu => assert!(pair(&a, "-crf", "18")),
                B::Nvenc => {
                    for (k, v) in [
                        ("-rc", "constqp"),
                        ("-qp", "18"),
                        ("-preset", "p5"),
                        ("-tune", "hq"),
                    ] {
                        assert!(pair(&a, k, v));
                    }
                }
                B::Qsv => {
                    assert!(pair(&a, "-global_quality", "18"));
                    assert!(pair(&a, "-pix_fmt", "nv12"));
                }
                B::Amf => {
                    for (k, v) in [
                        ("-rc", "cqp"),
                        ("-quality", "quality"),
                        ("-qp_i", "18"),
                        ("-qp_p", "18"),
                        ("-pix_fmt", "nv12"),
                    ] {
                        assert!(pair(&a, k, v));
                    }
                    assert_eq!(a.iter().any(|x| x == "-qp_b"), codec == V::H264);
                }
            }
            for (quality, expected) in [
                (Q::Standard, if backend == B::Cpu { 20 } else { 23 }),
                (Q::High, 18),
                (Q::VisuallyLossless, 14),
                (Q::Quantizer(31), 31),
            ] {
                assert_eq!(
                    ExportSettings {
                        quality,
                        ..s.clone()
                    }
                    .quality_value(),
                    Some(expected)
                );
            }
        }
    }
    let master = settings(C::Matroska, V::Ffv1, B::Cpu, Q::Lossless);
    assert_eq!(master.quality_value(), None);
    assert_eq!(master.file_extension(), "mkv");
    assert_eq!(ExportSettings::default().file_extension(), "mp4");
    assert_eq!(
        settings(C::WebM, V::Vp9, B::Cpu, Q::High).file_extension(),
        "webm"
    );
    let a = args(&master);
    assert!(pair(&a, "-c:v", "ffv1"));
    assert!(pair(&a, "-level", "3"));
    assert!(pair(&a, "-pix_fmt", "bgra"));
    assert!(!a.iter().any(|x| x == "-crf" || x == "yuv420p"));
}
#[test]
fn source_lossless_requires_h264_nvenc_and_explicit_lossless_tuning() {
    let requested = settings(C::Mp4, V::H264, B::Nvenc, Q::Lossless);
    assert!(requested.source_lossless());
    let opts = args(&requested);
    for (name, value) in [
        ("-c:v", "h264_nvenc"),
        ("-tune", "lossless"),
        ("-rc", "constqp"),
        ("-qp", "0"),
    ] {
        assert!(pair(&opts, name, value));
    }
    for backend in [B::Cpu, B::Qsv, B::Amf] {
        assert!(
            settings(C::Mp4, V::H264, backend, Q::Lossless)
                .validate()
                .is_err()
        );
    }
    assert!(
        settings(C::Mp4, V::Hevc, B::Nvenc, Q::Lossless)
            .validate()
            .is_err()
    );
}
#[test]
fn validation_rejects_every_unsupported_tuple_and_quantizer_boundary() {
    for container in [C::Mp4, C::WebM, C::Matroska] {
        for codec in [V::H264, V::Hevc, V::Vp9, V::Ffv1] {
            for backend in [B::Cpu, B::Nvenc, B::Qsv, B::Amf] {
                let quality = if codec == V::Ffv1 {
                    Q::Lossless
                } else {
                    Q::High
                };
                let s = settings(container, codec, backend, quality);
                let valid = (container == C::Mp4 && matches!(codec, V::H264 | V::Hevc))
                    || (container == C::WebM && codec == V::Vp9 && backend == B::Cpu)
                    || (container == C::Matroska && codec == V::Ffv1 && backend == B::Cpu);
                assert_eq!(s.validate().is_ok(), valid, "{s:?}");
                assert_eq!(s.video_args().is_ok(), valid, "{s:?}");
            }
        }
    }
    for (codec, container, backend, min, max) in [
        (V::H264, C::Mp4, B::Cpu, 0, 51),
        (V::Hevc, C::Mp4, B::Cpu, 0, 51),
        (V::Vp9, C::WebM, B::Cpu, 0, 63),
        (V::H264, C::Mp4, B::Nvenc, 1, 51),
        (V::Hevc, C::Mp4, B::Qsv, 1, 51),
        (V::H264, C::Mp4, B::Amf, 1, 51),
    ] {
        for q in [0, 1, 51, 52, 63, 64, 255] {
            assert_eq!(
                settings(container, codec, backend, Q::Quantizer(q))
                    .validate()
                    .is_ok(),
                (min..=max).contains(&q)
            );
        }
    }
    for bitrate in [0, 31, 32, 512, 513, u32::MAX] {
        assert_eq!(
            ExportSettings {
                audio_bitrate_kbps: bitrate,
                ..ExportSettings::default()
            }
            .validate()
            .is_ok(),
            (32..=512).contains(&bitrate)
        );
        settings(C::Matroska, V::Ffv1, B::Cpu, Q::Lossless)
            .validate()
            .unwrap();
        ExportSettings {
            audio_bitrate_kbps: bitrate,
            ..settings(C::Matroska, V::Ffv1, B::Cpu, Q::Lossless)
        }
        .validate()
        .unwrap();
    }
    assert!(
        settings(C::Mp4, V::H264, B::Cpu, Q::Lossless)
            .validate()
            .is_err()
    );
    assert!(
        settings(C::Matroska, V::Ffv1, B::Cpu, Q::High)
            .validate()
            .is_err()
    );
}

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "configured-export-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn clean(&self) {
        assert!(!fs::read_dir(&self.0).unwrap().any(|p| {
            p.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shotcut-export-")
        }));
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn checked(command: &mut Command) -> Vec<u8> {
    let o = command.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
fn plan(f: &Fixture, tools: &Toolchain) -> timeline::TimelineRenderPlan {
    checked(
        Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=s=64x48:r=25:d=0.4",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=997:sample_rate=48000:duration=0.4",
                "-c:v",
                "ffv1",
                "-level",
                "3",
                "-pix_fmt",
                "bgra",
                "-c:a",
                "pcm_f32le",
            ])
            .arg(f.0.join("source.mkv")),
    );
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    p.profile.frame_rate = Rate::new(25, 1).unwrap();
    let id = AssetId::new("source").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "source.mkv".into(),
            duration: Frame(10),
            duration_rate: Rate::new(25, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 64,
                height: 48,
                frame_rate: Rate::new(25, 1).unwrap(),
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
    let mut effects = Effects::neutral(Frame(7));
    effects.opacity.value = 650_000;
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(7),
        speed: Rate::new(1, 1).unwrap(),
        effects,
    });
    timeline::compile(&p, &f.0).unwrap()
}
fn terminal(h: &ExportHandle) -> ExportEvent {
    let mut last = 0.0;
    loop {
        match h.events.recv_timeout(Duration::from_secs(30)).unwrap() {
            ExportEvent::Progress(p) => {
                assert!((last..=1.0).contains(&p));
                last = p;
            }
            e => return e,
        }
    }
}
fn probe(tools: &Toolchain, path: &Path) -> serde_json::Value {
    serde_json::from_slice(&checked(
        Command::new(&tools.ffprobe)
            .args([
                "-v",
                "error",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(path),
    ))
    .unwrap()
}
#[test]
fn zoom_and_grayscale_keep_alpha_and_render_together() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let mut project = plan(&f, &tools).project().clone();
    let fx = &mut project.tracks[0].clips[0].effects;
    fx.scale.value = 1_500_000;
    fx.grayscale = true;
    let plan = timeline::compile(&project, &f.0).unwrap();
    let image = timeline::preview(&plan, &tools, Frame(3), &CancelToken::default()).unwrap();
    let (pixels, rest) = image.rgba.as_chunks::<4>();
    assert!(rest.is_empty());
    assert!(
        pixels
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255)
    );
    assert!(pixels.iter().any(|p| p[0] > 50));
}

#[test]
fn zoom_changes_the_picture_and_agrees_in_preview_playback_and_export() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let original = plan(&f, &tools);
    let mut project = original.project().clone();
    project.tracks[0].clips[0].effects.scale.value = 2_000_000;
    let zoom = timeline::compile(&project, &f.0).unwrap();
    let cancel = CancelToken::default();
    let preview = timeline::preview(&zoom, &tools, Frame(3), &cancel).unwrap();
    assert_eq!((preview.width, preview.height), (64, 48));
    assert!(
        preview.rgba
            != timeline::preview(&original, &tools, Frame(3), &cancel)
                .unwrap()
                .rgba
    );
    let video = media::run(&zoom.video_job(&tools, Frame(0)).unwrap(), &cancel)
        .unwrap()
        .stdout;
    let bytes = 64 * 48 * 4;
    assert_eq!(video.len(), 7 * bytes);
    assert!(preview.rgba == video[3 * bytes..4 * bytes]);
    let dest = f.0.join("zoom.mkv");
    let h = timeline::start_export_with_settings(
        zoom,
        tools.clone(),
        dest.clone(),
        settings(C::Matroska, V::Ffv1, B::Cpu, Q::Lossless),
    )
    .unwrap();
    let event = terminal(&h);
    assert!(matches!(event, ExportEvent::Completed(_)), "{event:?}");
    let decoded = checked(
        Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&dest)
            .args([
                "-map", "0:v:0", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1",
            ]),
    );
    assert!(decoded == video, "zoomed export differs from playback");
}

#[test]
fn real_cpu_mux_and_lossless_rendered_master_match_shared_rgba_pcm_graph() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let plan = plan(&f, &tools);
    let before = fs::read(&plan.inputs()[0]).unwrap();
    let video = media::run(
        &plan.video_job(&tools, Frame(0)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout;
    let audio = media::run(
        &plan.audio_job(&tools, Frame(0)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout;
    assert_eq!(video.len(), 64 * 48 * 4 * 7);
    assert_eq!(audio.len(), 7 * 1920 * 2 * 4);
    assert!(
        audio
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| f32::from_le_bytes(*p).abs() > 0.01)
    );
    assert!(
        video
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0].abs_diff(p[1]) > 80)
    );
    // The shared compositor has an opaque canvas; source alpha is not preserved.
    assert!(video.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    for (s, codec, audio_codec) in [
        (ExportSettings::default(), "h264", "aac"),
        (settings(C::Mp4, V::Hevc, B::Cpu, Q::High), "hevc", "aac"),
        (settings(C::WebM, V::Vp9, B::Cpu, Q::High), "vp9", "opus"),
        (
            settings(C::Matroska, V::Ffv1, B::Cpu, Q::Lossless),
            "ffv1",
            "pcm_f32le",
        ),
    ] {
        let dest = f.0.join(format!("{codec}.arbitrary-suffix"));
        let h = timeline::start_export_with_settings(plan.clone(), tools.clone(), dest.clone(), s)
            .unwrap();
        let event = terminal(&h);
        assert!(matches!(event, ExportEvent::Completed(_)), "{event:?}");
        let j = probe(&tools, &dest);
        let streams = j["streams"].as_array().unwrap();
        let v = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
        let a = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
        assert_eq!(v["codec_name"], codec);
        assert_eq!(v["width"], 64);
        assert_eq!(v["height"], 48);
        assert_eq!(v["r_frame_rate"], "25/1");
        assert_eq!(a["codec_name"], audio_codec);
        assert_eq!(a["sample_rate"], "48000");
        assert_eq!(a["channels"], 2);
        let duration: f64 = j["format"]["duration"].as_str().unwrap().parse().unwrap();
        assert!((duration - 0.28).abs() < 0.1, "{codec}: {duration}");
        if codec == "ffv1" {
            assert_eq!(v["pix_fmt"], "bgra");
            let decoded = checked(
                Command::new(&tools.ffmpeg)
                    .args(["-v", "error", "-i"])
                    .arg(&dest)
                    .args([
                        "-map", "0:v:0", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1",
                    ]),
            );
            assert_eq!(decoded, video, "rendered-master RGBA must be byte exact");
            let pcm = checked(
                Command::new(&tools.ffmpeg)
                    .args(["-v", "error", "-i"])
                    .arg(&dest)
                    .args([
                        "-map",
                        "0:a:0",
                        "-c:a",
                        "pcm_f32le",
                        "-f",
                        "f32le",
                        "pipe:1",
                    ]),
            );
            assert_eq!(pcm, audio, "rendered-master PCM must be byte exact");
        }
        assert_eq!(fs::read(&plan.inputs()[0]).unwrap(), before);
        f.clean();
    }
}
#[test]
fn configured_path_protection_validation_cancellation_and_failure_cleanup() {
    let tools = Toolchain::discover().unwrap();
    let f = Fixture::new();
    let plan = plan(&f, &tools);
    let existing = f.0.join("existing.mp4");
    fs::write(&existing, b"protected").unwrap();
    for dest in [existing, plan.inputs()[0].clone()] {
        let before = fs::read(&dest).unwrap();
        let h = timeline::start_export_with_settings(
            plan.clone(),
            tools.clone(),
            dest.clone(),
            ExportSettings::default(),
        )
        .unwrap();
        assert!(matches!(terminal(&h), ExportEvent::Failed(_)));
        assert_eq!(fs::read(dest).unwrap(), before);
        f.clean();
    }
    let dest = f.0.join("cancel.mp4");
    let cancel = CancelToken::default();
    cancel.cancel();
    let h = timeline::start_export_with_settings_and_cancel(
        plan.clone(),
        tools.clone(),
        dest.clone(),
        ExportSettings::default(),
        cancel,
    )
    .unwrap();
    assert_eq!(terminal(&h), ExportEvent::Cancelled);
    assert!(!dest.exists());
    f.clean();
    assert!(
        timeline::start_export_with_settings(
            plan.clone(),
            tools.clone(),
            f.0.join("invalid"),
            settings(C::WebM, V::H264, B::Cpu, Q::High)
        )
        .is_err()
    );
    f.clean();
    fs::write(&plan.inputs()[0], b"invalid media").unwrap();
    let dest = f.0.join("failed.mp4");
    let h =
        timeline::start_export_with_settings(plan, tools, dest.clone(), ExportSettings::default())
            .unwrap();
    assert!(
        matches!(terminal(&h),ExportEvent::Failed(m) if m.contains("libx264") && m.contains("FFmpeg export failed"))
    );
    assert!(!dest.exists());
    f.clean();
}
#[test]
fn nvenc_decoder_retry_stays_private_and_keeps_the_selected_encoder() {
    let f = Fixture::new();
    let mut tools = Toolchain::discover().unwrap();
    let path = f.0.join("source.mp4");
    checked(
        Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=1",
                "-c:v",
                "libx264",
                "-threads:v",
                "2",
            ])
            .arg(&path),
    );
    let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
    asset.path = "source.mp4".into();
    let mut p = Project::default();
    let id = AssetId::new("source").unwrap();
    p.assets.insert(id.clone(), asset);
    p.tracks[0].clips.push(Clip {
        id: "cut".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(30),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(30)),
    });
    let plan = timeline::compile(&p, &f.0).unwrap();
    let source = f.0.join("decoder.rs");
    fs::write(&source, r#"
        fn main() {
            use std::{env, fs, path::Path};
            let exe = env::current_exe().unwrap();
            let args: Vec<_> = env::args().collect();
            let stage = Path::new(args.last().unwrap());
            assert_eq!(stage.extension().unwrap(), "stage");
            let pair = |k:&str, v:&str| args.windows(2).any(|p| p[0] == k && p[1] == v);
            assert!(pair("-c:v", "h264_nvenc") && pair("-qp", "18"));
            let marker = exe.with_extension("attempt");
            if pair("-hwaccel", "cuda") {
                assert!(!marker.exists());
                fs::write(marker, stage.to_str().unwrap()).unwrap();
                fs::write(stage, b"partial").unwrap();
                println!("frame=8");
                eprintln!("[h264 @ 0x10] Failed setup for format cuda: hwaccel initialisation returned error.");
                eprintln!("[vost#0:0/h264_nvenc @ 0x20] [enc:h264_nvenc @ 0x30] Could not open encoder before EOF");
                std::process::exit(1);
            }
            assert!(pair("-pix_fmt", "yuv420p"));
            assert_eq!(fs::read_to_string(&marker).unwrap(), stage.to_str().unwrap());
            assert_eq!(fs::metadata(stage).unwrap().len(), 0);
            fs::remove_file(marker).unwrap();
            println!("frame=1");
            fs::write(stage, b"second attempt").unwrap();
            if !exe.with_extension("short").exists() { println!("frame=30"); }
            println!("progress=end");
        }
    "#).unwrap();
    tools.ffmpeg = f.0.join(if cfg!(windows) {
        "decoder.exe"
    } else {
        "decoder"
    });
    checked(
        Command::new("rustc")
            .arg(&source)
            .arg("-o")
            .arg(&tools.ffmpeg),
    );
    for short in [false, true] {
        if short {
            fs::write(tools.ffmpeg.with_extension("short"), b"").unwrap();
        }
        let dest = f.0.join(format!("retry-{short}.mp4"));
        let h = timeline::start_export_with_settings(
            plan.clone(),
            tools.clone(),
            dest.clone(),
            settings(C::Mp4, V::H264, B::Nvenc, Q::High),
        )
        .unwrap();
        let event = terminal(&h);
        if short {
            assert!(
                matches!(event, ExportEvent::Failed(ref e) if e.contains("frames")),
                "{event:?}"
            );
            assert!(!dest.exists());
        } else {
            assert_eq!(event, ExportEvent::Completed(dest.clone()));
            assert_eq!(fs::read(dest).unwrap(), b"second attempt");
        }
        f.clean();
    }
}

#[test]
fn explicit_unavailable_hardware_is_one_failed_attempt_without_cpu_fallback() {
    let f = Fixture::new();
    let source = f.0.join("fake.rs");
    fs::write(&source,r#"fn main() { use std::io::Write; let exe=std::env::current_exe().unwrap(); let mut f=std::fs::OpenOptions::new().create(true).append(true).open(exe.with_extension("attempts")).unwrap(); writeln!(f,"{:?}",std::env::args_os().collect::<Vec<_>>()).unwrap(); eprintln!("mock selected encoder runtime unavailable"); std::process::exit(1); }"#).unwrap();
    let exe = f.0.join(if cfg!(windows) { "fake.exe" } else { "fake" });
    checked(Command::new("rustc").arg(&source).arg("-o").arg(&exe));
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    fs::write(f.0.join("mock-source.mkv"), b"mock input").unwrap();
    let id = AssetId::new("mock").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "mock-source.mkv".into(),
            duration: Frame(2),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 64,
                height: 48,
                frame_rate: Rate::new(30, 1).unwrap(),
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "mock-clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(2),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(2)),
    });
    let plan = timeline::compile(&p, &f.0).unwrap();
    let tools = Toolchain {
        ffmpeg: exe.clone(),
        ffprobe: "unused".into(),
    };
    for (i, (codec, backend)) in [
        (V::H264, B::Nvenc),
        (V::Hevc, B::Nvenc),
        (V::H264, B::Qsv),
        (V::Hevc, B::Qsv),
        (V::H264, B::Amf),
        (V::Hevc, B::Amf),
    ]
    .into_iter()
    .enumerate()
    {
        let s = settings(C::Mp4, codec, backend, Q::High);
        let encoder = s.encoder_name();
        let dest = f.0.join(format!("failed-{i}.mp4"));
        let h = timeline::start_export_with_settings(plan.clone(), tools.clone(), dest.clone(), s)
            .unwrap();
        let event = terminal(&h);
        assert!(
            matches!(event,ExportEvent::Failed(ref m) if m.contains(encoder) && m.contains("mock selected encoder runtime unavailable")),
            "{event:?}"
        );
        assert!(!dest.exists());
        f.clean();
        let attempts = fs::read_to_string(exe.with_extension("attempts")).unwrap();
        assert_eq!(attempts.lines().count(), i + 1);
        assert!(!attempts.contains("libx264") && !attempts.contains("libx265"));
    }
}
