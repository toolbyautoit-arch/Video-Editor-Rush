//! Cross-feature public-API checks. Native FFmpeg/ffprobe are required (no skip path).
use shotcut::{
    analysis::{
        AudioSource, extract_waveform,
        scopes::{FrameStamp, RgbaSample, scopes},
    },
    document_io,
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{ExportEvent, PreviewFrame, timeline as renderer},
    studio::{Selection, Studio},
    subtitle_io::{self, SubtitleFormat},
    timeline::{
        self, AssetId, Clip, Edit, Effects, Frame, Project, Rate, SourceFrame, SubtitleCue,
        SubtitleTrack, TextAnchor, TextStyle, Track, TrackKind, Transition, TransitionKind,
    },
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const WIDTH: usize = 160;
const HEIGHT: usize = 90;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 4;
const WAIT: Duration = Duration::from_secs(45);
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "parity-integration-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir(&directory).expect("create unique owned fixture");
        Self(directory)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Handles/Studio are declared after the guard and drop before it. Detached
        // cancelled workers may briefly hold Windows handles after their owner drops.
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("owned fixture cleanup failed: {}", self.0.display());
    }
}
fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}
fn invoke(executable: &Path, arguments: Vec<OsString>) -> Vec<u8> {
    media::run(
        &JobSpec {
            executable: executable.into(),
            args: arguments,
        },
        &CancelToken::default(),
    )
    .expect("real native media process succeeds")
    .stdout
}
fn id(value: &str) -> AssetId {
    AssetId::new(value).unwrap()
}
fn clip(name: &str, start: i64, duration: i64) -> Clip {
    Clip {
        id: name.into(),
        asset_id: id(name),
        start: Frame(start),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(duration),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(duration)),
    }
}
fn cut_scene(fixture: &Fixture, tools: &Toolchain) -> Project {
    let mut project = Project::default();
    project.profile.width = WIDTH as u32;
    project.profile.height = HEIGHT as u32;
    project.profile.frame_rate = Rate::new(30, 1).unwrap();
    for (name, color, amplitude) in [
        ("red", "red", 0.25),
        ("blue", "blue", 0.75),
        ("green", "lime", 0.0),
    ] {
        let mut command = args(&["-v", "error", "-nostdin", "-n", "-f", "lavfi", "-i"]);
        command.push(format!("color=c={color}:s=160x90:r=30:d=2").into());
        command.extend(args(&["-f", "lavfi", "-i"]));
        command.push(
            format!(
                "aevalsrc={amplitude}*sin(2*PI*480*t)|{}*sin(2*PI*480*t):s=48000:d=2",
                -amplitude / 2.0
            )
            .into(),
        );
        command.extend(args(&[
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "bgra",
            "-c:a",
            "pcm_f32le",
        ]));
        let filename = format!("{name}.mkv");
        command.push(fixture.path(&filename).into_os_string());
        invoke(&tools.ffmpeg, command);
        let mut asset =
            media::probe_asset(&fixture.path(&filename), tools, &CancelToken::default()).unwrap();
        assert_eq!(
            asset.duration_at(project.profile.frame_rate).unwrap(),
            Frame(60)
        );
        assert_eq!(asset.audio.as_ref().unwrap().channels, 2);
        asset.path = filename.into();
        project.assets.insert(id(name), asset);
    }
    project.tracks[0].clips = vec![clip("green", 0, 51)];
    project.tracks.push(Track {
        id: "upper".into(),
        name: "Red to blue".into(),
        kind: TrackKind::Video,
        muted: false,
        hidden: false,
        locked: false,
        clips: vec![clip("red", 0, 31), clip("blue", 31, 31)],
    });
    timeline::validate(&project).unwrap();
    project
}
fn caption() -> SubtitleCue {
    SubtitleCue {
        id: "caption".into(),
        start: Frame(24),
        end: Frame(27),
        text: "Parity café".into(),
        style: TextStyle {
            font_size: 20,
            outline_width: 0,
            anchor: TextAnchor::TopCenter,
            margin: 4,
            ..TextStyle::default()
        },
    }
}
fn composed_scene(mut project: Project) -> Project {
    project = timeline::apply(
        &project,
        Edit::AddTransition {
            transition: Transition {
                id: "red-blue".into(),
                left_clip: "red".into(),
                right_clip: "blue".into(),
                duration: Frame(11),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    project = timeline::apply(
        &project,
        Edit::AddSubtitleTrack {
            index: 0,
            track: SubtitleTrack::new("captions", "Captions"),
        },
    )
    .unwrap();
    timeline::apply(
        &project,
        Edit::AddSubtitle {
            track: "captions".into(),
            cue: caption(),
        },
    )
    .unwrap()
}
fn sources(fixture: &Fixture) -> Vec<(PathBuf, Vec<u8>)> {
    ["red.mkv", "blue.mkv", "green.mkv"]
        .into_iter()
        .map(|name| {
            let path = fixture.path(name);
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}
fn assert_sources_unchanged(before: &[(PathBuf, Vec<u8>)]) {
    for (path, bytes) in before {
        assert_eq!(
            &fs::read(path).unwrap(),
            bytes,
            "source changed: {}",
            path.display()
        );
    }
}
fn pixel(frame: &PreviewFrame, x: usize, y: usize) -> [u8; 4] {
    frame.rgba[(y * WIDTH + x) * 4..(y * WIDTH + x + 1) * 4]
        .try_into()
        .unwrap()
}
fn assert_rgb(actual: [u8; 4], expected: [u8; 3], tolerance: i16) {
    for channel in 0..3 {
        assert!(
            (i16::from(actual[channel]) - i16::from(expected[channel])).abs() <= tolerance,
            "pixel {actual:?}; expected {expected:?} ±{tolerance}"
        );
    }
    assert_eq!(actual[3], 255);
}
fn assert_scopes_match_frame(frame: &PreviewFrame, stamp: FrameStamp) {
    let sample = RgbaSample::from_frame(frame).unwrap();
    assert_eq!(sample.sampled_dimensions(), (WIDTH as u32, HEIGHT as u32));
    let data = scopes(stamp, &sample, &CancelToken::default()).unwrap();
    assert_eq!(data.stamp, stamp);
    assert_eq!(data.sampled_pixels as usize, WIDTH * HEIGHT);
    let mut expected = [[0u32; 256]; 4];
    for rgba in frame.rgba.as_chunks::<4>().0 {
        let r = u32::from(rgba[0]);
        let g = u32::from(rgba[1]);
        let b = u32::from(rgba[2]);
        let y = (2126 * r + 7152 * g + 722 * b + 5000) / 10000;
        for (channel, value) in [y, r, g, b].into_iter().enumerate() {
            expected[channel][value as usize] += 1;
        }
    }
    assert_eq!(
        data.histogram_yrgb, expected,
        "scopes must describe the rendered image, including text"
    );
    assert_eq!(data.density_yrgb.len(), 4 * 128 * 256);
    for channel in 0..4 {
        assert_eq!(
            data.density_yrgb[channel * 128 * 256..(channel + 1) * 128 * 256]
                .iter()
                .sum::<u32>(),
            (WIDTH * HEIGHT) as u32
        );
    }
}
fn pcm(bytes: &[u8]) -> Vec<f32> {
    assert!(
        bytes.len().is_multiple_of(8),
        "whole stereo f32 sample frames"
    );
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|x| f32::from_le_bytes(*x))
        .collect()
}
fn poll_until(studio: &mut Studio, purpose: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(
            !studio.status.starts_with("Error"),
            "{purpose}: {}",
            studio.status
        );
        assert!(
            Instant::now() < deadline,
            "timeout {purpose}: {}",
            studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn real_crossfade_caption_scopes_raw_playback_and_export_share_one_composition() {
    let fixture = Fixture::new();
    let tools = Toolchain::discover().expect("native FFmpeg and ffprobe required");
    let project = composed_scene(cut_scene(&fixture, &tools));
    let before = sources(&fixture);
    let window = project.transition_window("red-blue").unwrap();
    assert_eq!((window.start, window.end), (Frame(20), Frame(31)));
    assert_eq!(project.find_clip("blue").unwrap().1.start, Frame(20));
    assert_eq!(project.find_subtitle("caption").unwrap().1.end, Frame(27));
    let plan = renderer::compile(&project, &fixture.0).unwrap();
    assert_eq!(plan.total_frames(), 51);
    let raw = media::run(
        &plan.video_job(&tools, Frame(0)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout;
    assert_eq!(raw.len(), 51 * FRAME_BYTES);
    for (at, expected) in [
        (19, [254, 0, 0]),
        (20, [254, 0, 0]),
        (25, [127, 0, 127]),
        (30, [0, 0, 254]),
        (31, [0, 0, 254]),
    ] {
        let frame = renderer::preview(&plan, &tools, Frame(at), &CancelToken::default()).unwrap();
        assert_eq!(
            frame.rgba,
            raw[at as usize * FRAME_BYTES..(at as usize + 1) * FRAME_BYTES],
            "preview/raw playback frame {at}"
        );
        assert_rgb(pixel(&frame, 80, 75), expected, 4);
    }
    let suffix = media::run(
        &plan.video_job(&tools, Frame(25)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout;
    assert_eq!(
        suffix,
        raw[25 * FRAME_BYTES..],
        "seeked raw playback must be the identical suffix"
    );
    let mut no_text = project.clone();
    no_text.subtitle_tracks.clear();
    let media_only = renderer::compile(&no_text, &fixture.0).unwrap();
    for at in [23, 24, 26, 27] {
        let frame = renderer::preview(&plan, &tools, Frame(at), &CancelToken::default()).unwrap();
        let plain =
            renderer::preview(&media_only, &tools, Frame(at), &CancelToken::default()).unwrap();
        assert_eq!(
            frame.rgba,
            raw[at as usize * FRAME_BYTES..(at as usize + 1) * FRAME_BYTES]
        );
        if (24..27).contains(&at) {
            let changed = frame
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(plain.rgba.as_chunks::<4>().0.iter())
                .filter(|(a, b)| a != b)
                .count();
            assert!(
                changed > 50,
                "caption absent at {at}: only {changed} pixels differ"
            );
        } else {
            assert_eq!(
                frame.rgba, plain.rgba,
                "caption enables must be half-open at {at}"
            );
        }
    }
    let midpoint = renderer::preview(&plan, &tools, Frame(25), &CancelToken::default()).unwrap();
    assert!(
        !midpoint
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[1] > 180 && p[0] < 20 && p[2] < 20),
        "opaque red/blue crossfade leaked the green lower track"
    );
    assert_scopes_match_frame(
        &midpoint,
        FrameStamp {
            epoch: 3,
            image_revision: 25,
        },
    );
    let audio = pcm(&media::run(
        &plan.audio_job(&tools, Frame(0)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout);
    assert_eq!(audio.len(), 51 * 1600 * 2);
    for sample in [
        25,
        19 * 1600 + 25,
        20 * 1600 + 25,
        25 * 1600 + 25,
        30 * 1600 + 25,
        31 * 1600 + 25,
        50 * 1600 + 25,
    ] {
        let gain = if sample < 20 * 1600 {
            0.25
        } else if sample >= 31 * 1600 {
            0.75
        } else {
            0.25 + 0.5 * (sample - 20 * 1600) as f64 / (11 * 1600 - 1) as f64
        };
        let expected = gain * (2.0 * std::f64::consts::PI * 480.0 * sample as f64 / 48_000.0).sin();
        assert!(
            (f64::from(audio[2 * sample]) - expected).abs() < 0.00002,
            "audio crossfade sample {sample}"
        );
        assert!((f64::from(audio[2 * sample + 1]) + expected / 2.0).abs() < 0.00002);
    }
    let seek_audio = pcm(&media::run(
        &plan.audio_job(&tools, Frame(25)).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
    .stdout);
    assert_eq!(seek_audio, audio[25 * 1600 * 2..]);

    let destination = fixture.path("composition.mp4");
    let handle = renderer::start_export(
        plan.clone(),
        tools.clone(),
        destination.clone(),
        renderer::ExportOptions {
            crf: 12,
            ..Default::default()
        },
    )
    .unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        match handle
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("bounded export completion")
        {
            ExportEvent::Progress(value) => assert!((0.0..=1.0).contains(&value)),
            ExportEvent::Completed(path) => {
                assert_eq!(path, destination);
                break;
            }
            other => panic!("real export failed: {other:?}"),
        }
    }
    let mut probe = args(&[
        "-v",
        "error",
        "-count_frames",
        "-show_streams",
        "-of",
        "json",
    ]);
    probe.push(destination.as_os_str().into());
    let metadata: serde_json::Value =
        serde_json::from_slice(&invoke(&tools.ffprobe, probe)).unwrap();
    let streams = metadata["streams"].as_array().unwrap();
    let video = streams.iter().find(|x| x["codec_type"] == "video").unwrap();
    assert_eq!(video["nb_read_frames"], "51");
    assert_eq!(video["r_frame_rate"], "30/1");
    assert_eq!(
        (video["width"].as_u64(), video["height"].as_u64()),
        (Some(160), Some(90))
    );
    let audio_stream = streams.iter().find(|x| x["codec_type"] == "audio").unwrap();
    assert_eq!(audio_stream["codec_name"], "aac");
    assert_eq!(audio_stream["sample_rate"], "48000");
    assert_eq!(audio_stream["channels"], 2);
    let duration: f64 = audio_stream["duration"].as_str().unwrap().parse().unwrap();
    assert!(
        (duration - 1.7).abs() <= 1.0 / 48000.0,
        "audio duration {duration}"
    );
    let mut decode = args(&["-v", "error", "-nostdin", "-i"]);
    decode.push(destination.as_os_str().into());
    decode.extend(args(&[
        "-vf",
        "select=eq(n\\,25)",
        "-frames:v",
        "1",
        "-an",
        "-pix_fmt",
        "rgba",
        "-f",
        "rawvideo",
        "pipe:1",
    ]));
    let exported = PreviewFrame {
        width: 160,
        height: 90,
        rgba: invoke(&tools.ffmpeg, decode),
    };
    assert_eq!(exported.rgba.len(), FRAME_BYTES);
    assert_rgb(pixel(&exported, 80, 75), [127, 0, 127], 12);
    let mean_error = exported
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(midpoint.rgba.as_chunks::<4>().0.iter())
        .map(|(a, b)| {
            (0..3)
                .map(|c| f64::from((i16::from(a[c]) - i16::from(b[c])).abs()))
                .sum::<f64>()
        })
        .sum::<f64>()
        / (WIDTH * HEIGHT * 3) as f64;
    assert!(
        mean_error < 5.0,
        "decoded exported midpoint differs from preview: mean RGB error {mean_error}"
    );
    let mut decode_audio = args(&["-v", "error", "-nostdin", "-i"]);
    decode_audio.push(destination.as_os_str().into());
    decode_audio.extend(args(&[
        "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "pipe:1",
    ]));
    let decoded = pcm(&invoke(&tools.ffmpeg, decode_audio));
    // AAC has 1024-sample coding blocks; the MP4 duration above must be exact,
    // while an elementary PCM decode can expose one final padded block.
    assert!((51 * 1600..=51 * 1600 + 1024).contains(&(decoded.len() / 2)));
    assert!(decoded.iter().all(|x| x.is_finite()));
    assert!(
        decoded.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / decoded.len() as f64 > 0.001,
        "exported audio unexpectedly silent"
    );
    assert_sources_unchanged(&before);
}

#[test]
fn studio_transition_subtitle_history_document_and_bounded_srt_workflow() {
    let fixture = Fixture::new();
    let tools = Toolchain::discover().expect("native media tools required");
    let cut = cut_scene(&fixture, &tools);
    let before = sources(&fixture);
    let seed = fixture.path("cut.json");
    document_io::save_new(&seed, &cut).unwrap();
    let mut studio = Studio::new(None, fixture.0.clone());
    studio.open(seed.clone());
    poll_until(&mut studio, "open cut", |s| {
        s.document_path
            .as_ref()
            .is_some_and(|p| p.file_name() == seed.file_name())
    });
    assert_eq!(studio.project, cut);
    studio.select(Some(Selection {
        track: "upper".into(),
        clip: "red".into(),
    }));
    studio.add_crossfade(Frame(11));
    assert!(!studio.status.starts_with("Error"), "{}", studio.status);
    let transition = studio.selected_transition().unwrap().id.clone();
    assert_eq!(studio.project.find_clip("blue").unwrap().1.start, Frame(20));
    let with_transition = studio.project.clone();
    studio.set_crossfade_duration(Frame(9));
    assert_eq!(studio.project.find_clip("blue").unwrap().1.start, Frame(22));
    studio.undo();
    assert_eq!(studio.project, with_transition);
    assert_eq!(studio.selected_transition().unwrap().id, transition);
    studio.add_subtitle_track();
    let track = studio.project.subtitle_tracks.last().unwrap().id.clone();
    studio.seek(24);
    studio.add_subtitle(&track);
    let initial_cue = studio.selected_subtitle().unwrap().1.clone();
    assert_eq!(initial_cue.start, Frame(24));
    let before_update = studio.project.clone();
    let mut edited_cue = caption();
    edited_cue.id = initial_cue.id.clone();
    edited_cue.text = "Parity café Việt\nsecond line".into();
    studio.update_subtitle(edited_cue.clone());
    assert_eq!(studio.selected_subtitle().unwrap().1, &edited_cue);
    let edited = studio.project.clone();
    studio.undo();
    assert_eq!(studio.project, before_update);
    assert_eq!(studio.selected_subtitle().unwrap().1, &initial_cue);
    studio.redo();
    assert_eq!(studio.project, edited);
    assert_eq!(studio.selected_subtitle().unwrap().1, &edited_cue);
    assert!(studio.dirty);

    let document = fixture.path("edited.json");
    studio.save(document.clone());
    poll_until(&mut studio, "save edited document", |s| !s.saving);
    assert!(!studio.dirty, "{}", studio.status);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&document).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 2);
    assert_eq!(json["project"]["transitions"].as_array().unwrap().len(), 1);
    assert_eq!(
        json["project"]["subtitle_tracks"][0]["cues"][0]["text"],
        edited_cue.text
    );
    let (loaded, missing) = document_io::load(&document).unwrap();
    assert!(missing.is_empty());
    assert_eq!(loaded, edited);
    studio.new_project();
    assert!(studio.extra_selection().is_none());
    studio.open(document.clone());
    poll_until(&mut studio, "reopen edited document", |s| {
        s.document_path
            .as_ref()
            .is_some_and(|p| p.file_name() == document.file_name())
    });
    assert_eq!(studio.project, edited);
    assert!(!studio.can_undo() && !studio.dirty);
    assert!(studio.extra_selection().is_none());

    let sidecar = fixture.path("import Việt.srt");
    let input = "\u{feff}1\r\n00:00:00,800 --> 00:00:00,900\r\nImported café\r\nsecond line\r\n\r\n2\r\n00:00:01,000 --> 00:00:01,100\r\nNext\r\n".as_bytes();
    fs::write(&sidecar, input).unwrap();
    studio.import_subtitles(sidecar.clone(), SubtitleFormat::Srt, track.clone());
    poll_until(&mut studio, "bounded SRT import", |s| {
        s.project.subtitle_track(&track).unwrap().cues.len() == 3
    });
    let imported = studio.project.clone();
    let cues = &imported.subtitle_track(&track).unwrap().cues;
    assert!(cues.iter().any(|c| c.start == Frame(24)
        && c.end == Frame(27)
        && c.text == "Imported café\nsecond line"));
    assert!(
        cues.iter()
            .any(|c| c.start == Frame(30) && c.end == Frame(33) && c.text == "Next")
    );
    let unique: std::collections::BTreeSet<_> = cues.iter().map(|c| &c.id).collect();
    assert_eq!(unique.len(), 3);
    studio.undo();
    assert_eq!(studio.project, edited, "one import must be one undo");
    studio.redo();
    assert_eq!(studio.project, imported);
    let exported = fixture.path("export.srt");
    studio.export_subtitles(exported.clone(), SubtitleFormat::Srt, track.clone());
    poll_until(&mut studio, "SRT export", |_| exported.is_file());
    let encoded = fs::read(&exported).unwrap();
    assert_eq!(
        encoded,
        subtitle_io::encode(
            imported.subtitle_track(&track).unwrap(),
            imported.profile.frame_rate,
            SubtitleFormat::Srt
        )
        .unwrap()
    );
    let reparsed = subtitle_io::parse(&encoded, SubtitleFormat::Srt).unwrap();
    assert_eq!(reparsed.cues.len(), 3);
    assert_eq!(fs::read(&sidecar).unwrap(), input);

    let oversize = fixture.path("oversize.srt");
    fs::write(&oversize, vec![b'X'; 4 * 1024 * 1024 + 1]).unwrap();
    studio.import_subtitles(oversize, SubtitleFormat::Srt, track.clone());
    poll_until(&mut studio, "oversize import rejection", |s| {
        s.status.starts_with("Error")
    });
    assert!(
        studio.status.contains("4 MiB"),
        "wrong oversize rejection: {}",
        studio.status
    );
    assert_eq!(
        studio.project, imported,
        "oversize input must not mutate the document"
    );
    studio.export_subtitles(fixture.path("red.mkv"), SubtitleFormat::Srt, track);
    poll_until(&mut studio, "source alias export rejection", |s| {
        s.status.starts_with("Error")
    });
    assert!(
        studio.status.contains("media source"),
        "wrong source-alias rejection: {}",
        studio.status
    );
    assert_sources_unchanged(&before);
    assert_eq!(
        document_io::load(&document).unwrap().0,
        edited,
        "sidecar jobs must not overwrite the saved document"
    );
}

#[test]
fn actual_source_waveform_and_accepted_studio_frame_scopes_are_consistent() {
    let fixture = Fixture::new();
    let tools = Toolchain::discover().expect("native media tools required");
    let project = composed_scene(cut_scene(&fixture, &tools));
    let before = sources(&fixture);
    let cancel = CancelToken::default();
    let source = AudioSource::resolve(&project.assets[&id("red")], &fixture.0, &cancel).unwrap();
    let waveform = extract_waveform(&source, &tools, &cancel).unwrap();
    assert_eq!(waveform.sample_rate, 48_000);
    assert_eq!(waveform.decoded_frames, 96_000);
    assert_eq!(waveform.source_origin_samples, 0);
    assert_eq!(&waveform.key, source.key());
    assert_eq!(waveform.frames_per_bucket, 256);
    assert_eq!(waveform.bins.len(), 375);
    let mut command = args(&["-v", "error", "-nostdin", "-i"]);
    command.push(fixture.path("red.mkv").into_os_string());
    command.extend(args(&[
        "-map", "0:a:0", "-vn", "-f", "f32le", "-ar", "48000", "-ac", "2", "pipe:1",
    ]));
    let actual_pcm = pcm(&invoke(&tools.ffmpeg, command));
    assert_eq!(actual_pcm.len(), 96_000 * 2);
    for (bucket, samples) in waveform.bins.iter().zip(actual_pcm.chunks(256 * 2)) {
        for (channel, peak) in bucket.iter().enumerate() {
            let values: Vec<f32> = samples.iter().skip(channel).step_by(2).copied().collect();
            let minimum = values.iter().copied().fold(f32::INFINITY, f32::min);
            let maximum = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let rms = (values.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()
                / values.len() as f64)
                .sqrt();
            assert!((peak.min - minimum).abs() < 1e-6);
            assert!((peak.max - maximum).abs() < 1e-6);
            assert!((f64::from(peak.rms) - rms).abs() < 1e-6);
        }
    }
    let document = fixture.path("accepted-frame.json");
    document_io::save_new(&document, &project).unwrap();
    let mut studio = Studio::new(Some(tools.clone()), fixture.0.clone());
    studio.open(document.clone());
    poll_until(&mut studio, "open composed document", |s| {
        s.document_path
            .as_ref()
            .is_some_and(|p| p.file_name() == document.file_name())
    });
    let revision = studio.preview_revision;
    studio.seek(25);
    poll_until(&mut studio, "accept midpoint preview", |s| {
        s.preview.is_some() && s.preview_revision > revision
    });
    assert_eq!(studio.playhead, 25);
    let accepted = studio.preview.as_ref().unwrap();
    let plan = renderer::compile(&project, &fixture.0).unwrap();
    let direct = renderer::preview(&plan, &tools, Frame(25), &cancel).unwrap();
    assert_eq!(
        accepted.rgba, direct.rgba,
        "scope input must be the actually accepted preview, not a playhead label"
    );
    assert_scopes_match_frame(
        accepted,
        FrameStamp {
            epoch: studio.analysis_epoch(),
            image_revision: studio.preview_revision,
        },
    );
    assert_sources_unchanged(&before);
}
