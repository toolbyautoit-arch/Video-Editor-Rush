//! Post-implementation regression using required, genuine FFmpeg/ffprobe tools.
//! No probe sidecars, fake RGBA, audio device, export, or private worker hooks.
use shotcut::{
    document_io,
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{PreviewFrame, RenderError, timeline as renderer},
    studio::Studio,
    timeline::{
        self, AssetId, Clip, Effects, Frame, MediaBin, Project, Rate, SourceFrame, SourceRange,
    },
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
const WAIT: Duration = Duration::from_secs(10);

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/relink-media-tests");
        fs::create_dir_all(&suite).unwrap();
        loop {
            let root = suite.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("reserve private media scratch: {e}"),
            }
        }
    }
    fn path(&self, relative: &Path) -> PathBuf {
        self.0.join(relative)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        // Only this reserved child is ours. Successful runs observe every probe
        // acknowledgement and completed preview (whose runner reaps its child)
        // before Studio is dropped and this cleanup begins.
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!(
            "private real-media scratch cleanup failed: {}",
            self.0.display()
        );
    }
}

// Unlike Command::output, the production runner can kill and reap an overdue
// FFmpeg/ffprobe child. Stop and join the watchdog before returning any result.
fn bounded<T, E: std::fmt::Debug>(
    purpose: &str,
    work: impl FnOnce(&CancelToken) -> Result<T, E>,
) -> T {
    let cancel = CancelToken::default();
    let timeout_cancel = cancel.clone();
    let (stop, stopped) = mpsc::channel();
    let watchdog = thread::spawn(move || {
        if stopped.recv_timeout(WAIT) == Err(mpsc::RecvTimeoutError::Timeout) {
            timeout_cancel.cancel();
        }
    });
    let result = work(&cancel);
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(!cancel.is_cancelled(), "{purpose} exceeded {WAIT:?}");
    result.unwrap_or_else(|e| panic!("{purpose}: {e:?}"))
}

fn drive(studio: &mut Studio, purpose: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        studio.poll();
        if ready(studio) {
            return;
        }
        assert!(Instant::now() < deadline, "{purpose}: {}", studio.status);
        thread::sleep(Duration::from_millis(5));
    }
}

fn encode_red_with_tone(tools: &Toolchain, destination: &Path) {
    let mut args = [
        "-v",
        "error",
        "-nostdin",
        "-n",
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=160x90:r=30:d=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=1000:sample_rate=48000:duration=1",
        "-frames:v",
        "30",
        "-c:v",
        "ffv1",
        "-threads",
        "1",
        "-pix_fmt",
        "bgra",
        "-c:a",
        "pcm_f32le",
        "-shortest",
    ]
    .map(Into::into)
    .to_vec();
    args.push(destination.as_os_str().to_owned());
    bounded("encode one-second red/tone fixture", |cancel| {
        media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            },
            cancel,
        )
    });
}

fn assert_red(image: &PreviewFrame, purpose: &str) {
    assert_eq!((image.width, image.height), (160, 90));
    assert_eq!(image.rgba.len(), 160 * 90 * 4);
    for (x, y) in [(0, 0), (159, 0), (80, 45), (0, 89), (159, 89)] {
        let offset = (y * 160 + x) * 4;
        let pixel = &image.rgba[offset..offset + 4];
        assert!(
            pixel[0] > 245 && pixel[1] < 5 && pixel[2] < 5 && pixel[3] > 250,
            "{purpose} at ({x}, {y}): {pixel:?}"
        );
    }
    eprintln!(
        "{purpose}: decoded 160x90 RGBA; center={:?}",
        &image.rgba[29120..29124]
    );
}

fn check_preview(studio: &mut Studio, tools: &Toolchain, replacement: &Path, purpose: &str) {
    let plan = renderer::compile(&studio.project, &studio.base_dir).unwrap();
    assert_eq!(plan.project(), &studio.project);
    assert_eq!(plan.total_frames(), 15);
    assert_eq!(plan.inputs(), &[replacement.canonicalize().unwrap()]);
    let frame = bounded(purpose, |cancel| {
        renderer::preview(&plan, tools, Frame(7), cancel)
    });
    assert_red(&frame, purpose);
    // Also let the controller's incidental scrub finish before history/cleanup;
    // this observes public pixels, not private cache or stale-reply internals.
    drive(studio, purpose, |s| s.preview.is_some());
    assert_red(studio.preview.as_ref().unwrap(), "Studio public preview");
}

