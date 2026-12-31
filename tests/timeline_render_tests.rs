use shotcut::{
    domain::{AssetId, Frame, Rate, VideoInfo},
    media::{CancelToken, Toolchain},
    render::timeline::{self, ExportOptions, ExportPreset},
    timeline::{Asset, Clip, Effects, Project, SourceFrame},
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
                "timeline-render-{}-{}",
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
fn project(name: &str) -> Project {
    let mut p = Project::default();
    p.profile.width = 64;
    p.profile.height = 48;
    let id = AssetId::new("source").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: name.into(),
            duration: Frame(30),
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
        id: "clip-1".into(),
        asset_id: id,
        start: Frame(5),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(10),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(10)),
    });
    p
}
#[test]
fn frozen_api_and_dynamic_grid_are_available() {
    let f = Fixture::new();
    std::fs::write(f.0.join("source.mkv"), b"placeholder").unwrap();
    let p = project("source.mkv");
    let plan = timeline::compile(&p, &f.0).unwrap();
    assert_eq!(plan.project(), &p);
    assert_eq!(plan.total_frames(), 15);
    assert_eq!(plan.inputs().len(), 1);
    assert!(plan.filtergraph().contains("[vout]"));
    assert!(plan.filtergraph().contains("[aout]"));
    assert!(plan.filtergraph().contains("normalize=0"));
    assert_eq!(ExportOptions::default().preset, ExportPreset::H264Mp4);
    let tools = Toolchain {
        ffmpeg: "ffmpeg.exe".into(),
        ffprobe: "ffprobe.exe".into(),
    };
    assert!(plan.video_job(&tools, Frame(0)).is_ok());
    assert!(plan.audio_job(&tools, Frame(0)).is_ok());
    assert!(plan.video_job(&tools, Frame(15)).is_err());
    assert!(
        timeline::preview(&plan, &tools, Frame(0), &{
            let c = CancelToken::default();
            c.cancel();
            c
        })
        .is_err()
    );
}
fn tools() -> Toolchain {
    Toolchain::discover().expect("FFmpeg and ffprobe are required for timeline integration tests")
}
fn encode(f: &Fixture, name: &str, color: &str, audio: bool) {
    let tools = tools();
    let mut cmd = std::process::Command::new(&tools.ffmpeg);
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        &format!("color=c={color}:s=64x48:r=30:d=1"),
    ]);
    if audio {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=1",
        ]);
    }
    cmd.args(["-c:v", "ffv1", "-pix_fmt", "bgra"]);
    if audio {
        cmd.args(["-c:a", "pcm_f32le"]);
    }
    let out = cmd.arg(f.0.join(name)).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn pixel(p: &Project, f: &Fixture, frame: i64, x: usize, y: usize) -> [u8; 4] {
    let plan = timeline::compile(p, &f.0).unwrap();
    let image = timeline::preview(&plan, &tools(), Frame(frame), &CancelToken::default()).unwrap();
    image.rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4]
        .try_into()
        .unwrap()
}
fn pcm(p: &Project, f: &Fixture) -> Vec<f32> {
    let plan = timeline::compile(p, &f.0).unwrap();
    let job = plan.audio_job(&tools(), Frame(0)).unwrap();
    let out = shotcut::media::run(&job, &CancelToken::default()).unwrap();
    out.stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| f32::from_le_bytes(*v))
        .collect()
}
fn rms(p: &[f32]) -> f32 {
    (p.iter().map(|x| x * x).sum::<f32>() / p.len() as f32).sqrt()
}
fn red_av_project(f: &Fixture) -> Project {
    encode(f, "red.mkv", "red", true);
    let mut p = project("red.mkv");
    let asset = p.assets.get_mut(&AssetId::new("source").unwrap()).unwrap();
    asset.audio = Some(shotcut::domain::AudioInfo {
        stream_index: 1,
        codec: "pcm_f32le".into(),
        sample_rate: 48000,
        channels: 1,
        time_base: Rate::new(1, 1000).unwrap(),
        start_pts: 0,
    });
    p
}

