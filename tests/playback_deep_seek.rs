use shotcut::{media::Toolchain, studio::Studio};
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        // A cancelled worker may briefly hold the input open on Windows.
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("Failed to remove {}", self.0.display());
    }
}
fn tool(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(name)?);
    let output = Command::new(&path).arg("-version").output().ok()?;
    output.status.success().then_some(path)
}
fn poll_until(studio: &mut Studio, phase: &str, mut ready: impl FnMut(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Timeout during {phase}: {}",
            studio.status
        );
        sleep(Duration::from_millis(1));
    }
}
#[test]
#[ignore = "wall-clock deep seek benchmark; requires FFMPEG_PATH and FFPROBE_PATH"]
fn deep_seek_to_advancing_playback() {
    let (Some(ffmpeg), Some(ffprobe)) = (tool("FFMPEG_PATH"), tool("FFPROBE_PATH")) else {
        eprintln!("SKIP playback_deep_seek: set FFMPEG_PATH and FFPROBE_PATH to working tools");
        return;
    };
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let dir = target.join(format!("playback-deep-seek-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fixture = Fixture(dir);
    let path = fixture.0.join("motion.mp4");
    let output = Command::new(&ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:size=1920x1080:rate=30:duration=330,hue=h=37*t",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=330",
            "-c:a",
            "aac",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut studio = Studio::new(Some(Toolchain { ffmpeg, ffprobe }), fixture.0.clone());
    studio.import(path);
    poll_until(&mut studio, "import", |s| !s.project.assets.is_empty());
    let id = studio.project.assets.keys().next().unwrap().clone();
    studio.append(id);
    studio.seek(0);
    let initial = studio.preview_revision;
    studio.toggle_playback();
    poll_until(&mut studio, "warm-up", |s| {
        assert!(s.playing, "{}", s.status);
        s.playhead > 0 && s.preview_revision != initial && s.preview.is_some()
    });
    let had_audio = studio.audio_available;
    println!("warm-up audio_available={had_audio}");

    let mut samples = Vec::new();
    for seconds in [300, 65, 310] {
        studio.toggle_playback();
        assert!(!studio.playing);
        let target = seconds * 30;
        let start = Instant::now();
        studio.seek(target);
        assert_eq!(studio.playhead, target);
        studio.toggle_playback();

        // A still at the seek position followed by clock ticks is not playback.
        let mut revision = studio.preview_revision;
        poll_until(&mut studio, "advancing playback preview", |s| {
            assert!(s.playing, "{}", s.status);
            let changed = s.preview_revision != revision;
            revision = s.preview_revision;
            changed && s.preview.is_some() && s.playhead > target
        });
        let elapsed = start.elapsed();
        let audio = studio.audio_available;
        println!(
            "seek {seconds}s: {elapsed:?} to frame {}, audio_available={audio}",
            studio.playhead
        );
        samples.push((seconds, elapsed, audio));
    }
    studio.stop_playback();

    for &(seconds, elapsed, audio) in &samples {
        assert!(!had_audio || audio, "lost audio at {seconds}s: {samples:?}");
        assert!(
            elapsed < Duration::from_secs(3),
            "seek to {seconds}s took {elapsed:?}: {samples:?}"
        );
    }
}