fn assert_missing_compile(studio: &Studio) {
    assert!(matches!(
        renderer::compile(&studio.project, &studio.base_dir),
        Err(RenderError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound
    ));
}

#[test]
fn genuine_moved_media_relinks_path_only_and_red_preview_survives_undo_redo() {
    let tools = Toolchain::discover().expect("configured genuine FFmpeg and ffprobe are required");
    let scratch = Scratch::new();
    let root = scratch.0.clone();
    eprintln!(
        "real-media tools: ffmpeg={} ffprobe={} scratch={}",
        tools.ffmpeg.display(),
        tools.ffprobe.display(),
        root.display()
    );
    let original_relative = PathBuf::from("media/original red.mkv");
    let replacement_relative = PathBuf::from("moved/path with space/red clip.mkv");
    let original = scratch.path(&original_relative);
    let replacement = scratch.path(&replacement_relative);
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::create_dir_all(replacement.parent().unwrap()).unwrap();
    encode_red_with_tone(&tools, &original);
    let mut asset = bounded("probe original through real ffprobe", |cancel| {
        media::probe_asset(&original, &tools, cancel)
    });
    let video = asset.video.as_ref().expect("genuine video metadata");
    assert_eq!((video.width, video.height), (160, 90));
    assert_eq!(video.frame_rate, Rate::new(30, 1).unwrap());
    assert!(!asset.still_image);
    assert!(
        asset.audio.is_some(),
        "generated tone must have audio metadata"
    );
    assert_eq!(asset.duration_at(video.frame_rate).unwrap(), Frame(30));
    let original_bytes = fs::read(&original).unwrap();
    assert!(!original_bytes.is_empty());
    fs::copy(&original, &replacement).unwrap();
    assert_eq!(fs::read(&replacement).unwrap(), original_bytes);
    fs::remove_file(&original).unwrap();
    assert!(!original.exists());

    let source = AssetId::new("red-source").unwrap();
    let range = SourceRange {
        in_frame: SourceFrame::new(15, 2).unwrap(),
        out_frame: SourceFrame::new(45, 2).unwrap(),
    };
    let mut before = Project::default();
    before.profile.width = video.width;
    before.profile.height = video.height;
    before.profile.frame_rate = video.frame_rate;
    asset.path = original_relative.clone();
    before.assets.insert(source.clone(), asset);
    before.source_ranges.insert(source.clone(), range);
    before.media_bins = vec![
        MediaBin {
            id: "unused-bin".into(),
            name: "Untouched".into(),
        },
        MediaBin {
            id: "takes-bin".into(),
            name: "Red takes".into(),
        },
    ];
    before.asset_bins.insert(source.clone(), "takes-bin".into());
    before.notes = "Real-media relink preserves exact fractional source bounds and bins".into();
    before.tracks[0].clips.push(Clip {
        id: "red-clip".into(),
        asset_id: source.clone(),
        start: Frame(0),
        in_frame: range.in_frame,
        out_frame: range.out_frame,
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(15)),
    });
    timeline::validate(&before).unwrap();
    assert_eq!(before.duration().unwrap(), Frame(15));
    let seed = scratch.path(Path::new("seed.json"));
    document_io::save_new(&seed, &before).unwrap();
    let seed_bytes = fs::read(&seed).unwrap();

    // Declared after Scratch so panic unwinding cancels Studio before cleanup.
    let mut studio = Studio::new(Some(tools.clone()), root.clone());
    studio.open(seed.clone());
    drive(&mut studio, "open NEW seed", |s| s.document_path.is_some());
    assert_eq!(studio.project, before);
    assert_eq!(studio.document_path, Some(seed.canonicalize().unwrap()));
    assert!(!studio.dirty && !studio.can_undo() && !studio.can_redo());
    let missing = vec![root.canonicalize().unwrap().join(&original_relative)];
    assert_eq!(studio.missing, missing);
    assert_missing_compile(&studio);
    drive(&mut studio, "initial missing-source preview settles", |s| {
        s.status.starts_with("Error previewing:")
    });

    let mut after = before.clone();
    after.assets.get_mut(&source).unwrap().path = replacement_relative;
    studio.relink(source, replacement.clone());
    assert!(
        studio.relinking(),
        "must enqueue the real serial-worker probe"
    );
    drive(
        &mut studio,
        "real serial-worker relink acknowledgement",
        |s| !s.relinking(),
    );
    assert_eq!(studio.status, "Source reconnected");
    assert_eq!(
        studio.project, after,
        "only the selected Asset.path may change"
    );
    assert!(studio.missing.is_empty());
    assert!(studio.dirty && studio.can_undo() && !studio.can_redo());
    check_preview(&mut studio, &tools, &replacement, "after relink");

    studio.undo();
    assert_eq!(studio.project, before);
    assert_eq!(studio.missing, missing);
    assert!(!studio.dirty && !studio.can_undo() && studio.can_redo());
    assert_missing_compile(&studio);
    drive(&mut studio, "Undo missing-source preview settles", |s| {
        s.status.starts_with("Error previewing:")
    });

    studio.redo();
    assert_eq!(studio.project, after);
    assert!(studio.missing.is_empty());
    assert!(studio.dirty && studio.can_undo() && !studio.can_redo());
    check_preview(&mut studio, &tools, &replacement, "after Redo");
    assert_eq!(fs::read(&seed).unwrap(), seed_bytes, "seed is immutable");
    assert_eq!(
        fs::read(&replacement).unwrap(),
        original_bytes,
        "replacement is immutable"
    );
    assert!(
        !original.exists(),
        "relink never recreates the missing original"
    );
    // Terminal worker acknowledgements and completed direct/public previews
    // precede Studio shutdown, then the private scratch Drop, then this check.
    drop(studio);
    drop(scratch);
    assert!(!root.exists(), "private scratch was not removed by Drop");
    eprintln!("private real-media scratch removed: {}", root.display());
}
