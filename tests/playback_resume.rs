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
fn poll_until(studio: &mut Studio, phase: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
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
fn assert_frozen(studio: &mut Studio) {
    let position = studio.playhead;
    let revision = studio.preview_revision;
    let until = Instant::now() + Duration::from_millis(200);
    while Instant::now() < until {
        sleep(Duration::from_millis(5));
        studio.poll();
        assert!(!studio.playing);
        assert_eq!(studio.playhead, position);
        assert_eq!(studio.preview_revision, revision);
    }
}
#[test]
fn resume_to_first_new_displayed_frame() {
    let (Some(ffmpeg), Some(ffprobe)) = (tool("FFMPEG_PATH"), tool("FFPROBE_PATH")) else {
        eprintln!("SKIP playback_resume: set FFMPEG_PATH and FFPROBE_PATH to working tools");
        return;
    };
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let dir = target.join(format!("playback-resume-{}", std::process::id()));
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
            "testsrc2=size=320x180:rate=30:duration=20",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=20",
            "-c:a",
            "aac",
            "-c:v",
            "mpeg4",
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
    studio.seek(30);
    studio.toggle_playback();
    let initial = studio.preview_revision;
    poll_until(&mut studio, "warm-up", |s| {
        assert!(s.playing, "{}", s.status);
        s.playhead > 30 && s.preview_revision != initial && s.preview.is_some()
    });
    for sample in 1..=5 {
        let position = studio.playhead;
        assert!(position > 0);
        studio.toggle_playback();
        assert_eq!(studio.playhead, position);
        assert_frozen(&mut studio);
        let revision = studio.preview_revision;
        let pixels = studio.preview.as_ref().unwrap().rgba.clone();
        let start = Instant::now();
        studio.toggle_playback();
        poll_until(&mut studio, "resumed display", |s| {
            assert!(s.playing, "{}", s.status);
            assert!(s.playhead >= position);
            s.preview_revision != revision && s.preview.as_ref().is_some_and(|f| f.rgba != pixels)
        });
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("resume {sample}/5 at frame {position}: {ms:.2} ms to first new frame");
        poll_until(&mut studio, "playhead advance", |s| {
            assert!(s.playing, "{}", s.status);
            s.playhead > position
        });
    }
    studio.stop_playback();
    assert_frozen(&mut studio);
}
