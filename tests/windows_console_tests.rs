#![cfg(windows)]

use shotcut::{
    domain::{AssetId, Clip, Frame, MediaAsset, MediaInfo, Project, Rate, VideoInfo},
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{self, ExportEvent},
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "console-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn helper(&self) -> PathBuf {
        use std::os::windows::process::CommandExt;
        let executable = self.0.join("native child & spaces.exe");
        let output = Command::new("rustc")
            .creation_flags(0x08000000)
            .args(["--edition=2024", "--crate-name=console_child"])
            .arg(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/support/windows_console_child.rs"),
            )
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "helper compilation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        executable
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn media_child_has_no_console_and_preserves_both_pipes() {
    let f = Fixture::new();
    let output = media::run(
        &JobSpec {
            executable: f.helper(),
            args: vec!["report".into()],
        },
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        "window=0;cp=0"
    );
    assert_eq!(output.stderr, b"stderr marker");
}

#[test]
fn export_child_has_no_console_and_preserves_progress_and_publication() {
    let f = Fixture::new();
    fs::write(f.0.join("source.dat"), b"source").unwrap();
    let id = AssetId::new("source").unwrap();
    let mut project = Project::default();
    project.assets.insert(
        id.clone(),
        MediaAsset {
            path: "source.dat".into(),
            info: MediaInfo {
                duration: Frame(3),
                video: VideoInfo {
                    stream_index: 0,
                    width: 32,
                    height: 32,
                    frame_rate: Rate::new(30, 1).unwrap(),
                    time_base: Rate::new(1, 30).unwrap(),
                    start_pts: 0,
                },
                audio: None,
            },
        },
    );
    project.track.clips.push(Clip {
        asset_id: id,
        in_frame: Frame(0),
        out_frame: Frame(3),
    });
    let plan = render::compile(&project, &f.0).unwrap();
    let executable = f.helper();
    let tools = Toolchain {
        ffmpeg: executable.clone(),
        ffprobe: executable,
    };
    let destination = f.0.join("finished.mp4");
    let handle = render::start_export(plan, tools, destination.clone()).unwrap();
    let mut progress = false;
    loop {
        match handle.events.recv_timeout(Duration::from_secs(10)).unwrap() {
            ExportEvent::Progress(value) => {
                assert_eq!(value, 1.0);
                progress = true;
            }
            ExportEvent::Completed(path) => {
                assert_eq!(path, destination);
                break;
            }
            other => panic!("export did not complete without a console: {other:?}"),
        }
    }
    assert!(progress, "progress stdout was not drained");
    assert_eq!(fs::read(destination).unwrap(), b"window=0;cp=0");
    assert_eq!(fs::read(f.0.join("source.dat")).unwrap(), b"source");
}

#[test]
fn hidden_media_child_is_killed_and_reaped_on_cancellation() {
    let f = Fixture::new();
    let ready = f.0.join("ready");
    let job = JobSpec {
        executable: f.helper(),
        args: vec!["sleep".into(), ready.clone().into_os_string()],
    };
    let cancel = CancelToken::default();
    let worker_cancel = cancel.clone();
    let (done, completed) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = media::run(&job, &worker_cancel);
        let _ = done.send(result);
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready.exists() {
        assert!(Instant::now() < deadline, "helper never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    cancel.cancel();
    assert!(matches!(
        completed
            .recv_timeout(Duration::from_secs(2))
            .expect("cancel did not kill/reap the child"),
        Err(media::MediaError::Cancelled)
    ));
    worker.join().unwrap();
}

#[test]
fn windows_product_uses_gui_subsystem() {
    let bytes = fs::read(env!("CARGO_BIN_EXE_shotcut")).unwrap();
    let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    assert_eq!(&bytes[pe..pe + 4], b"PE\0\0");
    let subsystem = u16::from_le_bytes(bytes[pe + 24 + 68..pe + 24 + 70].try_into().unwrap());
    assert_eq!(
        subsystem, 2,
        "Windows product must be GUI, not console subsystem"
    );
}
