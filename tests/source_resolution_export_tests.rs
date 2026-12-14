//! Real source-sized exports. All generated media lives in an owned target fixture.
//! Run with --nocapture to retain verified ffprobe/decode JSON evidence.
use shotcut::{
    media::{self, CancelToken, JobSpec, ProcessOutput, Toolchain},
    render::timeline::{EncodingBackend, ExportResolution, ExportSettings, VideoCodec},
    studio::{JobState, Selection, Studio},
    timeline::{Frame, Profile, Rate},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WAIT: Duration = Duration::from_secs(90);
struct Fixture(PathBuf);
impl Fixture {
    fn new(width: u32, height: u32) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/source-resolution-export");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "{width}x{height}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).expect("fresh fixture; do not reuse another run's files");
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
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
fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}
fn invoke(executable: &Path, args: Vec<OsString>) -> ProcessOutput {
    // media::run returns Ok only for a successful child exit and reaps the child.
    media::run(
        &JobSpec {
            executable: executable.to_path_buf(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", executable.display()))
}
fn poll_until(studio: &mut Studio, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        assert!(!studio.status.starts_with("Error"), "{}", studio.status);
        if ready(studio) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Studio timeout: {}",
            studio.status
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
// Stable byte hash for concise evidence; exact byte equality is also asserted below.
fn byte_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}
fn preview_snapshot(studio: &Studio) -> Option<(u32, u32, Vec<u8>)> {
    studio
        .preview
        .as_ref()
        .map(|p| (p.width, p.height, p.rgba.clone()))
}
fn verify_published(
    tools: &Toolchain,
    path: &Path,
    width: u32,
    height: u32,
    frames: i64,
    mode: &str,
) {
    let mut probe = args(&[
        "-v",
        "error",
        "-count_frames",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,r_frame_rate,sample_rate,channels,nb_read_frames,duration:format=format_name,duration",
        "-of",
        "json",
    ]);
    probe.push(path.as_os_str().to_owned());
    let output = invoke(&tools.ffprobe, probe);
    assert!(
        output.stderr.is_empty(),
        "ffprobe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let streams = metadata["streams"].as_array().unwrap();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .expect("video stream");
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .expect("audio stream");
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(
        (video["width"].as_u64(), video["height"].as_u64()),
        (Some(u64::from(width)), Some(u64::from(height)))
    );
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(video["avg_frame_rate"], "30/1");
    assert_eq!(video["r_frame_rate"], "30/1");
    assert_eq!(video["nb_read_frames"], frames.to_string());
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);
    let expected_seconds = frames as f64 / 30.0;
    let seconds = |value: &serde_json::Value| value.as_str().unwrap().parse::<f64>().unwrap();
    assert!(
        (seconds(&video["duration"]) - expected_seconds).abs() < 0.001,
        "video duration: {video}"
    );
    assert!(
        (seconds(&audio["duration"]) - expected_seconds).abs() < 0.06,
        "audio duration: {audio}"
    );
    assert!(
        (seconds(&metadata["format"]["duration"]) - expected_seconds).abs() < 0.06,
        "container duration: {metadata}"
    );
    assert!(
        metadata["format"]["format_name"]
            .as_str()
            .unwrap()
            .split(',')
            .any(|s| s == "mp4")
    );

    // Decode EVERY published video/audio frame, with no -t/-frames truncation.
    // Probe success or decoding a preview/first frame is not this oracle.
    let mut decode = args(&[
        "-hide_banner",
        "-v",
        "error",
        "-xerror",
        "-nostdin",
        "-threads",
        "2",
        "-i",
    ]);
    decode.push(path.as_os_str().to_owned());
    decode.extend(args(&[
        "-map", "0:v:0", "-map", "0:a:0", "-threads", "2", "-f", "null", "-",
    ]));
    let decoded = invoke(&tools.ffmpeg, decode);
    assert!(
        decoded.stderr.is_empty(),
        "full decode errors: {}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    assert!(decoded.stdout.is_empty());
    println!(
        "SOURCE_RESOLUTION_VERIFIED {}",
        serde_json::json!({
            "mode": mode, "output": path, "ffprobe": metadata,
            "full_decode": {"exit_code": 0, "stderr_bytes": decoded.stderr.len(), "all_video_and_audio_frames": true}
        })
    );
}
fn real_source_export(width: u32, height: u32, frames: i64, check_project_override: bool) {
    let tools = match Toolchain::discover() {
        Ok(tools) => tools,
        Err(error) => {
            assert!(
                std::env::var_os("FFMPEG_PATH").is_none()
                    && std::env::var_os("FFPROBE_PATH").is_none(),
                "configured tools failed discovery; refusing runtime skip: {error}"
            );
            eprintln!("SKIP source_resolution_export_tests: Toolchain::discover failed: {error}");
            return;
        }
    };
    let fixture = Fixture::new(width, height);
    let source = fixture.path("source.mp4");
    let mut generate = args(&[
        "-hide_banner",
        "-v",
        "error",
        "-nostdin",
        "-n",
        "-f",
        "lavfi",
        "-i",
    ]);
    generate.push(format!("testsrc2=s={width}x{height}:r=30:d=1").into());
    generate.extend(args(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=1",
        "-t",
        "1",
        "-frames:v",
        "30",
        "-c:v",
        "mpeg4",
        "-threads",
        "2",
        "-q:v",
        "3",
        "-c:a",
        "aac",
        "-ar",
        "48000",
        "-ac",
        "2",
    ]));
    generate.push(source.clone().into_os_string());
    invoke(&tools.ffmpeg, generate);
    let source_bytes = fs::read(&source).unwrap();
    let hash_before = byte_hash(&source_bytes);
    let mut studio = Studio::new(Some(tools.clone()), fixture.0.clone());
    let project_profile = Profile {
        width: 1280,
        height: 720,
        frame_rate: Rate::new(30, 1).unwrap(),
        sample_rate: 48_000,
    };
    studio.set_profile(project_profile.clone());
    studio.import(source.clone());
    poll_until(&mut studio, |s| s.project.assets.len() == 1);
    let (asset_id, asset) = studio.project.assets.iter().next().unwrap();
    let asset_id = asset_id.clone();
    let video = asset.video.as_ref().expect("imported moving video");
    assert_eq!((video.width, video.height), (width, height));
    assert!(asset.audio.is_some() && !asset.still_image);
    assert_eq!(asset.duration, Frame(30));
    assert_eq!(
        studio.project.profile, project_profile,
        "import must not match live profile"
    );
    studio.append(asset_id.clone());
    let left = studio.selected_clip().expect("appended clip").id.clone();
    let track = studio.selected_track.clone();
    assert_eq!(studio.project.duration().unwrap(), Frame(30));
    studio.seek(frames);
    studio.split_selected();
    assert_eq!(
        studio.project.track(&track).unwrap().clips.len(),
        2,
        "must really split"
    );
    let split_project = studio.project.clone();
    let right = studio
        .project
        .track(&track)
        .unwrap()
        .clips
        .iter()
        .find(|c| c.id != left)
        .unwrap()
        .id
        .clone();
    studio.select(Some(Selection {
        track: track.clone(),
        clip: right,
    }));
    studio.delete_selected(true);
    assert_eq!(studio.project.track(&track).unwrap().clips.len(), 1);
    assert_eq!(
        studio.project.duration().unwrap(),
        Frame(frames),
        "must really cut away tail"
    );
    studio.select(Some(Selection { track, clip: left }));
    let preview_revision = studio.preview_revision;
    studio.seek(3);
    poll_until(&mut studio, |s| {
        s.preview.is_some() && s.preview_revision > preview_revision
    });
    let project_before = studio.project.clone();
    let selection_before = studio.selected.clone();
    let track_before = studio.selected_track.clone();
    let playhead_before = studio.playhead;
    let dirty_before = studio.dirty;
    let history_before = (studio.can_undo(), studio.can_redo());
    let stamp_before = studio.gesture_stamp();
    let preview_revision_before = studio.preview_revision;
    let preview_before = preview_snapshot(&studio);
    let settings = ExportSettings::default();
    assert_eq!(settings.backend, EncodingBackend::Cpu);
    assert_eq!(settings.video_codec, VideoCodec::H264);
    let mut exports = vec![("source", ExportResolution::Source(asset_id), width, height)];
    if check_project_override {
        exports.push(("project-override", ExportResolution::Project, 1280, 720));
    }
    for (mode, resolution, expected_width, expected_height) in exports {
        // The generated input is source.mp4: never reuse it as an output.
        let destination = fixture.path(&format!("export-{mode}.mp4"));
        assert_ne!(destination, source, "export must not target its source");
        assert!(!destination.exists(), "export destination must be new");
        let jobs_before = studio.jobs.len();
        studio.export_with_resolution(destination.clone(), settings.clone(), resolution);
        assert!(
            studio.exporting,
            "export was not admitted: {}",
            studio.status
        );
        assert_eq!(studio.jobs.len(), jobs_before + 1);
        poll_until(&mut studio, |s| !s.exporting);
        let job = studio.jobs.last().expect("terminal export job");
        assert_eq!(job.state, JobState::Completed, "{}", job.message);
        assert_eq!(job.progress, 1.0);
        assert_eq!(job.destination, destination);
        assert_eq!(
            studio.project, project_before,
            "export mutated live document"
        );
        assert_eq!(studio.project.profile, project_profile);
        assert_eq!(studio.selected, selection_before);
        assert_eq!(studio.selected_track, track_before);
        assert_eq!(studio.playhead, playhead_before);
        assert_eq!(studio.dirty, dirty_before);
        assert_eq!((studio.can_undo(), studio.can_redo()), history_before);
        assert_eq!(studio.gesture_stamp(), stamp_before);
        assert_eq!(studio.preview_revision, preview_revision_before);
        assert_eq!(
            preview_snapshot(&studio),
            preview_before,
            "export changed preview pixels/geometry"
        );
        verify_published(
            &tools,
            &destination,
            expected_width,
            expected_height,
            frames,
            mode,
        );
        let after = fs::read(&source).unwrap();
        assert_eq!(byte_hash(&after), hash_before, "source hash changed");
        assert_eq!(after, source_bytes, "source bytes changed");
    }
    // Go beyond boolean history flags: export must not insert an undo entry or
    // disturb the pre-export cut's exact predecessor and redo state.
    studio.undo();
    assert_eq!(
        studio.project, split_project,
        "export polluted undo history"
    );
    assert!(studio.can_redo());
    studio.redo();
    assert_eq!(
        studio.project, project_before,
        "export polluted redo history"
    );
    println!(
        "SOURCE_RESOLUTION_STATE_VERIFIED {}",
        serde_json::json!({
            "source_width": width, "source_height": height, "cut_frames": frames,
            "live_width": project_profile.width, "live_height": project_profile.height,
            "source_bytes": source_bytes.len(), "source_fnv1a64_before": format!("{hash_before:016x}"),
            "source_fnv1a64_after": format!("{:016x}", byte_hash(&fs::read(&source).unwrap())),
            "source_exact_bytes_unchanged": true, "document_preview_selection_playhead_unchanged": true,
            "undo_redo_cut_snapshots_preserved": true
        })
    );
    drop(studio); // Release/cancel background preview work before RAII file cleanup.
}

#[test]
fn literal_2048x1080_source_cut_to_18_frames_and_explicit_project_override() {
    real_source_export(2048, 1080, 18, true);
}
#[test]
fn literal_2560x1440_source_cut_to_12_frames() {
    real_source_export(2560, 1440, 12, false);
}
