//! Genuine FFmpeg/ffprobe regression for one atomic missing-source search.
//! No sidecars, mocks, private worker access, export, or audio device.
use shotcut::{
    document_io,
    media::{self, CancelToken, JobSpec, Toolchain},
    render::{PreviewFrame, RenderError, timeline as renderer},
    studio::{Selection, Studio},
    timeline::{
        self, AssetId, Clip, Effects, Frame, Marker, MediaBin, Project, Rate, SourceFrame,
        SourceRange, Track, TrackKind,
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
const WAIT: Duration = Duration::from_secs(15);

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/missing-search-media-tests");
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
                Err(e) => panic!("reserve private search-media scratch: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!(
            "private search-media scratch cleanup failed: {}",
            self.0.display()
        );
    }
}

// Production runner cancels and reaps native children; always join our watchdog.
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

fn ffmpeg(tools: &Toolchain, purpose: &str, args: &[&str], destination: Option<&Path>) -> Vec<u8> {
    let mut args = args
        .iter()
        .map(std::ffi::OsString::from)
        .collect::<Vec<_>>();
    if let Some(destination) = destination {
        args.push(destination.as_os_str().to_owned());
    }
    bounded(purpose, |cancel| {
        media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            },
            cancel,
        )
    })
    .stdout
}

fn assert_red(image: &PreviewFrame, purpose: &str) {
    assert_eq!((image.width, image.height), (160, 90));
    assert_eq!(image.rgba.len(), 160 * 90 * 4);
    // Independent source decode below pins this FFmpeg conversion exactly too.
    let center = &image.rgba[(45 * 160 + 80) * 4..(45 * 160 + 80) * 4 + 4];
    assert_eq!(center, [253, 0, 0, 255], "{purpose}: real center RGBA");
    eprintln!("{purpose}: decoded 160x90 RGBA center={center:?}");
}

fn assert_numeric_pcm(audio: &[u8], purpose: &str) {
    assert_eq!(
        audio.len(),
        24_000 * 2 * 4,
        "{purpose}: half-second 48kHz stereo f32 audio"
    );
    let mut sum = 0.0f64;
    let mut peak = 0.0f32;
    for sample in audio
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
    {
        assert!(
            sample.is_finite(),
            "{purpose}: decoded audio must be finite"
        );
        sum += f64::from(sample).powi(2);
        peak = peak.max(sample.abs());
    }
    let rms = (sum / (audio.len() / 4) as f64).sqrt();
    assert!(
        rms > 0.01 && rms < 0.3 && peak > 0.02 && peak < 0.5,
        "{purpose}: numeric tone decode rms={rms} peak={peak}"
    );
    eprintln!(
        "{purpose}: actual audio decode frames=24000 rms={rms:.9} peak={peak:.9}; no device used"
    );
}

