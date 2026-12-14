//! One basic controller workflow; generated media and outputs stay under target/basic-shotcut.
use shotcut::{
    document_io,
    media::{self, CancelToken, JobSpec, Toolchain},
    studio::{JobState, Selection, Studio},
    timeline::{self, Edit, Frame, Profile, Rate, Scalar, SourceFrame},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const WAIT: Duration = Duration::from_secs(45);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/basic-shotcut");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "workflow-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).expect("fresh fixture; never reuse another run's files");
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
fn invoke(executable: &Path, args: Vec<OsString>) -> Vec<u8> {
    media::run(
        &JobSpec {
            executable: executable.to_path_buf(),
            args,
        },
        &CancelToken::default(),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", executable.display()))
    .stdout
}
fn poll_until(studio: &mut Studio, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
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
fn edit(studio: &mut Studio, command: Edit) {
    let expected = timeline::apply(&studio.project, command.clone()).unwrap();
    studio.edit(command);
    assert_eq!(studio.project, expected, "{}", studio.status);
}
fn rms(pcm: &[u8], from: usize, to: usize) -> f64 {
    let values: Vec<f64> = pcm[from * 4..to * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| f64::from(f32::from_le_bytes(*v)))
        .collect();
    assert!(!values.is_empty() && values.iter().all(|v| v.is_finite()));
    (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64).sqrt()
}
#[test]
fn basic_two_clip_edit_save_reopen_and_decoded_h264_aac_export() {
    let tools = match Toolchain::discover() {
        Ok(tools) => tools,
        Err(error) => {
            assert!(
                std::env::var_os("FFMPEG_PATH").is_none()
                    && std::env::var_os("FFPROBE_PATH").is_none(),
                "configured tools failed discovery; refusing runtime skip: {error}"
            );
            eprintln!("SKIP basic_workflow_tests: Toolchain::discover failed: {error}");
            return;
        }
    };
    let fixture = Fixture::new();
    let mut sources = vec![];
    for (name, color) in [("blue.mp4", "blue"), ("red.mp4", "red")] {
        let path = fixture.path(name);
        let mut command = args(&[
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
        ]);
        command.push(format!("color=c={color}:s=160x90:r=30:d=1").into());
        command.extend(args(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-t",
            "1",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-ac",
            "2",
        ]));
        command.push(path.clone().into_os_string());
        invoke(&tools.ffmpeg, command);
        sources.push((path.clone(), fs::read(path).unwrap()));
    }
    let mut studio = Studio::new(Some(tools.clone()), fixture.0.clone());
    studio.set_profile(Profile {
        width: 160,
        height: 90,
        frame_rate: Rate::new(30, 1).unwrap(),
        sample_rate: 48_000,
    });
    for (index, (path, _)) in sources.iter().enumerate() {
        studio.import(path.clone());
        poll_until(&mut studio, |s| s.project.assets.len() == index + 1);
    }
    let asset_id = |name: &str| {
        studio
            .project
            .assets
            .iter()
            .find(|(_, a)| a.path == Path::new(name))
            .unwrap()
            .0
            .clone()
    };
    let blue = asset_id("blue.mp4");
    let red = asset_id("red.mp4");
    assert!(
        studio
            .project
            .assets
            .values()
            .all(|a| a.audio.is_some() && a.video.is_some())
    );
    studio.append(blue.clone());
    let left = studio.selected_clip().expect("append blue").id.clone();
    studio.append(red);
    let red_clip = studio.selected_clip().expect("append red").id.clone();
    assert_eq!(studio.project.duration().unwrap(), Frame(60));
    let track = studio.selected_track.clone();
    studio.select(Some(Selection {
        track: track.clone(),
        clip: left.clone(),
    }));
    studio.seek(15);
    studio.split_selected();
    assert_eq!(studio.project.track(&track).unwrap().clips.len(), 3);
    let right = studio
        .project
        .track(&track)
        .unwrap()
        .clips
        .iter()
        .find(|c| c.asset_id == blue && c.id != left)
        .unwrap()
        .id
        .clone();
    edit(
        &mut studio,
        Edit::Trim {
            clip: right.clone(),
            in_frame: SourceFrame::integer(18),
            out_frame: SourceFrame::integer(27),
            ripple: false,
        },
    );
    assert_eq!(
        studio
            .project
            .find_clip(&right)
            .unwrap()
            .1
            .duration()
            .unwrap(),
        Frame(9)
    );
    // Batch validates each member; park red past the current timeline end so
    // every intermediate Move remains non-overlapping.
    for (clip, start) in [
        (red_clip.clone(), 60), // red [60,90); blue [0,15) and [15,24)
        (left.clone(), 30),     // blue-left [30,45); blue-right [15,24)
        (right.clone(), 45),    // blue-right [45,54); red [60,90)
        (red_clip.clone(), 0),  // final red [0,30); blue [30,45) and [45,54)
    ] {
        edit(
            &mut studio,
            Edit::Move {
                clip,
                track: track.clone(),
                start: Frame(start),
            },
        );
    }
    for (clip_id, start, end) in [(&red_clip, 0, 30), (&left, 30, 45), (&right, 45, 54)] {
        let clip = studio.project.find_clip(clip_id).unwrap().1;
        assert_eq!(clip.start, Frame(start), "start of {clip_id}");
        assert_eq!(clip.end().unwrap(), Frame(end), "end of {clip_id}");
    }
    assert_eq!(
        studio.project.find_clip(&left).unwrap().1.out_frame,
        SourceFrame::integer(15)
    );
    assert_eq!(
        studio.project.find_clip(&right).unwrap().1.in_frame,
        SourceFrame::integer(18)
    );
    assert_eq!(studio.project.duration().unwrap(), Frame(54));
    studio.select(Some(Selection {
        track,
        clip: red_clip,
    }));
    let before_effects = studio.project.clone();
    let mut effects = studio.selected_clip().unwrap().effects.clone();
    effects.volume = Scalar::constant(-12_000);
    effects.grayscale = true;
    studio.set_effects(effects.clone());
    assert_eq!(studio.selected_clip().unwrap().effects, effects);
    let with_effects = studio.project.clone();
    assert!(studio.can_undo());
    studio.undo();
    assert_eq!(studio.project, before_effects);
    assert!(studio.can_redo());
    studio.redo();
    assert_eq!(studio.project, with_effects);
    let document = fixture.path("new-project.json");
    studio.save(document.clone());
    poll_until(&mut studio, |s| !s.saving);
    assert!(document.is_file() && !studio.dirty, "{}", studio.status);
    let saved = studio.project.clone();
    let document_bytes = fs::read(&document).unwrap();
    assert!(document_io::save_new(&document, &saved).is_err());
    assert_eq!(
        fs::read(&document).unwrap(),
        document_bytes,
        "Save New must not overwrite"
    );
    let expected_document = document
        .canonicalize()
        .expect("canonical path of the saved project before opening");
    studio.new_project();
    assert!(studio.document_path.is_none());
    studio.open(document.clone());
    poll_until(&mut studio, |s| {
        assert!(
            !s.status.starts_with("Error"),
            "opening saved project failed: {}",
            s.status
        );
        s.document_path.as_ref() == Some(&expected_document) && s.status == "Project opened"
    });
    assert_eq!(studio.project, saved);
    assert!(!studio.dirty && studio.missing.is_empty());
    let existing = fixture.path("existing.mp4");
    fs::write(&existing, b"protected destination").unwrap();
    studio.export(existing.clone());
    poll_until(&mut studio, |s| !s.exporting);
    assert_eq!(studio.jobs.last().unwrap().state, JobState::Failed);
    assert_eq!(fs::read(existing).unwrap(), b"protected destination");
    let destination = fixture.path("edited.mp4");
    studio.export(destination.clone());
    poll_until(&mut studio, |s| !s.exporting);
    let job = studio.jobs.last().expect("terminal export job");
    assert_eq!(job.state, JobState::Completed, "{}", job.message);
    assert_eq!(job.progress, 1.0);
    let mut probe = args(&[
        "-v",
        "error",
        "-count_frames",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,sample_rate,channels,nb_read_frames:format=format_name,duration",
        "-of",
        "json",
    ]);
    probe.push(destination.clone().into_os_string());
    let metadata: serde_json::Value =
        serde_json::from_slice(&invoke(&tools.ffprobe, probe)).unwrap();
    let streams = metadata["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(
        (video["width"].as_u64(), video["height"].as_u64()),
        (Some(160), Some(90))
    );
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(video["avg_frame_rate"], "30/1");
    assert_eq!(video["nb_read_frames"], "54");
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);
    assert!(
        metadata["format"]["format_name"]
            .as_str()
            .unwrap()
            .split(',')
            .any(|s| s == "mp4")
    );
    let duration = metadata["format"]["duration"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert!((duration - 1.8).abs() < 0.06, "duration={duration}");
    // Decode the published MP4 itself, not a render plan or preview surrogate.
    let mut decode = args(&["-v", "error", "-nostdin", "-i"]);
    decode.push(destination.clone().into_os_string());
    decode.extend(args(&[
        "-map", "0:v:0", "-an", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1",
    ]));
    let pixels = invoke(&tools.ffmpeg, decode);
    assert_eq!(pixels.len(), 54 * 160 * 90 * 4);
    let pixel = |frame: usize| {
        let offset = (frame * 160 * 90 + 45 * 160 + 80) * 4;
        &pixels[offset..offset + 3]
    };
    let gray = pixel(10);
    assert!(
        gray.iter().all(|v| (35..=110).contains(v)),
        "grayscale red: {gray:?}"
    );
    assert!(gray.iter().max().unwrap() - gray.iter().min().unwrap() <= 6);
    for frame in [35, 49] {
        let blue = pixel(frame);
        assert!(
            blue[0] < 40 && blue[1] < 40 && blue[2] > 180,
            "blue at {frame}: {blue:?}"
        );
    }
    let mut decode = args(&["-v", "error", "-nostdin", "-i"]);
    decode.push(destination.into_os_string());
    decode.extend(args(&[
        "-map",
        "0:a:0",
        "-vn",
        "-ar",
        "48000",
        "-ac",
        "1",
        "-c:a",
        "pcm_f32le",
        "-f",
        "f32le",
        "pipe:1",
    ]));
    let pcm = invoke(&tools.ffmpeg, decode);
    assert_eq!(pcm.len() % 4, 0);
    let normal = rms(&pcm, 52_800, 67_200); // 1.1..1.4s, neutral blue-left
    let quiet = rms(&pcm, 9_600, 33_600); // 0.2..0.7s, -12dB red
    assert!(
        normal > 0.01 && (0.18..0.33).contains(&(quiet / normal)),
        "gain: normal={normal}, quiet={quiet}"
    );
    assert_eq!(fs::read(&document).unwrap(), document_bytes);
    for (path, original) in sources {
        assert_eq!(
            fs::read(&path).unwrap(),
            original,
            "source changed: {}",
            path.display()
        );
    }
    drop(studio); // Cancel/release background preview owners before fixture cleanup.
}
