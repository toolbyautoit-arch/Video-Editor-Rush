//! Independent, bounded real-media checks for the canonical multitrack pipeline.
//! Runtime absence is explicit; a configured-but-broken tool is always a failure.
use shotcut::{
    document_io, domain,
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{self, ExportEvent, PreviewFrame, timeline as renderer},
    studio::{JobState, Selection, Studio},
    timeline::{
        self, AssetId, Clip, Edit, Effects, Frame, Interpolation, Keyframe, Profile, Project, Rate,
        Scalar, SourceFrame, Track, TrackKind,
    },
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
const WAIT: Duration = Duration::from_secs(45);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "studio-integration-{}-{}",
                std::process::id(),
                NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir(&directory).expect("create unique integration fixture under target");
        Self(directory)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // All workers/handles are declared after the fixture and therefore drop first.
        // Retry briefly on Windows while a cancelled worker releases its last handle.
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("fixture cleanup failed: {}", self.0.display());
    }
}

fn tools_or_explicit_skip() -> Option<Toolchain> {
    match Toolchain::discover() {
        Ok(tools) => Some(tools),
        Err(error) => {
            assert!(
                std::env::var_os("FFMPEG_PATH").is_none()
                    && std::env::var_os("FFPROBE_PATH").is_none(),
                "configured FFmpeg/ffprobe discovery failed; refusing runtime skip: {error}"
            );
            eprintln!("SKIP studio_integration: Toolchain::discover failed: {error}");
            None
        }
    }
}

