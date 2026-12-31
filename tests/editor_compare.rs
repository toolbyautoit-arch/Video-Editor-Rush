//! Run the two ignored tests separately, in order, with --release --nocapture.
//! Place source.mp4 in target/compare first. Rush never replaces a saved project or export.
use shotcut::{
    document_io,
    media::{self, Toolchain},
    mlt,
    render::timeline::{
        EncodingBackend, ExportContainer, ExportQuality, ExportSettings, VideoCodec,
    },
    studio::{JobState, Selection, Studio},
    timeline::{Frame, Profile, Project, Rate, SourceFrame, TrackKind},
};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn directory() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/compare");
    assert!(
        dir.join("source.mp4").is_file(),
        "missing target/compare/source.mp4"
    );
    dir
}

fn profile() -> Profile {
    Profile {
        width: 1920,
        height: 1080,
        frame_rate: Rate::new(30, 1).unwrap(),
        sample_rate: 48_000,
    }
}

fn settings() -> ExportSettings {
    ExportSettings {
        container: ExportContainer::Mp4,
        video_codec: VideoCodec::H264,
        backend: EncodingBackend::Nvenc,
        quality: ExportQuality::High,
        audio_bitrate_kbps: 320,
    }
}

fn wait(studio: &mut Studio, seconds: u64, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(!studio.status.starts_with("Error"), "{}", studio.status);
        assert!(Instant::now() < deadline, "timeout: {}", studio.status);
        thread::sleep(Duration::from_millis(5));
    }
}

fn check_timeline(project: &Project, count: usize) {
    assert_eq!(project.profile, profile());
    assert_eq!(project.duration().unwrap(), Frame(600));
    assert_eq!(project.assets.len(), 1);
    let (id, asset) = project.assets.iter().next().unwrap();
    assert_eq!(asset.path, Path::new("source.mp4"));
    let video = asset.video.as_ref().unwrap();
    assert_eq!((video.width, video.height), (1920, 1080));
    assert_eq!(video.frame_rate, profile().frame_rate);
    assert_eq!(asset.audio.as_ref().unwrap().channels, 2);
    let track = &project.tracks[0];
    assert_eq!(track.kind, TrackKind::Video);
    assert!(!track.muted && !track.hidden);
    assert!(project.tracks[1..].iter().all(|t| t.clips.is_empty()));
    assert_eq!(track.clips.len(), count);
    let step = 600 / count as i64;
    for (index, clip) in track.clips.iter().enumerate() {
        let start = index as i64 * step;
        assert_eq!(&clip.asset_id, id);
        assert!(!clip.effects.audio_muted);
        assert_eq!(clip.start, Frame(start));
        assert_eq!(clip.end().unwrap(), Frame(start + step));
        assert_eq!(clip.in_frame, SourceFrame::integer(start));
        assert_eq!(clip.out_frame, SourceFrame::integer(start + step));
    }
}

fn save(studio: &mut Studio, path: PathBuf, count: usize) {
    studio.save(path.clone());
    wait(studio, 60, |s| !s.saving);
    assert!(
        !studio.dirty && studio.missing.is_empty(),
        "{}",
        studio.status
    );
    let (saved, missing) = document_io::load(&path).unwrap();
    assert!(missing.is_empty());
    assert_eq!(saved, studio.project);
    check_timeline(&saved, count);
    mlt::export_file(&path, &path.with_extension("mlt")).unwrap();
}

#[test]
#[ignore = "requires target/compare/source.mp4, FFmpeg and ffprobe"]
fn prepare_projects() {
    let dir = directory();
    let mut studio = Studio::new(Some(Toolchain::discover().unwrap()), dir.clone());
    studio.set_profile(profile());
    studio.import(dir.join("source.mp4"));
    wait(&mut studio, 60, |s| !s.project.assets.is_empty());
    let asset = studio.project.assets.keys().next().unwrap().clone();
    studio.append(asset);
    save(&mut studio, dir.join("rush-single.json"), 1);

    for frame in (30..600).step_by(30) {
        let track = &studio.project.tracks[0];
        studio.select(Some(Selection {
            track: track.id.clone(),
            clip: track.clips.last().unwrap().id.clone(),
        }));
        studio.seek(frame);
        studio.split_selected();
        assert_eq!(
            studio.project.tracks[0].clips.len(),
            frame as usize / 30 + 1,
            "{}",
            studio.status
        );
    }
    save(&mut studio, dir.join("rush-20.json"), 20);

    let settings = settings();
    let args = settings.video_args().unwrap();
    let video = args
        .iter()
        .map(|arg| arg.to_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    let mut record = File::create_new(dir.join("rush-settings.txt")).unwrap();
    writeln!(record, "1920x1080p 30/1, 600 frames; Rush {settings:?}").unwrap();
    writeln!(
        record,
        "{video} -c:a aac -b:a 320k -ar 48000 -ac 2 -frames:v 600 -f mp4 -movflags +faststart"
    )
    .unwrap();
    writeln!(record, "From target/compare in cmd.exe with melt.exe on PATH (matching consumer settings, different render pipeline):").unwrap();
    writeln!(record, "if not exist melt-20.mp4 melt.exe -profile atsc_1080p_30 rush-20.mlt -consumer avformat:melt-20.mp4 real_time=-1 f=mp4 vcodec=h264_nvenc threads=2 pix_fmt=yuv420p preset=p5 tune=hq rc=constqp qp=18 acodec=aac ab=320k frequency=48000 channels=2 movflags=+faststart").unwrap();
}

#[test]
#[ignore = "run prepare_projects first; requires FFmpeg h264_nvenc and a compatible NVIDIA GPU"]
fn timed_export_20() {
    let dir = directory();
    let tools = Toolchain::discover().unwrap();
    let mut studio = Studio::new(Some(tools.clone()), dir.clone());
    studio.open(dir.join("rush-20.json"));
    wait(&mut studio, 60, |s| s.document_path.is_some());
    assert!(studio.missing.is_empty());
    check_timeline(&studio.project, 20);
    // Finish the automatic opening preview before timing the GUI's actual export path.
    wait(&mut studio, 120, |s| s.preview.is_some());
    let output = dir.join("rush-20.mp4");
    let settings = settings();
    let start = Instant::now();
    studio.export_with_settings(output.clone(), settings);
    assert!(studio.exporting, "{}", studio.status);
    wait(&mut studio, 1200, |s| !s.exporting);
    let elapsed = start.elapsed().as_secs_f64();
    let job = studio.jobs.last().unwrap();
    assert_eq!(job.state, JobState::Completed, "{}", job.message);
    let result = format!(
        "rush-20.mp4 export_seconds={elapsed:.6} fps={:.3}",
        600.0 / elapsed
    );
    println!("{result}");
    writeln!(
        File::create_new(dir.join("rush-20-time.txt")).unwrap(),
        "{result}"
    )
    .unwrap();

    let info = media::probe(&output, &tools).unwrap();
    assert_eq!(info.duration, Frame(600));
    assert_eq!((info.video.width, info.video.height), (1920, 1080));
    assert_eq!(info.video.frame_rate, profile().frame_rate);
    let audio = info.audio.unwrap();
    assert_eq!(audio.codec, "aac");
    assert_eq!((audio.sample_rate, audio.channels), (48_000, 2));
}
