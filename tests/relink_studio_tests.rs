//! Independent public-controller contracts. Uses the actual serial worker and a
//! native sidecar-driven probe, never tool discovery, devices, or media decoders.
use shotcut::{
    document_io,
    media::{self, Toolchain},
    studio::{Selection, Studio},
    timeline::*,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
fn id(s: &str) -> AssetId {
    AssetId::new(s).unwrap()
}
fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("target/relink-contract-tests")
}
fn tools() -> Toolchain {
    static EXECUTABLE: OnceLock<PathBuf> = OnceLock::new();
    let executable = EXECUTABLE
        .get_or_init(|| {
            // Process-lifetime shared root: no individual Scratch ever deletes it.
            let root = suite().join(format!("native-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let exe = root.join(if cfg!(windows) { "probe.exe" } else { "probe" });
            let output = Command::new("rustc")
                .arg("--edition=2024")
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/relink_probe.rs"))
                .arg("-o")
                .arg(&exe)
                .output()
                .expect("compile native contract probe");
            assert!(
                output.status.success(),
                "probe compile: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            exe
        })
        .clone();
    Toolchain {
        ffmpeg: executable.clone(),
        ffprobe: executable,
    }
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        fs::create_dir_all(suite()).unwrap();
        loop {
            let root = suite().join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    fs::create_dir(root.join("media")).unwrap();
                    return Self(root);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("scratch: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn resolved(&self, name: &str) -> PathBuf {
        self.0.canonicalize().unwrap().join(name)
    }
    fn source(&self, name: &str, json: &str, blocked: bool) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"regular probe stand-in; not decoded media").unwrap();
        fs::write(path.with_extension("json"), json).unwrap();
        if blocked {
            fs::write(path.with_extension("block"), b"block").unwrap();
        }
        path
    }
    fn open(&self, p: &Project) -> Studio {
        self.open_with(p, Some(tools()))
    }
    fn open_with(&self, p: &Project, tools: Option<Toolchain>) -> Studio {
        let path = self.path("original.json");
        document_io::save_new(&path, p).unwrap();
        let mut s = Studio::new(tools, self.0.clone());
        s.open(path);
        drive(&mut s, "open baseline", |s| s.document_path.is_some());
        assert_eq!(&s.project, p);
        assert!(!s.dirty && !s.can_undo() && !s.can_redo());
        s
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fn release(root: &Path) {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        release(&path);
                    } else if path.extension().is_some_and(|s| s == "block") {
                        let _ = fs::write(path.with_extension("release"), b"cleanup");
                    }
                }
            }
        }
        release(&self.0);
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("contract scratch cleanup failed: {}", self.0.display());
    }
}
fn drive(s: &mut Studio, purpose: &str, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        s.poll();
        if ready(s) {
            return;
        }
        assert!(Instant::now() < deadline, "{purpose}: {}", s.status);
        thread::sleep(Duration::from_millis(5));
    }
}
fn started(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.with_extension("started").is_file() {
        assert!(
            Instant::now() < deadline,
            "probe did not start: {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(5));
    }
}
fn finish(s: &mut Studio) {
    drive(s, "terminal relink acknowledgement", |s| !s.relinking());
}
fn av() -> String {
    r#"{"streams":[{"index":2,"codec_type":"video","width":1280,"height":720,"avg_frame_rate":"24/1","time_base":"1/24000","start_pts":-1000,"nb_frames":"240"},{"index":3,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":-17,"duration_ts":480000}],"format":{"format_name":"mov,mp4"}}"#.into()
}
fn audio(samples: i64) -> String {
    format!(
        r#"{{"streams":[{{"index":3,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":-17,"duration_ts":{samples}}}],"format":{{"format_name":"wav"}}}}"#
    )
}
fn image() -> String {
    r#"{"streams":[{"index":2,"codec_type":"video","width":1280,"height":720,"avg_frame_rate":"0/0","time_base":"1/24000","start_pts":0}],"format":{"format_name":"png_pipe"}}"#.into()
}
fn asset(json: &str, path: &str) -> Asset {
    media::parse_asset_json(json.as_bytes(), Path::new(path)).unwrap()
}
fn simple(json: &str, path: &str) -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(24, 1).unwrap();
    p.assets.insert(id("selected"), asset(json, path));
    p
}
fn populated() -> Project {
    let mut p = simple(&av(), "media/old.mp4");
    p.assets
        .insert(id("duplicate"), p.assets[&id("selected")].clone());
    p.assets
        .insert(id("unrelated"), asset(&av(), "media/sentinel.mp4"));
    p.media_bins = vec![
        MediaBin {
            id: "bin-a".into(),
            name: "First".into(),
        },
        MediaBin {
            id: "bin-b".into(),
            name: "Second".into(),
        },
    ];
    p.asset_bins.insert(id("selected"), "bin-b".into());
    p.source_ranges.insert(
        id("selected"),
        SourceRange {
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(92, 2).unwrap(),
        },
    );
    p.notes = "exact rational source ranges".into();
    p.tracks[0].clips = vec![
        Clip {
            id: "clip-a".into(),
            asset_id: id("selected"),
            start: Frame(7),
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(91, 2).unwrap(),
            speed: Rate::new(3, 2).unwrap(),
            effects: Effects::neutral(Frame(30)),
        },
        Clip {
            id: "clip-b".into(),
            asset_id: id("selected"),
            start: Frame(50),
            in_frame: SourceFrame::new(101, 3).unwrap(),
            out_frame: SourceFrame::new(201, 3).unwrap(),
            speed: Rate::new(2, 3).unwrap(),
            effects: Effects::neutral(Frame(50)),
        },
    ];
    validate(&p).unwrap();
    p
}
#[derive(Debug, PartialEq)]
struct Observation {
    project: Project,
    missing: Vec<PathBuf>,
    stamp: (u64, u64),
    dirty: bool,
    undo: bool,
    redo: bool,
    selection: Option<Selection>,
    track: String,
    playhead: i64,
}
fn observe(s: &Studio) -> Observation {
    Observation {
        project: s.project.clone(),
        missing: s.missing.clone(),
        stamp: s.gesture_stamp(),
        dirty: s.dirty,
        undo: s.can_undo(),
        redo: s.can_redo(),
        selection: s.selected.clone(),
        track: s.selected_track.clone(),
        playhead: s.playhead,
    }
}