fn invoke(executable: &Path, args: Vec<OsString>, purpose: &str) -> Vec<u8> {
    media::run(
        &JobSpec {
            executable: executable.to_path_buf(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap_or_else(|error| panic!("{purpose}: {error}"))
    .stdout
}
fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn generate_media(fixture: &Fixture, tools: &Toolchain) {
    for (name, color) in [("blue 東京.mp4", "blue"), ("red.mp4", "red")] {
        let mut args = strings(&[
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
        ]);
        args.push(format!("color=c={color}:s=160x90:r=30:d=0.8").into());
        args.extend(strings(&[
            "-an",
            "-frames:v",
            "24",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
        ]));
        args.push(fixture.path(name).into_os_string());
        invoke(&tools.ffmpeg, args, "generate 24-frame color video");
    }
    let mut args = strings(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-n",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=0.8",
        "-vn",
        "-c:a",
        "pcm_s16le",
    ]);
    args.push(fixture.path("sine.wav").into_os_string());
    invoke(&tools.ffmpeg, args, "generate audio-only sine WAV");
    let mut args = strings(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-n",
        "-f",
        "lavfi",
        "-i",
        "color=c=lime:s=160x90:r=30:d=0.04",
        "-frames:v",
        "1",
        "-c:v",
        "png",
        "-threads",
        "1",
    ]);
    args.push(fixture.path("green.png").into_os_string());
    invoke(&tools.ffmpeg, args, "generate a single PNG still");
}

fn profile() -> Profile {
    Profile {
        width: 160,
        height: 90,
        frame_rate: Rate::new(30, 1).unwrap(),
        sample_rate: 48_000,
    }
}
fn id(value: &str) -> AssetId {
    AssetId::new(value).unwrap()
}
fn populated(fixture: &Fixture, tools: &Toolchain) -> Project {
    let mut project = timeline::apply(&Project::default(), Edit::SetProfile { profile: profile() })
        .expect("set 160x90 30fps profile before population");
    for (key, name) in [
        ("blue", "blue 東京.mp4"),
        ("red", "red.mp4"),
        ("sine", "sine.wav"),
        ("green", "green.png"),
    ] {
        let mut asset = media::probe_asset(&fixture.path(name), tools, &CancelToken::default())
            .unwrap_or_else(|error| panic!("probe {name}: {error}"));
        assert!(
            asset.path.is_absolute(),
            "probe returns absolute input path"
        );
        if key == "sine" {
            assert!(
                asset.video.is_none(),
                "audio-only input must not acquire fake video"
            );
            assert_eq!(asset.audio.as_ref().unwrap().sample_rate, 48_000);
            assert_eq!(
                asset.duration_at(Rate::new(30, 1).unwrap()).unwrap(),
                Frame(24)
            );
        } else {
            let video = asset.video.as_ref().expect("color fixture has video");
            assert_eq!((video.width, video.height), (160, 90));
            assert!(asset.audio.is_none());
            if key == "green" {
                assert!(asset.still_image);
            } else {
                assert!(!asset.still_image);
                assert_eq!(
                    asset.duration_at(Rate::new(30, 1).unwrap()).unwrap(),
                    Frame(24)
                );
            }
        }
        asset.path = PathBuf::from(name);
        project.assets.insert(id(key), asset);
    }
    timeline::validate(&project).expect("probed project catalog is valid");
    project
}
fn clip(name: &str, asset: &str, start: i64, source_frames: i64) -> Clip {
    Clip {
        id: name.into(),
        asset_id: id(asset),
        start: Frame(start),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(source_frames),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(source_frames)),
    }
}
fn edit(project: Project, command: Edit) -> Project {
    timeline::apply(&project, command).expect("apply canonical integration edit")
}
fn insert(project: Project, track: &str, clip: Clip) -> Project {
    edit(
        project,
        Edit::Insert {
            track: track.into(),
            clip,
        },
    )
}
fn picture_project(fixture: &Fixture, tools: &Toolchain) -> Project {
    let mut project = populated(fixture, tools);
    project = edit(
        project,
        Edit::AddTrack {
            index: 1,
            track: Track {
                id: "overlay-track".into(),
                name: "V2".into(),
                kind: TrackKind::Video,
                muted: false,
                hidden: false,
                locked: false,
                clips: vec![],
            },
        },
    );
    project = insert(project, "track-1", clip("base", "blue", 3, 12));
    project = insert(project, "track-1", clip("base-after-gap", "blue", 18, 6));
    let mut overlay = clip("overlay", "red", 6, 12);
    overlay.speed = Rate::new(3, 2).unwrap();
    overlay.effects = Effects::neutral(Frame(8));
    overlay.effects.scale = Scalar::constant(500_000);
    overlay.effects.x = Scalar::constant(20);
    overlay.effects.opacity = Scalar {
        value: 0,
        keys: vec![
            Keyframe {
                at: Frame(0),
                value: 0,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(4),
                value: 1_000_000,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(8),
                value: 1_000_000,
                interpolation: Interpolation::Hold,
            },
        ],
    };
    overlay.effects.fade_in = Frame(1);
    overlay.effects.fade_out = Frame(1);
    project = insert(project, "overlay-track", overlay);
    let mut audio = clip("sound", "sine", 3, 18);
    audio.effects.volume = Scalar::constant(-6_000);
    audio.effects.fade_in = Frame(3);
    audio.effects.fade_out = Frame(3);
    project = insert(project, "track-2", audio);
    assert_eq!(project.duration().unwrap(), Frame(24));
    assert_eq!(
        project.find_clip("overlay").unwrap().1.duration().unwrap(),
        Frame(8)
    );
    project
}