#[test]
fn detach_audio_preserves_pcm_once_and_muting_detached_track_keeps_video() {
    use shotcut::timeline::{Edit, apply};
    let f = Fixture::new();
    let p = red_av_project(&f);
    let original = pcm(&p, &f);
    assert_eq!(original.len(), 15 * 1600 * 2);
    assert!(rms(&original[5 * 1600 * 2..]) > 0.04);

    let detached = apply(
        &p,
        Edit::DetachAudio {
            clip: "clip-1".into(),
            track_id: "detached-track".into(),
            audio_id: "detached-audio".into(),
        },
    )
    .unwrap();
    assert!(
        pcm(&detached, &f) == original,
        "detaching must not double or shift the signal"
    );

    let muted = apply(
        &detached,
        Edit::SetTrackFlags {
            track: "detached-track".into(),
            muted: true,
            hidden: false,
            locked: false,
        },
    )
    .unwrap();
    let silence = pcm(&muted, &f);
    assert_eq!(silence.len(), original.len());
    assert!(silence.iter().all(|&sample| sample == 0.0));
    assert!(pixel(&muted, &f, 9, 32, 24)[0] > 245);
}

#[test]
fn audio_drop_keeps_the_picture_and_plays_only_the_relocated_signal() {
    use shotcut::timeline::{Edit, apply};
    let f = Fixture::new();
    let p = red_av_project(&f);
    let original = pcm(&p, &f);
    let dropped = apply(
        &p,
        Edit::DetachAudioToTrack {
            track: "track-1".into(),
            clips: vec![("clip-1".into(), "audio".into())],
            destination: "track-2".into(),
            start: Frame(0),
        },
    )
    .unwrap();
    let samples = pcm(&dropped, &f);
    let frame = 1600 * 2;
    assert_eq!(&samples[..10 * frame], &original[5 * frame..]);
    assert!(samples[10 * frame..].iter().all(|&v| v == 0.0));
    assert!(pixel(&dropped, &f, 2, 32, 24)[0] < 10);
    assert!(pixel(&dropped, &f, 12, 32, 24)[0] > 245);
}