#[test]
fn exact_path_only_all_references_and_historical_missing_undo_redo() {
    let d = Scratch::new();
    d.source("media/sentinel.mp4", &av(), false);
    let replacement = d.source("media/replacement & Ic.mp4", &av(), true);
    let p = populated();
    let mut s = d.open(&p);
    assert_eq!(
        s.missing,
        vec![d.resolved("media/old.mp4"), d.resolved("media/old.mp4")]
    );
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: "clip-a".into(),
    }));
    s.seek(23);
    let stamp = s.gesture_stamp();
    let old_missing = s.missing.clone();
    s.relink(id("selected"), replacement.clone());
    started(&replacement);
    // Selection/seek are UI-only: neither cancel nor retarget the captured ID.
    s.select(None);
    s.seek(29);
    assert!(s.relinking());
    fs::write(replacement.with_extension("release"), b"go").unwrap();
    finish(&mut s);
    let mut expected = p.clone();
    expected.assets.get_mut(&id("selected")).unwrap().path = "media/replacement & Ic.mp4".into();
    assert_eq!(s.project, expected);
    assert_eq!(s.project.tracks[0].clips[0].end().unwrap(), Frame(37));
    assert_eq!(s.project.tracks[0].clips[1].end().unwrap(), Frame(100));
    assert_eq!(s.project.duration().unwrap(), Frame(100));
    assert_eq!(s.gesture_stamp(), (stamp.0, stamp.1 + 1));
    assert!(s.dirty && s.can_undo() && !s.can_redo());
    assert_eq!(s.selected, None);
    assert_eq!(s.playhead, 29);
    assert_eq!(s.missing, vec![d.resolved("media/old.mp4")]);
    let accepted_missing = s.missing.clone();
    // Diagnostics are historical observations, not live scans on Undo/Redo.
    d.source("media/old.mp4", &av(), false);
    fs::remove_file(&replacement).unwrap();
    s.undo();
    assert_eq!(s.project, p);
    assert_eq!(s.missing, old_missing);
    assert!(!s.dirty && !s.can_undo() && s.can_redo());
    s.redo();
    assert_eq!(s.project, expected);
    assert_eq!(s.missing, accepted_missing);
    assert!(s.dirty && s.can_undo() && !s.can_redo());
}