fn preview(plan: &renderer::TimelineRenderPlan, tools: &Toolchain, at: i64) -> PreviewFrame {
    let image = renderer::preview(plan, tools, Frame(at), &CancelToken::default())
        .unwrap_or_else(|error| panic!("actual public preview at frame {at}: {error}"));
    assert_eq!((image.width, image.height), (160, 90));
    assert_eq!(image.rgba.len(), 160 * 90 * 4);
    image
}
fn pixel(frame: &PreviewFrame, x: usize, y: usize) -> [u8; 3] {
    let at = (y * frame.width as usize + x) * 4;
    [frame.rgba[at], frame.rgba[at + 1], frame.rgba[at + 2]]
}
fn blue(pixel: [u8; 3]) -> bool {
    pixel[2] > 190 && pixel[0] < 45 && pixel[1] < 45
}
fn red(pixel: [u8; 3]) -> bool {
    pixel[0] > 190 && pixel[1] < 45 && pixel[2] < 45
}
fn black(frame: &PreviewFrame) {
    let (pixels, remainder) = frame.rgba.as_chunks::<4>();
    assert!(remainder.is_empty(), "whole RGBA pixels");
    assert!(
        pixels.iter().all(|p| p[0] <= 4 && p[1] <= 4 && p[2] <= 4),
        "empty timeline region must be black, not the last decoded picture"
    );
}
fn entries(path: &Path) -> BTreeSet<OsString> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}
fn sources(fixture: &Fixture) -> Vec<(PathBuf, Vec<u8>)> {
    ["blue 東京.mp4", "red.mp4", "sine.wav", "green.png"]
        .iter()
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

#[test]
fn public_preview_renders_positioned_layers_animation_speed_and_black_gaps() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let before = sources(&fixture);
    let project = picture_project(&fixture, &tools);
    let plan = renderer::compile(&project, &fixture.0).expect("compile canonical picture project");
    assert_eq!(plan.total_frames(), 24);
    assert_eq!(plan.project(), &project);
    for input in plan.inputs() {
        assert!(input.is_absolute() && input.is_file());
    }
    black(&preview(&plan, &tools, 0));
    assert!(
        blue(pixel(&preview(&plan, &tools, 4), 80, 45)),
        "base must be blue"
    );
    assert!(
        blue(pixel(&preview(&plan, &tools, 6), 80, 45)),
        "zero opacity key at overlay start"
    );
    let blended = preview(&plan, &tools, 8);
    let middle = pixel(&blended, 80, 45);
    assert!(
        middle[0] > 70 && middle[0] < 185 && middle[2] > 70 && middle[2] < 185 && middle[1] < 45,
        "linear half-opacity red over blue must blend, got {middle:?}"
    );
    let top = preview(&plan, &tools, 10);
    assert!(
        red(pixel(&top, 80, 45)),
        "later video track must paint red on top"
    );
    assert!(
        blue(pixel(&top, 10, 45)),
        "half-scale overlay must leave outside base visible"
    );
    assert!(
        blue(pixel(&preview(&plan, &tools, 14), 80, 45)),
        "speed makes overlay half-open end 14"
    );
    black(&preview(&plan, &tools, 15));
    black(&preview(&plan, &tools, 17));
    assert!(
        blue(pixel(&preview(&plan, &tools, 18), 80, 45)),
        "positioned clip after gap"
    );
    let reversed = edit(
        project.clone(),
        Edit::ReorderTrack {
            track: "overlay-track".into(),
            to: 0,
        },
    );
    let reversed = renderer::compile(&reversed, &fixture.0).unwrap();
    assert!(
        blue(pixel(&preview(&reversed, &tools, 10), 80, 45)),
        "track reorder changes actual painter order"
    );
    let hidden = edit(
        project,
        Edit::SetTrackFlags {
            track: "overlay-track".into(),
            muted: false,
            hidden: true,
            locked: false,
        },
    );
    let hidden = renderer::compile(&hidden, &fixture.0).unwrap();
    assert!(
        blue(pixel(&preview(&hidden, &tools, 10), 80, 45)),
        "hidden suppresses picture"
    );
    assert_sources_unchanged(&before);
}

#[test]
fn png_asset_loops_and_audio_only_timeline_has_black_picture() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let mut project = populated(&fixture, &tools);
    project = insert(project, "track-1", clip("still", "green", 0, 12));
    let plan = renderer::compile(&project, &fixture.0).expect("compile PNG loop");
    let green = pixel(&preview(&plan, &tools, 11), 80, 45);
    assert!(
        green[1] > 190 && green[0] < 45 && green[2] < 45,
        "PNG must remain visible at frame 11: {green:?}"
    );
    let project = insert(
        populated(&fixture, &tools),
        "track-2",
        clip("audio-only", "sine", 0, 12),
    );
    let plan = renderer::compile(&project, &fixture.0).expect("compile audio-only project");
    black(&preview(&plan, &tools, 6));
}