fn check_decodes(
    studio: &mut Studio,
    tools: &Toolchain,
    candidates: &[PathBuf],
    expected_audio: &[u8],
    preview_clear_revision: u64,
    purpose: &str,
) {
    let plan = renderer::compile(&studio.project, &studio.base_dir).unwrap();
    assert_eq!(plan.project(), &studio.project);
    assert_eq!(plan.total_frames(), 15);
    let actual = plan
        .inputs()
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    let expected = candidates
        .iter()
        .map(|p| p.canonicalize().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(actual, expected, "all three real assets must be referenced");
    assert_eq!(plan.inputs().len(), 3);
    let image = bounded(purpose, |cancel| {
        renderer::preview(&plan, tools, Frame(7), cancel)
    });
    assert_red(&image, purpose);
    let audio = bounded("decode real timeline audio (not a device)", |cancel| {
        media::run(&plan.audio_job(tools, Frame(0)).unwrap(), cancel)
    })
    .stdout;
    assert_numeric_pcm(&audio, purpose);
    assert_eq!(
        audio, expected_audio,
        "timeline PCM must match the pre-move reference decode"
    );
    drive(studio, "fresh public preview publication", |s| {
        s.preview.is_some() && s.preview_revision > preview_clear_revision
    });
    eprintln!(
        "{purpose}: fresh public preview revision={} > clear baseline={preview_clear_revision}",
        studio.preview_revision
    );
    assert_red(studio.preview.as_ref().unwrap(), "Studio public preview");
}

fn assert_missing(studio: &Studio) {
    assert!(
        matches!(renderer::compile(&studio.project, &studio.base_dir), Err(RenderError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound)
    );
}

#[test]
fn genuine_search_reconnects_av_audio_and_still_as_one_path_only_history_entry() {
    let tools = match Toolchain::discover() {
        Ok(tools) => tools,
        Err(media::MediaError::ToolUnavailable { tool }) => {
            eprintln!(
                "SKIP genuine_search_reconnects_av_audio_and_still_as_one_path_only_history_entry: external tool unavailable: {tool}; NOT a real-media PASS qualification"
            );
            return;
        }
        Err(e) => panic!("tool discovery failed: {e}"),
    };
    let version = ffmpeg(&tools, "real FFmpeg version", &["-version"], None);
    eprintln!(
        "{}",
        String::from_utf8_lossy(&version).lines().next().unwrap()
    );
    let scratch = Scratch::new();
    let root = scratch.0.clone();
    eprintln!(
        "genuine tools ffmpeg={} ffprobe={} scratch={}",
        tools.ffmpeg.display(),
        tools.ffprobe.display(),
        root.display()
    );
    let old_rel = [
        "media/unique red av.mkv",
        "media/unique tone audio.wav",
        "media/unique blue still.png",
    ]
    .map(PathBuf::from);
    let new_rel = old_rel
        .each_ref()
        .map(|p| PathBuf::from("search folder/nested").join(p.file_name().unwrap()));
    let originals = old_rel.each_ref().map(|p| root.join(p));
    let candidates = new_rel.each_ref().map(|p| root.join(p));
    fs::create_dir_all(originals[0].parent().unwrap()).unwrap();
    fs::create_dir_all(candidates[0].parent().unwrap()).unwrap();
    ffmpeg(
        &tools,
        "encode genuine red FFV1 and PCM tone AV",
        &[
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
        ],
        Some(&originals[0]),
    );
    ffmpeg(
        &tools,
        "encode genuine audio-only WAV",
        &[
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-c:a",
            "pcm_f32le",
        ],
        Some(&originals[1]),
    );
    ffmpeg(
        &tools,
        "encode genuine still PNG",
        &[
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=160x90:r=30",
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-c:v",
            "png",
        ],
        Some(&originals[2]),
    );
    let assets = originals.each_ref().map(|p| {
        bounded("actual ffprobe original metadata", |cancel| {
            media::probe_asset(p, &tools, cancel)
        })
    });
    let av_video = assets[0].video.as_ref().unwrap();
    assert_eq!((av_video.width, av_video.height), (160, 90));
    assert_eq!(av_video.frame_rate, Rate::new(30, 1).unwrap());
    assert!(assets[0].audio.is_some() && !assets[0].still_image);
    assert!(assets[1].audio.is_some() && assets[1].video.is_none() && !assets[1].still_image);
    assert!(assets[2].video.is_some() && assets[2].audio.is_none() && assets[2].still_image);
    assert_eq!(
        assets[2].duration_at(Rate::new(30, 1).unwrap()).unwrap(),
        Frame(150)
    );
    for (i, asset) in assets.iter().enumerate() {
        eprintln!("actual ffprobe class {i}: {asset:?}");
    }
    let source = AssetId::new("red-av").unwrap();
    let audio_id = AssetId::new("audio-tone").unwrap();
    let still_id = AssetId::new("blue-still").unwrap();
    let ids = [source.clone(), audio_id.clone(), still_id.clone()];
    let range = SourceRange {
        in_frame: SourceFrame::new(15, 2).unwrap(),
        out_frame: SourceFrame::new(45, 2).unwrap(),
    };
    let mut before = Project::default();
    before.profile.width = 160;
    before.profile.height = 90;
    before.profile.frame_rate = Rate::new(30, 1).unwrap();
    for i in 0..3 {
        let mut asset = assets[i].clone();
        asset.path = old_rel[i].clone();
        before.assets.insert(ids[i].clone(), asset);
    }
    before.source_ranges.insert(source.clone(), range);
    before.media_bins = vec![
        MediaBin {
            id: "takes".into(),
            name: "Red takes".into(),
        },
        MediaBin {
            id: "support".into(),
            name: "Tone and still".into(),
        },
    ];
    before.asset_bins.insert(source.clone(), "takes".into());
    before.asset_bins.insert(audio_id.clone(), "support".into());
    before.asset_bins.insert(still_id.clone(), "support".into());
    before.notes = "Genuine batch search preserves rational source bounds, three stream classes, bins, notes, and non-neutral volume".into();
    before.markers.push(Marker {
        at: Frame(7),
        label: "red center".into(),
    });
    let mut effects = Effects::neutral(Frame(15));
    effects.volume.value = -6000; // Non-neutral without obscuring the red pixels.
    before.tracks[0].clips.push(Clip {
        id: "foreground-red".into(),
        asset_id: source.clone(),
        start: Frame(0),
        in_frame: range.in_frame,
        out_frame: range.out_frame,
        speed: Rate::new(1, 1).unwrap(),
        effects,
    });
    before.tracks[1].clips.push(Clip {
        id: "audio-only-reference".into(),
        asset_id: audio_id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(15),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(15)),
    });
    // Hidden support still is referenced by a real clip without covering red.
    let mut still_track = Track::new("still-support", "Hidden blue still", TrackKind::Video);
    still_track.hidden = true;
    still_track.clips.push(Clip {
        id: "still-reference".into(),
        asset_id: still_id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(15),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(15)),
    });
    before.tracks.push(still_track);
    timeline::validate(&before).unwrap();
    assert_eq!(before.duration().unwrap(), Frame(15));
    // Independent direct native decode, not fake RGBA/probe evidence.
    let mut raw_args = vec![
        "-v".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        originals[0].as_os_str().to_owned(),
    ];
    raw_args.extend(
        [
            "-frames:v",
            "1",
            "-an",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ]
        .map(Into::into),
    );
    let raw = bounded("independent source red decode", |cancel| {
        media::run(
            &JobSpec {
                executable: tools.ffmpeg.clone(),
                args: raw_args,
            },
            cancel,
        )
    })
    .stdout;
    assert_red(
        &PreviewFrame {
            width: 160,
            height: 90,
            rgba: raw,
        },
        "independent original source decode",
    );
    let reference = renderer::compile(&before, &root).unwrap();
    let reference_image = bounded("pre-move real timeline red decode", |cancel| {
        renderer::preview(&reference, &tools, Frame(7), cancel)
    });
    assert_red(&reference_image, "pre-move real timeline decode");
    let reference_audio = bounded("pre-move reference timeline PCM", |cancel| {
        media::run(&reference.audio_job(&tools, Frame(0)).unwrap(), cancel)
    })
    .stdout;
    assert_numeric_pcm(&reference_audio, "pre-move reference timeline audio");
    drop(reference);
    let seed = root.join("seed.json");
    document_io::save_new(&seed, &before).unwrap();
    let seed_bytes = fs::read(&seed).unwrap();
    let frozen = originals.each_ref().map(|p| fs::read(p).unwrap());
    for i in 0..3 {
        assert!(!frozen[i].is_empty());
        fs::copy(&originals[i], &candidates[i]).unwrap();
        assert_eq!(fs::read(&candidates[i]).unwrap(), frozen[i]);
        fs::remove_file(&originals[i]).unwrap();
    }
    let mut after = before.clone();
    for i in 0..3 {
        after.assets.get_mut(&ids[i]).unwrap().path = new_rel[i].clone();
    }
    // Studio drops before Scratch even on assertion unwind.
    let mut studio = Studio::new(Some(tools.clone()), root.clone());
    studio.open(seed.clone());
    drive(&mut studio, "open genuine NEW JSON seed", |s| {
        s.document_path.is_some()
    });
    assert_eq!(studio.project, before);
    assert_eq!(studio.document_path, Some(seed.canonicalize().unwrap()));
    assert!(!studio.dirty && !studio.can_undo() && !studio.can_redo());
    let missing = studio.missing.clone();
    assert_eq!(missing.len(), 3);
    let expected_missing = originals
        .each_ref()
        .map(|p| {
            root.canonicalize()
                .unwrap()
                .join(p.strip_prefix(&root).unwrap())
        })
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        missing
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        expected_missing
    );
    assert_missing(&studio);
    drive(&mut studio, "missing-source preview finishes", |s| {
        s.status.starts_with("Error previewing:")
    });
    let selection = Some(Selection {
        track: "track-1".into(),
        clip: "foreground-red".into(),
    });
    studio.select(selection.clone());
    studio.seek(7);
    drive(&mut studio, "selected missing preview finishes", |s| {
        s.status.starts_with("Error previewing:")
    });
    assert!(
        studio.preview.is_none(),
        "missing-source preview must be empty before search"
    );
    let before_search_preview_revision = studio.preview_revision;
    // Acceptance clears once even while empty; only a later successful
    // publication can supply Some with a revision above this clear baseline.
    let search_preview_clear_revision = before_search_preview_revision.checked_add(1).unwrap();
    studio.relink_missing(root.join("search folder"));
    assert!(
        studio.missing_searching() && studio.relinking(),
        "must enqueue real serial-worker search"
    );
    drive(
        &mut studio,
        "three genuine candidate probes and batch acknowledgement",
        |s| !s.missing_searching(),
    );
    assert!(!studio.relinking());
    let report = studio
        .missing_search_report()
        .expect("successful public search report");
    assert_eq!(
        (
            report.matched,
            report.ambiguous,
            report.not_found,
            report.incompatible,
            report.skipped_links
        ),
        (3, 0, 0, 0, 0)
    );
    eprintln!("actual batch report: {report:?}");
    assert_eq!(
        studio.project, after,
        "full Project equals exact three-path-only clone"
    );
    assert_eq!(studio.selected, selection);
    assert_eq!(studio.playhead, 7);
    assert!(studio.missing.is_empty());
    assert!(studio.dirty && studio.can_undo() && !studio.can_redo());
    check_decodes(
        &mut studio,
        &tools,
        &candidates,
        &reference_audio,
        search_preview_clear_revision,
        "after search match",
    );
    studio.undo();
    assert!(
        studio.preview.is_none(),
        "Undo must clear the cached red preview immediately"
    );
    assert_eq!(studio.project, before);
    assert_eq!(
        studio.missing, missing,
        "Undo restores historical diagnostics"
    );
    assert!(
        !studio.dirty && !studio.can_undo() && studio.can_redo(),
        "one Undo reverts all three changes"
    );
    assert!(
        studio.missing_search_report().is_none(),
        "search report is transient, not history"
    );
    assert_eq!(studio.selected, selection);
    assert_eq!(studio.playhead, 7);
    assert_missing(&studio);
    drive(&mut studio, "Undo missing preview finishes", |s| {
        s.status.starts_with("Error previewing:")
    });
    assert!(
        studio.preview.is_none(),
        "missing-source error must not retain a cached preview"
    );
    let before_redo_preview_revision = studio.preview_revision;
    studio.redo();
    assert!(
        studio.preview.is_none(),
        "Redo must begin with an empty public preview"
    );
    assert!(
        studio.preview_revision > before_redo_preview_revision,
        "Redo must invalidate the empty preview"
    );
    let redo_preview_clear_revision = studio.preview_revision;
    assert_eq!(studio.project, after);
    assert!(studio.missing.is_empty());
    assert!(studio.dirty && studio.can_undo() && !studio.can_redo());
    assert!(studio.missing_search_report().is_none());
    assert_eq!(studio.selected, selection);
    assert_eq!(studio.playhead, 7);
    check_decodes(
        &mut studio,
        &tools,
        &candidates,
        &reference_audio,
        redo_preview_clear_revision,
        "after Redo",
    );
    assert_eq!(
        fs::read(&seed).unwrap(),
        seed_bytes,
        "JSON seed bytes immutable"
    );
    for i in 0..3 {
        assert_eq!(
            fs::read(&candidates[i]).unwrap(),
            frozen[i],
            "candidate source bytes immutable"
        );
        assert!(!originals[i].exists(), "missing original never recreated");
    }
    drop(studio);
    drop(scratch);
    assert!(!root.exists(), "private scratch removed by Drop");
    eprintln!(
        "REAL_MEDIA_QUALIFIED: genuine search/preview/audio decode/Undo/Redo/immutability; private scratch removed: {}",
        root.display()
    );
}