#[test]
fn present_old_source_noop_then_new_save_roundtrip_never_writes_inputs() {
    let d = Scratch::new();
    let old = d.source("media/old.mp4", &av(), false);
    let replacement = d.source("media/new.mp4", &av(), false);
    let sentinel = d.source("media/sentinel.mp4", &av(), false);
    let p = simple(&av(), "media/old.mp4");
    let mut s = d.open(&p);
    let paths = [
        d.path("original.json"),
        old.clone(),
        replacement.clone(),
        sentinel,
    ];
    let bytes: Vec<_> = paths.iter().map(|p| fs::read(p).unwrap()).collect();
    let before = observe(&s);
    s.relink(id("selected"), old.clone());
    finish(&mut s);
    assert_eq!(observe(&s), before, "same canonical source is a no-op");
    assert!(
        old.with_extension("started").is_file(),
        "no-op must actually probe matching metadata"
    );
    assert_eq!(s.status, "Source reconnected");
    fs::remove_file(old.with_extension("started")).unwrap();
    s.relink(id("selected"), "media/old.mp4".into());
    finish(&mut s);
    assert!(
        old.with_extension("started").is_file(),
        "relative no-op must launch a fresh metadata probe"
    );
    assert_eq!(observe(&s), before, "relative same-source no-op");
    assert_eq!(s.status, "Source reconnected");
    s.relink(id("selected"), "media/new.mp4".into());
    finish(&mut s);
    let mut expected = p;
    expected.assets.get_mut(&id("selected")).unwrap().path = "media/new.mp4".into();
    assert_eq!(s.project, expected);
    s.save(d.path("roundtrip.json"));
    drive(&mut s, "save new", |s| !s.saving);
    assert_eq!(
        document_io::load(&d.path("roundtrip.json")).unwrap().0,
        expected
    );
    assert!(!s.dirty);
    s.save(d.path("original.json"));
    drive(&mut s, "reject existing save", |s| !s.saving);
    s.save(replacement);
    drive(&mut s, "reject source destination", |s| !s.saving);
    assert_eq!(s.document_path, Some(d.resolved("roundtrip.json")));
    for (path, bytes) in paths.iter().zip(bytes) {
        assert_eq!(fs::read(path).unwrap(), bytes, "{} changed", path.display());
    }
}

#[test]
fn strict_modeled_metadata_classes_and_one_audio_sample_are_rejected_atomically() {
    let mut cases: Vec<(String, String, String, String)> = vec![];
    for (label, from, to) in [
        ("shorter", "\"240\"", "\"239\""),
        ("longer", "\"240\"", "\"241\""),
        ("video index", "\"index\":2", "\"index\":4"),
        ("geometry", "1280", "1278"),
        ("fps", "24/1", "25/1"),
        ("video clock", "1/24000", "1/48000"),
        ("video offset", "-1000", "-999"),
        ("audio index", "\"index\":3", "\"index\":5"),
        ("codec", "pcm_s16le", "aac"),
        ("sample rate", "\"48000\"", "\"44100\""),
        ("channels", "\"channels\":2", "\"channels\":1"),
        ("audio clock", "1/48000", "1/96000"),
        ("audio offset", "-17", "-16"),
    ] {
        cases.push((label.into(), av(), av().replace(from, to), "mp4".into()));
    }
    let mut no_audio: serde_json::Value = serde_json::from_str(&av()).unwrap();
    no_audio["streams"].as_array_mut().unwrap().remove(1);
    cases.push((
        "audio presence".into(),
        av(),
        no_audio.to_string(),
        "mp4".into(),
    ));
    cases.push(("video presence".into(), av(), audio(6001), "mp4".into()));
    cases.push(("one sample".into(), audio(6001), audio(6002), "wav".into()));
    cases.push((
        "still/video classification".into(),
        image(),
        av(),
        "mp4".into(),
    ));
    cases.push(("malformed".into(), av(), "not JSON".into(), "mp4".into()));
    cases.push((
        "empty streams".into(),
        av(),
        r#"{"streams":[],"format":{}}"#.into(),
        "mp4".into(),
    ));
    assert_eq!(
        asset(&audio(6001), "old.wav")
            .duration_at(Rate::new(24, 1).unwrap())
            .unwrap(),
        asset(&audio(6002), "new.wav")
            .duration_at(Rate::new(24, 1).unwrap())
            .unwrap()
    );
    for (label, original, candidate, ext) in cases {
        let d = Scratch::new();
        let p = simple(
            &original,
            if original == image() {
                "media/old.png"
            } else if ext == "wav" {
                "media/old.wav"
            } else {
                "media/old.mp4"
            },
        );
        let path = d.source(&format!("media/candidate.{ext}"), &candidate, false);
        let mut s = d.open(&p);
        let before = observe(&s);
        s.relink(id("selected"), path.clone());
        finish(&mut s);
        assert_eq!(observe(&s), before, "{label}");
        assert!(
            s.status.contains("Cannot reconnect source:"),
            "{label}: {}",
            s.status
        );
        if label != "malformed" && label != "empty streams" {
            assert!(s.status.contains("incompatible"), "{label}: {}", s.status);
        } else {
            assert!(
                path.with_extension("started").is_file(),
                "{label}: parser rejection must follow an actual probe"
            );
            if label == "malformed" {
                assert!(
                    s.status.contains("invalid ffprobe JSON:")
                        && s.status.contains("line 1 column"),
                    "{label}: expected JSON parser reason and source location: {}",
                    s.status
                );
            } else {
                assert!(
                    s.status
                        .contains("invalid media metadata: no video or audio stream"),
                    "{label}: expected no-stream parser reason: {}",
                    s.status
                );
            }
        }
    }
    // Attached artwork is ignored, not a timed video classification.
    let mut artwork: serde_json::Value = serde_json::from_str(&audio(6001)).unwrap();
    artwork["streams"].as_array_mut().unwrap().insert(
        0,
        serde_json::json!({"index":0,"codec_type":"video","disposition":{"attached_pic":1}}),
    );
    assert_eq!(
        asset(&artwork.to_string(), "old.wav"),
        asset(&audio(6001), "old.wav")
    );
    let still = asset(&image(), "old.png");
    assert!(still.still_image);
    assert_eq!(still.duration, Frame(150));
    assert_eq!(still.duration_rate, Rate::new(30, 1).unwrap());
}