fn terminal(handle: &render::ExportHandle) -> (ExportEvent, Vec<f32>) {
    let deadline = Instant::now() + WAIT;
    let mut progress = vec![];
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("export deadline exceeded");
        match handle
            .events
            .recv_timeout(remaining)
            .expect("export produces terminal event")
        {
            ExportEvent::Progress(value) => {
                assert!(
                    value.is_finite() && (0.0..=1.0).contains(&value),
                    "invalid progress: {value}"
                );
                progress.push(value);
            }
            event => return (event, progress),
        }
    }
}
fn rejected(plan: &renderer::TimelineRenderPlan, tools: &Toolchain, destination: PathBuf) {
    match renderer::start_export(
        plan.clone(),
        tools.clone(),
        destination,
        renderer::ExportOptions::default(),
    ) {
        Err(error) => assert!(!error.to_string().is_empty()),
        Ok(handle) => match terminal(&handle).0 {
            ExportEvent::Failed(error) => assert!(!error.is_empty()),
            event => panic!("protected destination was not rejected: {event:?}"),
        },
    }
}
fn export_metadata(path: &Path, tools: &Toolchain) -> serde_json::Value {
    let mut args = strings(&[
        "-v",
        "error",
        "-count_frames",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,sample_rate,channels,nb_read_frames",
        "-of",
        "json",
    ]);
    args.push(path.as_os_str().to_owned());
    serde_json::from_slice(&invoke(&tools.ffprobe, args, "ffprobe actual exported MP4")).unwrap()
}
fn pcm(plan: &renderer::TimelineRenderPlan, tools: &Toolchain) -> Vec<f32> {
    let output = media::run(
        &plan.audio_job(tools, Frame(0)).expect("public audio job"),
        &CancelToken::default(),
    )
    .expect("decode bounded stereo float PCM");
    assert_eq!(output.stdout.len() % 8, 0, "whole f32 stereo frames");
    let (samples, remainder) = output.stdout.as_chunks::<4>();
    assert!(remainder.is_empty(), "whole f32 samples");
    samples
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}
fn rms(samples: &[f32], first_frame: usize, end_frame: usize) -> f64 {
    let first = first_frame * 1600 * 2;
    let end = end_frame * 1600 * 2;
    let region = samples
        .get(first..end)
        .expect("PCM contains requested project-frame window");
    assert!(region.iter().all(|value| value.is_finite()));
    (region
        .iter()
        .map(|value| f64::from(*value).powi(2))
        .sum::<f64>()
        / region.len() as f64)
        .sqrt()
}

#[test]
fn real_mp4_export_progress_profile_frame_count_source_protection_and_cancel_cleanup() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let before = sources(&fixture);
    let project = picture_project(&fixture, &tools);
    let plan = renderer::compile(&project, &fixture.0).unwrap();
    let existing = fixture.path("existing.mp4");
    fs::write(&existing, b"do not overwrite").unwrap();
    let original_entries = entries(&fixture.0);
    rejected(&plan, &tools, existing.clone());
    rejected(&plan, &tools, fixture.path("blue 東京.mp4"));
    assert_eq!(fs::read(&existing).unwrap(), b"do not overwrite");
    assert_eq!(
        entries(&fixture.0),
        original_entries,
        "failed protection leaves no staging files"
    );
    assert_sources_unchanged(&before);

    let destination = fixture.path("actual.mp4");
    let handle = renderer::start_export(
        plan.clone(),
        tools.clone(),
        destination.clone(),
        renderer::ExportOptions::default(),
    )
    .expect("start actual H264 MP4 export");
    let (event, progress) = terminal(&handle);
    assert_eq!(event, ExportEvent::Completed(destination.clone()));
    assert!(!progress.is_empty(), "real encoder must report progress");
    assert!(
        progress.windows(2).all(|pair| pair[0] <= pair[1]),
        "progress must not move backwards: {progress:?}"
    );
    let metadata = export_metadata(&destination, &tools);
    let streams = metadata["streams"].as_array().unwrap();
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"] == "video")
        .unwrap();
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["width"], 160);
    assert_eq!(video["height"], 90);
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(video["avg_frame_rate"], "30/1");
    assert_eq!(
        video["nb_read_frames"], "24",
        "export must retain gaps in total duration"
    );
    let audio = streams
        .iter()
        .find(|stream| stream["codec_type"] == "audio")
        .unwrap();
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);

    let clean_entries = entries(&fixture.0);
    let cancel = CancelToken::default();
    cancel.cancel();
    let cancelled_destination = fixture.path("must-not-publish.mp4");
    match renderer::start_export_with_cancel(
        plan,
        tools.clone(),
        cancelled_destination.clone(),
        renderer::ExportOptions::default(),
        cancel,
    ) {
        Err(error) => assert!(
            error.to_string().to_lowercase().contains("cancel"),
            "expected cancellation: {error}"
        ),
        Ok(cancelled) => assert_eq!(terminal(&cancelled).0, ExportEvent::Cancelled),
    }
    assert!(!cancelled_destination.exists());
    assert_eq!(
        entries(&fixture.0),
        clean_entries,
        "pre-cancelled export must not leave private stages"
    );
    assert_sources_unchanged(&before);
}