#[test]
fn crossfade_respects_clip_audio_mute_even_when_effects_are_disabled() {
    use shotcut::timeline::{Edit, Transition, TransitionKind, apply};
    let f = Fixture::new();
    let mut p = red_av_project(&f);
    let mut right = p.tracks[0].clips[0].clone();
    right.id = "clip-2".into();
    right.start = right.end().unwrap();
    p.tracks[0].clips.push(right);
    p.tracks[0].clips[0].effects.enabled = false;
    p.tracks[0].clips[0].effects.audio_muted = true;
    let mut p = apply(
        &p,
        Edit::AddTransition {
            transition: Transition {
                id: "fade".into(),
                left_clip: "clip-1".into(),
                right_clip: "clip-2".into(),
                duration: Frame(4),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    // The left clip spans [5, 15), the right [11, 21).
    let mixed = pcm(&p, &f);
    assert!(mixed[..11 * 1600 * 2].iter().all(|&sample| sample == 0.0));
    let fade_rms = rms(&mixed[11 * 1600 * 2..15 * 1600 * 2]);
    let full_rms = rms(&mixed[15 * 1600 * 2..]);
    assert!(full_rms > 0.04);
    // A linear fade-in on the only audible side has RMS gain 1/sqrt(3).
    assert!((0.55..0.60).contains(&(fade_rms / full_rms)));

    p.tracks[0].clips[1].effects.audio_muted = true;
    let silence = pcm(&p, &f);
    assert_eq!(silence.len(), 21 * 1600 * 2);
    assert!(silence.iter().all(|&sample| sample == 0.0));
    assert!(pixel(&p, &f, 13, 32, 24)[0] > 245);
}

#[test]
fn decoded_layers_preserve_gaps_alpha_half_open_ends_and_flags() {
    let f = Fixture::new();
    let mut p = red_av_project(&f);
    encode(&f, "blue.mkv", "blue", false);
    let blue = AssetId::new("blue").unwrap();
    let mut asset = p.assets[&AssetId::new("source").unwrap()].clone();
    asset.path = "blue.mkv".into();
    asset.audio = None;
    p.assets.insert(blue.clone(), asset);
    let mut upper = p.tracks[0].clone();
    upper.id = "upper".into();
    upper.clips[0].id = "upper-clip".into();
    upper.clips[0].asset_id = blue;
    upper.clips[0].start = Frame(8);
    upper.clips[0].out_frame = SourceFrame::integer(3);
    upper.clips[0].effects = Effects::neutral(Frame(3));
    upper.clips[0].effects.opacity.value = 500_000;
    p.tracks.push(upper);
    let black = pixel(&p, &f, 0, 32, 24);
    assert!(black[0] < 3 && black[2] < 3, "{black:?}");
    let red = pixel(&p, &f, 5, 32, 24);
    assert!(red[0] > 245 && red[2] < 5, "{red:?}");
    let blend = pixel(&p, &f, 9, 32, 24);
    assert!(
        (115..140).contains(&blend[0]) && (115..140).contains(&blend[2]),
        "{blend:?}"
    );
    let after = pixel(&p, &f, 11, 32, 24);
    assert!(after[0] > 245 && after[2] < 5, "ghost {after:?}");
    let sound = pcm(&p, &f);
    assert_eq!(sound.len(), 15 * 1600 * 2);
    assert!(rms(&sound[..5 * 1600 * 2]) < 0.000001);
    assert!(rms(&sound[6 * 1600 * 2..7 * 1600 * 2]) > 0.04);
    p.tracks[0].muted = true;
    p.tracks[2].hidden = true;
    assert!(rms(&pcm(&p, &f)) < 0.000001);
    assert!(pixel(&p, &f, 9, 32, 24)[0] > 245);
    p.tracks[0].hidden = true;
    assert!(pixel(&p, &f, 9, 32, 24)[0] < 3);
}
#[test]
fn decoded_opacity_position_color_keys_and_split_clock() {
    use shotcut::timeline::{Interpolation, Keyframe};
    let f = Fixture::new();
    encode(&f, "red.mkv", "red", false);
    let mut p = project("red.mkv");
    p.tracks[0].clips[0].start = Frame(0);
    let e = &mut p.tracks[0].clips[0].effects;
    e.opacity.keys = vec![
        Keyframe {
            at: Frame(0),
            value: 0,
            interpolation: Interpolation::Linear,
        },
        Keyframe {
            at: Frame(8),
            value: 1_000_000,
            interpolation: Interpolation::Hold,
        },
    ];
    assert!(pixel(&p, &f, 0, 32, 24)[0] < 3);
    let mid = pixel(&p, &f, 4, 32, 24);
    assert!((115..140).contains(&mid[0]), "{mid:?}");
    assert!(pixel(&p, &f, 8, 32, 24)[0] > 245);
    p.tracks[0].clips[0].effects.offset = Frame(4);
    assert!((115..140).contains(&pixel(&p, &f, 0, 32, 24)[0]));
    let e = &mut p.tracks[0].clips[0].effects;
    *e = Effects::neutral(Frame(10));
    e.scale.value = 500_000;
    e.x.keys = vec![
        Keyframe {
            at: Frame(0),
            value: -16,
            interpolation: Interpolation::Hold,
        },
        Keyframe {
            at: Frame(5),
            value: 16,
            interpolation: Interpolation::Hold,
        },
    ];
    assert!(pixel(&p, &f, 0, 4, 24)[0] > 245);
    assert!(pixel(&p, &f, 0, 60, 24)[0] < 3);
    assert!(pixel(&p, &f, 5, 60, 24)[0] > 245);
    let e = &mut p.tracks[0].clips[0].effects;
    *e = Effects::neutral(Frame(10));
    e.brightness.keys = vec![
        Keyframe {
            at: Frame(0),
            value: 0,
            interpolation: Interpolation::Hold,
        },
        Keyframe {
            at: Frame(5),
            value: -1_000_000,
            interpolation: Interpolation::Hold,
        },
    ];
    assert!(pixel(&p, &f, 0, 32, 24)[0] > 240);
    let dark = pixel(&p, &f, 5, 32, 24);
    assert!(dark[0] < 3, "dark {dark:?}");
}
#[test]
fn audio_only_ntsc_uses_exact_samples_and_unnormalized_mix() {
    let f = Fixture::new();
    let tools = tools();
    let out = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=1",
            "-c:a",
            "pcm_f32le",
        ])
        .arg(f.0.join("sound.wav"))
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut p = project("sound.wav");
    p.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    let asset = p.assets.get_mut(&AssetId::new("source").unwrap()).unwrap();
    asset.video = None;
    asset.audio = Some(shotcut::domain::AudioInfo {
        stream_index: 0,
        codec: "pcm_f32le".into(),
        sample_rate: 48000,
        channels: 1,
        time_base: Rate::new(1, 48000).unwrap(),
        start_pts: 0,
    });
    p.tracks[0].clips[0].start = Frame(0);
    let single = pcm(&p, &f);
    assert_eq!(single.len(), 16016 * 2);
    assert!(pixel(&p, &f, 5, 32, 24)[0] < 3);
    let mut second = p.tracks[0].clone();
    second.id = "double".into();
    second.clips[0].id = "double".into();
    p.tracks.push(second);
    let double = pcm(&p, &f);
    let ratio = rms(&double) / rms(&single);
    assert!((1.99..2.01).contains(&ratio), "ratio {ratio}");
    p.tracks[0].muted = true;
    p.tracks[2].clips[0].effects.volume.value = -6000;
    let gain = pcm(&p, &f);
    assert!((0.49..0.52).contains(&(rms(&gain) / rms(&single))));
}
#[test]
fn source_grid_speed_stills_and_finite_last_frame_padding() {
    let f = Fixture::new();
    let t = tools();
    let out = std::process::Command::new(&t.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=64x48:r=30:d=0.5",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=64x48:r=30:d=0.5",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-c:v",
            "ffv1",
        ])
        .arg(f.0.join("cut.mkv"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut p = project("cut.mkv");
    p.tracks[0].clips[0].start = Frame(0);
    p.tracks[0].clips[0].out_frame = SourceFrame::integer(30);
    p.tracks[0].clips[0].speed = Rate::new(2, 1).unwrap();
    p.tracks[0].clips[0].effects = Effects::neutral(Frame(15));
    assert!(pixel(&p, &f, 3, 32, 24)[0] > 245);
    assert!(pixel(&p, &f, 10, 32, 24)[2] > 245);
    let mut slow = p.clone();
    slow.tracks[0].clips[0].speed = Rate::new(1, 2).unwrap();
    slow.tracks[0].clips[0].effects = Effects::neutral(Frame(60));
    assert!(pixel(&slow, &f, 20, 32, 24)[0] > 245);
    assert!(pixel(&slow, &f, 40, 32, 24)[2] > 245);
    let image = f.0.join("still.png");
    let out = std::process::Command::new(&t.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=green:s=64x48",
            "-frames:v",
            "1",
        ])
        .arg(&image)
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut still = project("still.png");
    still
        .assets
        .get_mut(&AssetId::new("source").unwrap())
        .unwrap()
        .still_image = true;
    assert!(pixel(&still, &f, 14, 32, 24)[1] > 110);
    let asset = still
        .assets
        .get_mut(&AssetId::new("source").unwrap())
        .unwrap();
    asset.still_image = false;
    still.tracks[0].clips[0].in_frame = SourceFrame::integer(9);
    still.tracks[0].clips[0].out_frame = SourceFrame::integer(10);
    still.tracks[0].clips[0].effects = Effects::neutral(Frame(1));
    assert!(pixel(&still, &f, 5, 32, 24)[1] > 110);
}
#[test]
fn decoded_static_filters_geometry_fades_and_scale_rotation_keys() {
    use shotcut::timeline::{Interpolation, Keyframe};
    let f = Fixture::new();
    encode(&f, "red.mkv", "red", true);
    let mut p = project("red.mkv");
    p.tracks[0].clips[0].start = Frame(0);
    for (name, change) in [
        ("grayscale", 0),
        ("sepia", 1),
        ("blur", 2),
        ("sharpen", 3),
        ("crop", 4),
        ("rotate", 5),
        ("scale_keys", 6),
        ("rotation_keys", 7),
        ("contrast_keys", 8),
        ("saturation_keys", 9),
    ] {
        let e = &mut p.tracks[0].clips[0].effects;
        *e = Effects::neutral(Frame(10));
        match change {
            0 => e.grayscale = true,
            1 => e.sepia = true,
            2 => e.blur = 3,
            3 => e.sharpen = 1500,
            4 => {
                e.crop.left = 16;
                e.crop.right = 16;
            }
            5 => e.rotation.value = 90000,
            6 => {
                e.scale.keys = vec![
                    Keyframe {
                        at: Frame(0),
                        value: 500_000,
                        interpolation: Interpolation::Linear,
                    },
                    Keyframe {
                        at: Frame(8),
                        value: 1_000_000,
                        interpolation: Interpolation::Hold,
                    },
                ]
            }
            7 => {
                e.rotation.keys = vec![
                    Keyframe {
                        at: Frame(0),
                        value: 0,
                        interpolation: Interpolation::Linear,
                    },
                    Keyframe {
                        at: Frame(8),
                        value: 90000,
                        interpolation: Interpolation::Hold,
                    },
                ]
            }
            8 => {
                e.contrast.keys = vec![
                    Keyframe {
                        at: Frame(0),
                        value: 1_000_000,
                        interpolation: Interpolation::Hold,
                    },
                    Keyframe {
                        at: Frame(5),
                        value: 0,
                        interpolation: Interpolation::Hold,
                    },
                ]
            }
            _ => {
                e.saturation.keys = vec![
                    Keyframe {
                        at: Frame(0),
                        value: 1_000_000,
                        interpolation: Interpolation::Hold,
                    },
                    Keyframe {
                        at: Frame(5),
                        value: 0,
                        interpolation: Interpolation::Hold,
                    },
                ]
            }
        }
        let at = pixel(&p, &f, 5, 32, 24);
        if [0, 9].contains(&change) {
            assert!(
                (i16::from(at[0]) - i16::from(at[1])).abs() < 3,
                "{name}: {at:?}"
            );
        } else if change == 1 {
            assert!(
                at[0] > at[1] && at[1] > at[2] && at[2] > 5,
                "{name}: {at:?}"
            );
        } else if change == 8 {
            assert!(
                (120..135).contains(&at[0]) && (120..135).contains(&at[1]),
                "{name}: {at:?}"
            );
        } else {
            assert!(at[0] > 240, "{name}: {at:?}");
        }
        if change == 4 || change == 5 {
            assert!(
                pixel(&p, &f, 5, 0, 24)[0] < 5,
                "{name} should have a black border"
            );
        }
        if change == 6 {
            assert!(pixel(&p, &f, 0, 0, 0)[0] < 5);
            assert!(pixel(&p, &f, 8, 0, 0)[0] > 240);
        }
    }
    let e = &mut p.tracks[0].clips[0].effects;
    *e = Effects::neutral(Frame(10));
    e.fade_in = Frame(4);
    e.fade_out = Frame(4);
    assert!(pixel(&p, &f, 0, 32, 24)[0] < 3);
    assert!((115..140).contains(&pixel(&p, &f, 2, 32, 24)[0]));
    assert!(pixel(&p, &f, 5, 32, 24)[0] > 240);
    assert!((115..140).contains(&pixel(&p, &f, 8, 32, 24)[0]));
}

#[test]
fn audio_automation_speed_av_offset_and_seek_jobs_are_real() {
    use shotcut::timeline::{Interpolation, Keyframe};
    let f = Fixture::new();
    let mut p = red_av_project(&f);
    p.tracks[0].clips[0].start = Frame(0);
    p.tracks[0].clips[0].out_frame = SourceFrame::integer(30);
    p.tracks[0].clips[0].effects = Effects::neutral(Frame(30));
    let original = pcm(&p, &f);
    let base = rms(&original[4800 * 2..9600 * 2]);
    let e = &mut p.tracks[0].clips[0].effects;
    e.volume.keys = vec![
        Keyframe {
            at: Frame(0),
            value: -96000,
            interpolation: Interpolation::Hold,
        },
        Keyframe {
            at: Frame(15),
            value: 0,
            interpolation: Interpolation::Hold,
        },
    ];
    let keyed = pcm(&p, &f);
    assert!(rms(&keyed[..12000 * 2]) < 0.00001);
    assert!((0.99..1.01).contains(&(rms(&keyed[30000 * 2..36000 * 2]) / base)));
    p.tracks[0].clips[0].effects = Effects::neutral(Frame(30));
    p.tracks[0].clips[0].effects.fade_in = Frame(15);
    let fade = pcm(&p, &f);
    assert!(rms(&fade[..1600 * 2]) < base / 10.0);
    assert!(rms(&fade[24000 * 2..30000 * 2]) > base * 0.99);
    p.tracks[0].clips[0].effects = Effects::neutral(Frame(30));
    p.assets
        .get_mut(&AssetId::new("source").unwrap())
        .unwrap()
        .audio
        .as_mut()
        .unwrap()
        .start_pts = 250;
    let offset = pcm(&p, &f);
    assert!(rms(&offset[..12000 * 2]) < 0.000001);
    assert!(rms(&offset[13000 * 2..18000 * 2]) > 0.04);
    p.assets
        .get_mut(&AssetId::new("source").unwrap())
        .unwrap()
        .audio
        .as_mut()
        .unwrap()
        .start_pts = 0;
    p.tracks[0].clips[0].speed = Rate::new(2, 1).unwrap();
    let sped = pcm(&p, &f);
    assert_eq!(sped.len(), 24000 * 2);
    let crossings = sped[2000 * 2..20000 * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| s[0])
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    assert!(
        (365..385).contains(&crossings),
        "pitch changed: {crossings}"
    );
    let plan = timeline::compile(&p, &f.0).unwrap();
    let out = shotcut::media::run(
        &plan.audio_job(&tools(), Frame(5)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(out.stdout.len(), 10 * 1600 * 2 * 4);
    let out = shotcut::media::run(
        &plan.video_job(&tools(), Frame(5)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(out.stdout.len(), 10 * 64 * 48 * 4);
}

fn decoded_video(plan: &timeline::TimelineRenderPlan, tools: &Toolchain, at: Frame) -> Vec<u8> {
    shotcut::media::run(&plan.video_job(tools, at).unwrap(), &CancelToken::default())
        .unwrap()
        .stdout
}

fn moving_split_fixture() -> (Fixture, Toolchain) {
    let f = Fixture::new();
    let tools = tools();
    let output = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x48:rate=30:duration=1",
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "bgr0",
        ])
        .arg(f.0.join("moving.mkv"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (f, tools)
}

fn assert_moving_fractional_split_preserves_picture(speed: Rate) {
    use shotcut::timeline::{Edit, apply};
    let (f, tools) = moving_split_fixture();
    let mut whole = project("moving.mkv");
    let clip = &mut whole.tracks[0].clips[0];
    clip.start = Frame(0);
    clip.out_frame = SourceFrame::integer(12);
    clip.speed = speed;
    clip.effects = Effects::neutral(clip.duration().unwrap());
    let split = apply(
        &whole,
        Edit::Split {
            clip: "clip-1".into(),
            at: Frame(1),
            right_id: "right".into(),
        },
    )
    .unwrap();
    assert_eq!(
        split.tracks[0].clips[1].in_frame,
        SourceFrame::new(i64::from(speed.num), speed.den).unwrap()
    );
    let whole_plan = timeline::compile(&whole, &f.0).unwrap();
    let split_plan = timeline::compile(&split, &f.0).unwrap();
    let expected = decoded_video(&whole_plan, &tools, Frame(0));
    let actual = decoded_video(&split_plan, &tools, Frame(0));
    let mut source = whole.clone();
    source.tracks[0].clips[0].speed = Rate::new(1, 1).unwrap();
    let source = decoded_video(&timeline::compile(&source, &f.0).unwrap(), &tools, Frame(0));
    let frame_bytes = 64 * 48 * 4;
    for (index, frame) in expected.chunks_exact(frame_bytes).enumerate() {
        let source_frame = index * speed.num as usize / speed.den as usize;
        assert_eq!(
            frame,
            &source[source_frame * frame_bytes..(source_frame + 1) * frame_bytes],
            "zero-order hold policy failed at {index}"
        );
    }
    assert_eq!(
        expected.len(),
        whole_plan.total_frames() as usize * frame_bytes
    );
    assert_eq!(actual.len(), expected.len());
    let expected_frames: Vec<_> = expected.chunks_exact(frame_bytes).collect();
    let actual_frames: Vec<_> = actual.chunks_exact(frame_bytes).collect();
    assert!(
        expected_frames.windows(2).any(|p| p[0] != p[1]),
        "fixture must move"
    );
    let mismatches: Vec<_> = expected_frames
        .iter()
        .zip(&actual_frames)
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i))
        .collect();
    assert!(
        mismatches.is_empty(),
        "speed {}/{} split at output frame 1 changed frames {mismatches:?}; shared graph: {}",
        speed.num,
        speed.den,
        split_plan.filtergraph()
    );
    let at = Frame(2);
    assert_eq!(
        decoded_video(&split_plan, &tools, at),
        expected[2 * frame_bytes..]
    );
    let preview = timeline::preview(&split_plan, &tools, at, &CancelToken::default()).unwrap();
    assert_eq!(preview.rgba, expected[2 * frame_bytes..3 * frame_bytes]);
}

#[test]
fn moving_fractional_start_repeated_splits_and_ntsc_preserve_phase() {
    use shotcut::timeline::{Edit, apply};
    let (f, tools) = moving_split_fixture();
    for rate in [Rate::new(30, 1).unwrap(), Rate::new(30000, 1001).unwrap()] {
        for speed in [
            Rate::new(1, 2).unwrap(),
            Rate::new(3, 2).unwrap(),
            Rate::new(2, 3).unwrap(),
        ] {
            let mut whole = project("moving.mkv");
            whole.profile.frame_rate = rate;
            let clip = &mut whole.tracks[0].clips[0];
            clip.start = Frame(3);
            clip.in_frame = SourceFrame::new(7, 3).unwrap();
            clip.out_frame = SourceFrame::new(73, 3).unwrap();
            clip.speed = speed;
            clip.effects = Effects::neutral(clip.duration().unwrap());
            let once = apply(
                &whole,
                Edit::Split {
                    clip: "clip-1".into(),
                    at: Frame(4),
                    right_id: "right".into(),
                },
            )
            .unwrap();
            let split = apply(
                &once,
                Edit::Split {
                    clip: "right".into(),
                    at: Frame(7),
                    right_id: "right-2".into(),
                },
            )
            .unwrap();
            let whole_plan = timeline::compile(&whole, &f.0).unwrap();
            let split_plan = timeline::compile(&split, &f.0).unwrap();
            let expected = decoded_video(&whole_plan, &tools, Frame(0));
            let actual = decoded_video(&split_plan, &tools, Frame(0));
            let frame_bytes = 64 * 48 * 4;
            let mismatches: Vec<_> = expected
                .chunks_exact(frame_bytes)
                .zip(actual.chunks_exact(frame_bytes))
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i))
                .collect();
            assert_eq!(expected.len(), actual.len());
            assert!(
                mismatches.is_empty(),
                "rate {rate:?} speed {speed:?} differs at {mismatches:?}"
            );
        }
    }
}

#[test]
fn moving_near_integer_rational_phase_uses_exact_boundary_comparisons() {
    let (f, tools) = moving_split_fixture();
    let mut source = project("moving.mkv");
    source.tracks[0].clips[0].start = Frame(0);
    source.tracks[0].clips[0].out_frame = SourceFrame::integer(12);
    let reference = decoded_video(&timeline::compile(&source, &f.0).unwrap(), &tools, Frame(0));
    let mut rational = source.clone();
    let clip = &mut rational.tracks[0].clips[0];
    clip.in_frame = SourceFrame::new(1, u32::MAX).unwrap();
    clip.speed = Rate::new(u32::MAX - 2, u32::MAX - 1).unwrap();
    let output = decoded_video(
        &timeline::compile(&rational, &f.0).unwrap(),
        &tools,
        Frame(0),
    );
    let bytes = 64 * 48 * 4;
    for (index, frame) in output.chunks_exact(bytes).enumerate() {
        let numerator = i128::from(u32::MAX - 1)
            + index as i128 * i128::from(u32::MAX - 2) * i128::from(u32::MAX);
        let denominator = i128::from(u32::MAX) * i128::from(u32::MAX - 1);
        let source_frame = (numerator / denominator) as usize;
        let expected = &reference[source_frame * bytes..(source_frame + 1) * bytes];
        let actual_source = reference
            .chunks_exact(bytes)
            .position(|candidate| candidate == frame);
        assert!(
            frame == expected,
            "exact rational source phase failed at output {index}: expected source {source_frame}, decoded source {actual_source:?}"
        );
    }
}

#[test]
fn moving_half_speed_split_at_one_preserves_fractional_source_phase() {
    assert_moving_fractional_split_preserves_picture(Rate::new(1, 2).unwrap());
}

#[test]
fn moving_three_halves_speed_split_at_one_preserves_fractional_source_phase() {
    assert_moving_fractional_split_preserves_picture(Rate::new(3, 2).unwrap());
}

#[test]
fn unsupported_combinations_fail_at_compile() {
    use shotcut::timeline::{Interpolation, Keyframe};
    let f = Fixture::new();
    std::fs::write(f.0.join("a"), b"fixture").unwrap();
    let mut p = project("a");
    let e = &mut p.tracks[0].clips[0].effects;
    e.scale.keys.push(Keyframe {
        at: Frame(0),
        value: 500_000,
        interpolation: Interpolation::Linear,
    });
    e.rotation.value = 45000;
    assert!(timeline::compile(&p, &f.0).is_err());
}
#[test]
fn rejects_empty_and_unsafe_paths_before_spawning() {
    let f = Fixture::new();
    assert!(timeline::compile(&Project::default(), &f.0).is_err());
    for path in [
        "../escape.mkv",
        "https://example.com/video.mp4",
        "C:\\source.mkv",
        "\\\\server\\share\\a.mkv",
        "source.mkv:stream",
    ] {
        assert!(timeline::compile(&project(path), &f.0).is_err(), "{path}");
    }
}