#[test]
fn invalid_paths_and_detectable_post_probe_file_changes_are_atomic() {
    let d = Scratch::new();
    let outside = d.source("outside.mp4", &av(), false);
    fs::create_dir(d.path("base")).unwrap();
    let mut s = Studio::new(Some(tools()), d.path("base"));
    // Establish the baseline through the same public load path as other tests.
    let p = simple(&av(), "old.mp4");
    document_io::save_new(&d.path("base/original.json"), &p).unwrap();
    s.open(d.path("base/original.json"));
    drive(&mut s, "open path baseline", |s| s.document_path.is_some());
    let before = observe(&s);
    for path in [
        outside,
        "../outside.mp4".into(),
        "..\\outside.mp4".into(),
        "https://host/source.mp4".into(),
        "source.mp4:ads".into(),
        "\\\\server\\share\\source.mp4".into(),
        "\\\\?\\GLOBALROOT\\Device\\file".into(),
        d.path("base/missing.mp4"),
        d.path("base"),
    ] {
        s.relink(id("selected"), path.clone());
        finish(&mut s);
        assert_eq!(observe(&s), before, "invalid {}", path.display());
        assert!(
            s.status.contains("Cannot reconnect source:"),
            "{}",
            s.status
        );
    }
    for mutate in [false, true] {
        let path = d.source(
            if mutate {
                "base/stat.mp4"
            } else {
                "base/deleted.mp4"
            },
            &av(),
            true,
        );
        s.relink(id("selected"), path.clone());
        started(&path);
        if mutate {
            fs::write(&path, b"changed file length after the probe began").unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        fs::write(path.with_extension("release"), b"go").unwrap();
        finish(&mut s);
        assert_eq!(observe(&s), before, "post-probe mutation accepted");
        assert!(
            s.status.contains("Cannot reconnect source:"),
            "{}",
            s.status
        );
    }
}

#[test]
fn unknown_asset_no_tools_and_probe_failure_clear_pending_for_retry() {
    let d = Scratch::new();
    let path = d.source("media/new.mp4", &av(), false);
    let p = simple(&av(), "media/old.mp4");
    let unavailable_fixture = Scratch::new();
    let mut unavailable = unavailable_fixture.open_with(&p, None);
    let before = observe(&unavailable);
    for _ in 0..2 {
        unavailable.relink(id("selected"), path.clone());
        assert!(!unavailable.relinking());
        assert_eq!(observe(&unavailable), before);
    }
    let mut s = d.open(&p);
    let before = observe(&s);
    s.relink(id("not-present"), path.clone());
    assert!(!s.relinking());
    assert_eq!(observe(&s), before);
    fs::write(path.with_extension("fail"), b"fail").unwrap();
    s.relink(id("selected"), path.clone());
    finish(&mut s);
    assert_eq!(observe(&s), before);
    assert!(
        s.status.contains("Cannot reconnect source:"),
        "{}",
        s.status
    );
    fs::remove_file(path.with_extension("fail")).unwrap();
    s.relink(id("selected"), path);
    finish(&mut s);
    assert_eq!(
        s.project.assets[&id("selected")].path,
        PathBuf::from("media/new.mp4")
    );
}

#[test]
fn new_cancels_active_relink_and_queued_old_work_without_release() {
    let d = Scratch::new();
    let path = d.source("media/blocked.mp4", &av(), true);
    let queued = d.source("queued-old.wav", &audio(6001), false);
    d.source("fast.wav", &audio(6001), false);
    let mut s = d.open(&simple(&av(), "media/old.mp4"));
    s.relink(id("selected"), path.clone());
    started(&path);
    s.import(queued.clone());
    s.new_project();
    assert!(!s.relinking());
    s.save(d.path("fresh.json"));
    drive(&mut s, "New must free serial worker for save", |s| {
        !s.saving
    });
    assert_eq!(
        document_io::load(&d.path("fresh.json")).unwrap().0,
        Project::default()
    );
    s.import(d.path("fast.wav"));
    drive(&mut s, "fast import after New", |s| {
        s.project.assets.len() == 1
    });
    assert_eq!(
        s.project.assets.values().next().unwrap().path,
        PathBuf::from("fast.wav")
    );
    assert!(!path.with_extension("release").exists());
    assert!(!queued.with_extension("started").exists());
}

#[test]
fn open_cancels_active_relink_even_with_identical_asset_id_without_release() {
    let d = Scratch::new();
    let path = d.source("media/blocked.mp4", &av(), true);
    let queued = d.source("queued-old.wav", &audio(6001), false);
    d.source("fast.wav", &audio(6001), false);
    let p = simple(&av(), "media/old.mp4");
    let mut opened = p.clone();
    opened.notes = "authoritative opened document".into();
    document_io::save_new(&d.path("opened.json"), &opened).unwrap();
    let mut s = d.open(&p);
    s.relink(id("selected"), path.clone());
    started(&path);
    s.import(queued.clone());
    s.open(d.path("opened.json"));
    assert!(!s.relinking());
    drive(&mut s, "Open must free serial worker", |s| {
        s.document_path.as_ref() == Some(&d.resolved("opened.json"))
    });
    assert_eq!(s.project, opened);
    assert_eq!(s.base_dir, d.0.canonicalize().unwrap());
    assert_eq!(s.missing, vec![d.resolved("media/old.mp4")]);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    s.import(d.path("fast.wav"));
    drive(&mut s, "fast import after Open", |s| {
        s.project.assets.len() == 2
    });
    assert_eq!(
        s.project.assets[&id("selected")].path,
        PathBuf::from("media/old.mp4")
    );
    assert!(!path.with_extension("release").exists());
    assert!(!queued.with_extension("started").exists());
}

#[test]
fn edits_and_undo_aba_cancel_immediately_pending_guards_and_retry() {
    for aba in [false, true] {
        let d = Scratch::new();
        let path = d.source("media/blocked.mp4", &av(), true);
        let retry = d.source("media/retry.mp4", &av(), false);
        let duplicate = d.source("media/duplicate.mp4", &av(), false);
        let p = simple(&av(), "media/old.mp4");
        let mut s = d.open(&p);
        let stamp = s.gesture_stamp();
        s.relink(id("selected"), path.clone());
        started(&path);
        s.save(d.path("forbidden.json"));
        assert!(!s.saving && !d.path("forbidden.json").exists());
        s.export(d.path("forbidden.mp4"));
        assert!(!s.exporting && s.jobs.is_empty());
        s.relink(id("selected"), duplicate.clone());
        assert!(s.relinking());
        assert!(!duplicate.with_extension("started").exists());
        s.edit(Edit::SetNotes {
            notes: "new revision".into(),
        });
        assert!(
            !s.relinking(),
            "changed() must remove pending synchronously"
        );
        if aba {
            s.undo();
            assert_eq!(s.project, p);
            assert_ne!(s.gesture_stamp(), stamp);
        }
        let current = s.project.clone();
        // No release: a retry is proof that cancellation killed the old native
        // child and freed the real serial worker, not only discarded its reply.
        s.relink(id("selected"), retry);
        finish(&mut s);
        let mut expected = current;
        expected.assets.get_mut(&id("selected")).unwrap().path = "media/retry.mp4".into();
        assert_eq!(s.project, expected);
        assert!(!path.with_extension("release").exists());
        assert!(!duplicate.with_extension("started").exists());
        assert!(!d.path("forbidden.json").exists() && !d.path("forbidden.mp4").exists());
    }
}