#[test]
fn public_audio_job_renders_positioned_silence_gain_keys_fades_and_pitch_preserving_speed() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let mut sound = clip("sound", "sine", 3, 24);
    sound.speed = Rate::new(3, 2).unwrap();
    sound.effects = Effects::neutral(Frame(16));
    sound.effects.volume = Scalar {
        value: -12_000,
        keys: vec![
            Keyframe {
                at: Frame(0),
                value: -12_000,
                interpolation: Interpolation::Hold,
            },
            Keyframe {
                at: Frame(8),
                value: 0,
                interpolation: Interpolation::Hold,
            },
            Keyframe {
                at: Frame(16),
                value: 0,
                interpolation: Interpolation::Hold,
            },
        ],
    };
    sound.effects.fade_in = Frame(2);
    sound.effects.fade_out = Frame(2);
    let project = insert(populated(&fixture, &tools), "track-2", sound);
    let plan = renderer::compile(&project, &fixture.0).unwrap();
    assert_eq!(plan.total_frames(), 19);
    let samples = pcm(&plan, &tools);
    assert_eq!(
        samples.len(),
        19 * 1600 * 2,
        "audio output length matches 30fps project exactly"
    );
    assert!(
        rms(&samples, 0, 3) < 0.00001,
        "positioned leading gap must be silence"
    );
    let low = rms(&samples, 6, 9);
    let high = rms(&samples, 12, 15);
    assert!(
        low > 0.001 && high / low > 3.4 && high / low < 4.6,
        "12dB key step must alter actual PCM amplitude: low={low}, high={high}"
    );
    assert!(rms(&samples, 3, 4) < low * 0.75, "fade-in is rendered");
    assert!(rms(&samples, 18, 19) < high * 0.75, "fade-out is rendered");
    let region = &samples[12 * 1600 * 2..15 * 1600 * 2];
    let (stereo_frames, remainder) = region.as_chunks::<2>();
    assert!(remainder.is_empty(), "whole stereo frames");
    let left: Vec<f32> = stereo_frames.iter().map(|pair| pair[0]).collect();
    let crossings = left
        .windows(2)
        .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
        .count();
    let hz = crossings as f64 / (left.len() as f64 / 48_000.0);
    assert!(
        (420.0..=460.0).contains(&hz),
        "speed 3/2 must preserve the 440Hz pitch, got {hz}"
    );
}

#[test]
fn legacy_v1_load_migrates_without_rewrite_and_v2_round_trip_preserves_full_timeline() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let info = media::probe(&fixture.path("blue 東京.mp4"), &tools).unwrap();
    let mut legacy = domain::Project::default();
    legacy.assets.insert(
        id("legacy"),
        domain::MediaAsset {
            path: "blue 東京.mp4".into(),
            info,
        },
    );
    legacy = domain::apply(
        &legacy,
        domain::Edit::Append {
            asset_id: id("legacy"),
            in_frame: Frame(2),
            out_frame: Frame(8),
        },
    )
    .unwrap();
    legacy = domain::apply(
        &legacy,
        domain::Edit::Append {
            asset_id: id("legacy"),
            in_frame: Frame(9),
            out_frame: Frame(15),
        },
    )
    .unwrap();
    let v1_path = fixture.path("legacy-v1.json");
    shotcut::project_io::save_new(&v1_path, &legacy).unwrap();
    let v1_bytes = fs::read(&v1_path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&v1_bytes).unwrap()["schema_version"],
        1
    );
    let (migrated, missing) =
        document_io::load(&v1_path).expect("load and migrate actual schema v1");
    assert!(missing.is_empty());
    assert_eq!(
        fs::read(&v1_path).unwrap(),
        v1_bytes,
        "load must never rewrite v1 bytes"
    );
    assert_eq!(migrated, Project::from_legacy(&legacy).unwrap());
    assert_eq!(migrated.duration().unwrap(), Frame(12));
    let legacy_clips = &migrated.tracks[0].clips;
    assert_eq!(legacy_clips.len(), 2);
    assert_eq!(legacy_clips[0].start, Frame(0));
    assert_eq!(legacy_clips[1].start, Frame(6));
    assert_ne!(legacy_clips[0].id, legacy_clips[1].id);
    assert!(
        legacy_clips
            .iter()
            .all(|clip| clip.id.starts_with("legacy-clip-"))
    );

    let project = edit(
        picture_project(&fixture, &tools),
        Edit::SetNotes {
            notes: "independent Ω roundtrip".into(),
        },
    );
    let v2_path = fixture.path("canonical-v2.json");
    document_io::save_new(&v2_path, &project).expect("fresh-save canonical schema v2");
    let bytes = fs::read(&v2_path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["schema_version"],
        2
    );
    let (loaded, missing) = document_io::load(&v2_path).unwrap();
    assert!(missing.is_empty());
    assert_eq!(
        loaded, project,
        "v2 preserves tracks, gaps, rational speed, effects and keys"
    );
    assert!(document_io::save_new(&v2_path, &loaded).is_err());
    assert_eq!(
        fs::read(&v2_path).unwrap(),
        bytes,
        "v2 save must never replace existing bytes"
    );
    fs::remove_file(fixture.path("red.mp4")).unwrap();
    let (still_loaded, missing) = document_io::load(&v2_path).unwrap();
    assert_eq!(still_loaded, loaded);
    assert_eq!(
        missing.len(),
        1,
        "missing media is diagnostic, not silently removed"
    );
    assert!(renderer::compile(&still_loaded, &fixture.0).is_err());
}
fn poll_until(studio: &mut Studio, purpose: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out {purpose}; status={}; assets={}, saving={}, exporting={}",
            studio.status,
            studio.project.assets.len(),
            studio.saving,
            studio.exporting
        );
        assert!(
            !studio.status.starts_with("Error"),
            "{purpose}: {}",
            studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn studio_edit(studio: &mut Studio, command: Edit) {
    let expected =
        timeline::apply(&studio.project, command.clone()).expect("preflight Studio edit");
    studio.edit(command);
    assert_eq!(studio.project, expected, "Studio edit: {}", studio.status);
}
fn studio_seek(studio: &mut Studio, at: i64) -> &PreviewFrame {
    let revision = studio.preview_revision;
    studio.seek(at);
    poll_until(studio, "waiting for actual Studio preview", |studio| {
        studio.preview.is_some() && studio.preview_revision > revision
    });
    studio.preview.as_ref().unwrap()
}
#[test]
fn studio_public_import_edit_history_preview_save_new_open_and_export_workflow() {
    let Some(tools) = tools_or_explicit_skip() else {
        return;
    };
    let fixture = Fixture::new();
    generate_media(&fixture, &tools);
    let before = sources(&fixture);
    let mut studio = Studio::new(Some(tools.clone()), fixture.0.clone());
    studio.new_project();
    studio.set_profile(profile());
    assert_eq!(studio.project.profile, profile());
    let default_video = studio
        .project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Video)
        .unwrap()
        .id
        .clone();
    let audio_track = studio
        .project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Audio)
        .unwrap()
        .id
        .clone();
    for (index, name) in ["blue 東京.mp4", "red.mp4", "sine.wav", "green.png"]
        .iter()
        .enumerate()
    {
        studio.import(fixture.path(name));
        poll_until(
            &mut studio,
            "importing real media through Studio",
            |studio| studio.project.assets.len() == index + 1,
        );
    }
    let asset = |studio: &Studio, name: &str| {
        studio
            .project
            .assets
            .iter()
            .find(|(_, asset)| asset.path == Path::new(name))
            .unwrap()
            .0
            .clone()
    };
    let blue_id = asset(&studio, "blue 東京.mp4");
    let red_id = asset(&studio, "red.mp4");
    let sine_id = asset(&studio, "sine.wav");
    assert!(
        studio
            .project
            .assets
            .values()
            .all(|asset| asset.path.is_relative())
    );
    assert!(studio.project.assets[&sine_id].video.is_none());
    studio.add_track(TrackKind::Video);
    let overlay_track = studio.selected_track.clone();
    assert_eq!(
        studio
            .project
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Video)
            .count(),
        2
    );
    assert_eq!(
        studio
            .project
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .count(),
        1
    );
    let mut base = clip("studio-base", "unused", 3, 12);
    base.asset_id = blue_id.clone();
    studio_edit(
        &mut studio,
        Edit::Insert {
            track: default_video.clone(),
            clip: base,
        },
    );
    let mut after_gap = clip("studio-after-gap", "unused", 18, 6);
    after_gap.asset_id = blue_id;
    studio_edit(
        &mut studio,
        Edit::Insert {
            track: default_video.clone(),
            clip: after_gap,
        },
    );
    let mut overlay = clip("studio-overlay", "unused", 6, 12);
    overlay.asset_id = red_id;
    studio_edit(
        &mut studio,
        Edit::Insert {
            track: overlay_track.clone(),
            clip: overlay,
        },
    );
    studio_edit(
        &mut studio,
        Edit::SetSpeed {
            clip: "studio-overlay".into(),
            speed: Rate::new(3, 2).unwrap(),
            ripple: false,
        },
    );
    studio.select(Some(Selection {
        track: overlay_track.clone(),
        clip: "studio-overlay".into(),
    }));
    let mut effects = Effects::neutral(Frame(8));
    effects.scale = Scalar::constant(500_000);
    effects.x = Scalar::constant(20);
    effects.opacity = Scalar {
        value: 0,
        keys: vec![
            Keyframe {
                at: Frame(0),
                value: 0,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(4),
                value: 1_000_000,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(8),
                value: 1_000_000,
                interpolation: Interpolation::Hold,
            },
        ],
    };
    effects.fade_in = Frame(1);
    effects.fade_out = Frame(1);
    studio.set_effects(effects.clone());
    assert_eq!(
        studio
            .project
            .find_clip("studio-overlay")
            .unwrap()
            .1
            .effects,
        effects
    );
    let mut sound = clip("studio-sound", "unused", 3, 18);
    sound.asset_id = sine_id;
    sound.effects.volume = Scalar::constant(-6_000);
    sound.effects.fade_in = Frame(3);
    sound.effects.fade_out = Frame(3);
    studio_edit(
        &mut studio,
        Edit::Insert {
            track: audio_track,
            clip: sound,
        },
    );
    assert_eq!(studio.project.duration().unwrap(), Frame(24));
    assert!(studio.dirty && studio.can_undo());
    let final_project = studio.project.clone();
    studio.undo();
    assert_ne!(studio.project, final_project);
    assert!(studio.can_redo());
    studio.redo();
    assert_eq!(studio.project, final_project);
    assert!(blue(pixel(studio_seek(&mut studio, 4), 80, 45)));
    assert!(red(pixel(studio_seek(&mut studio, 10), 80, 45)));
    black(studio_seek(&mut studio, 16));
    let document = fixture.path("studio-v2.json");
    studio.save(document.clone());
    poll_until(&mut studio, "saving Studio v2 document", |studio| {
        !studio.saving
    });
    assert!(document.is_file(), "{}", studio.status);
    assert!(!studio.dirty);
    let saved = studio.project.clone();
    let saved_bytes = fs::read(&document).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&saved_bytes).unwrap()["schema_version"],
        2
    );
    studio.new_project();
    assert!(studio.project.assets.is_empty());
    studio.open(document.clone());
    poll_until(&mut studio, "opening saved Studio document", |studio| {
        studio
            .document_path
            .as_ref()
            .is_some_and(|path| path.file_name() == document.file_name())
    });
    assert_eq!(studio.project, saved);
    assert!(!studio.dirty && studio.missing.is_empty());
    assert!(red(pixel(studio_seek(&mut studio, 10), 80, 45)));
    let destination = fixture.path("studio-export.mp4");
    studio.export(destination.clone());
    poll_until(&mut studio, "exporting through Studio", |studio| {
        !studio.exporting
    });
    let job = studio
        .jobs
        .last()
        .expect("Studio retains terminal export job");
    assert_eq!(job.state, JobState::Completed, "{}", job.message);
    assert_eq!(job.progress, 1.0);
    assert_eq!(studio.export_progress, 1.0);
    let metadata = export_metadata(&destination, &tools);
    let streams = metadata["streams"].as_array().unwrap();
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"] == "video")
        .unwrap();
    assert_eq!(video["nb_read_frames"], "24");
    assert_eq!(video["width"], 160);
    assert_eq!(video["height"], 90);
    assert_eq!(fs::read(&document).unwrap(), saved_bytes);
    assert_sources_unchanged(&before);
    // Stop/drop asynchronous owners before the RAII fixture attempts cleanup.
    drop(studio);
}
