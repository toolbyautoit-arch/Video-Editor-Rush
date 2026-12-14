//! Independent public-controller contracts for the native serial missing-media worker.
//! The native helper consumes actual parser JSON sidecars; these are metadata stand-ins,
//! not decoded media and not evidence of playback or image quality.
use shotcut::{
    document_io,
    media::{self, Toolchain},
    studio::{MissingSearchReport, Selection, Studio},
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("target/missing-search-contract-tests")
}
fn tools() -> Toolchain {
    static EXECUTABLE: OnceLock<PathBuf> = OnceLock::new();
    let exe = EXECUTABLE
        .get_or_init(|| {
            let root = suite().join(format!("native-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let exe = root.join(if cfg!(windows) { "probe.exe" } else { "probe" });
            let output = Command::new("rustc")
                .arg("--edition=2024")
                .arg(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/support/missing_search_probe.rs"),
                )
                .arg("-o")
                .arg(&exe)
                .output()
                .expect("compile native missing-search probe");
            assert!(
                output.status.success(),
                "probe compile: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            exe
        })
        .clone();
    Toolchain {
        ffmpeg: exe.clone(),
        ffprobe: exe,
    }
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        fs::create_dir_all(suite()).unwrap();
        loop {
            let path = suite().join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("scratch: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn source(&self, name: &str, json: &str, blocked: bool) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"regular sidecar-probe stand-in; not decoded media").unwrap();
        fs::write(path.with_extension("json"), json).unwrap();
        if blocked {
            fs::write(path.with_extension("block"), b"block").unwrap();
        }
        path
    }
    fn open(&self, p: &Project) -> Studio {
        let file = self.path("original.json");
        document_io::save_new(&file, p).unwrap();
        let mut studio = Studio::new(Some(tools()), self.0.clone());
        studio.open(file);
        drive(&mut studio, "open baseline", |s| s.document_path.is_some());
        assert_eq!(studio.project, *p);
        assert!(!studio.dirty && !studio.can_undo() && !studio.can_redo());
        studio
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
                    } else if path.extension().is_some_and(|e| e == "block") {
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
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
        eprintln!(
            "missing-search scratch cleanup failed: {}",
            self.0.display()
        );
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
            "native probe did not start: {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(5));
    }
}
#[cfg(windows)]
mod child_witness {
    use std::{
        ffi::c_void,
        fs, io,
        path::Path,
        thread,
        time::{Duration, Instant},
    };

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const WAIT_FAILED: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "OpenProcess"]
        fn open_process(access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
        #[link_name = "WaitForSingleObject"]
        fn wait_for_single_object(handle: *mut c_void, milliseconds: u32) -> u32;
        #[link_name = "CloseHandle"]
        fn close_handle(handle: *mut c_void) -> i32;
    }

    pub struct ChildWitness {
        handle: *mut c_void,
        pid: u32,
    }
    impl ChildWitness {
        pub fn open_blocked(path: &Path) -> Self {
            let marker = path.with_extension("started");
            let deadline = Instant::now() + Duration::from_secs(5);
            let pid = loop {
                let text = fs::read_to_string(&marker).expect("read native child PID marker");
                // The helper creates the file before writeln completes; require
                // its final newline rather than parsing an empty/partial PID.
                if text.ends_with('\n') {
                    break text.trim().parse::<u32>().expect("native child PID marker");
                }
                assert!(
                    Instant::now() < deadline,
                    "incomplete PID marker: {}",
                    marker.display()
                );
                thread::sleep(Duration::from_millis(5));
            };
            // SAFETY: Win32 DWORD/BOOL arguments, no inherited handle; null is
            // checked before wrapping the owned process handle.
            let handle =
                unsafe { open_process(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            assert!(
                !handle.is_null(),
                "OpenProcess({pid}): {}",
                io::Error::last_os_error()
            );
            let witness = Self { handle, pid };
            assert_eq!(
                witness.wait(0),
                WAIT_TIMEOUT,
                "child {pid} must be alive before cancellation"
            );
            eprintln!("WINDOWS_CHILD_IDENTITY_ALIVE pid={pid}");
            witness
        }

        fn wait(&self, milliseconds: u32) -> u32 {
            // SAFETY: this owned handle stays open until Drop, has SYNCHRONIZE
            // access, and is never closed or replaced while this method runs.
            let result = unsafe { wait_for_single_object(self.handle, milliseconds) };
            assert_ne!(
                result,
                WAIT_FAILED,
                "WaitForSingleObject({}): {}",
                self.pid,
                io::Error::last_os_error()
            );
            result
        }

        pub fn assert_terminated(&self) {
            // Retaining the original handle pins process identity even if its
            // numeric PID is reused. This proves termination, not OS reaping.
            assert_eq!(
                self.wait(3000),
                WAIT_OBJECT_0,
                "cancelled child {} remained alive after worker recovery",
                self.pid
            );
            eprintln!(
                "WINDOWS_CHILD_IDENTITY_TERMINATED pid={} wait_limit_ms=3000",
                self.pid
            );
        }
    }
    impl Drop for ChildWitness {
        fn drop(&mut self) {
            // SAFETY: sole ownership of a non-null OpenProcess handle; Drop
            // closes it once, including when an assertion unwinds.
            let closed = unsafe { close_handle(self.handle) };
            if closed == 0 {
                let error = io::Error::last_os_error();
                if thread::panicking() {
                    eprintln!("CloseHandle({}) during unwind: {error}", self.pid);
                } else {
                    panic!("CloseHandle({}): {error}", self.pid);
                }
            }
        }
    }
}

fn terminal(s: &mut Studio, report: bool) {
    drive(s, "terminal missing-search acknowledgement", |s| {
        !s.missing_searching() && (!report || s.missing_search_report().is_some())
    });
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
fn add_missing(p: &mut Project, asset_id: &str, json: &str, path: &str) {
    p.assets.insert(id(asset_id), asset(json, path));
}
fn freeze_inputs(document: PathBuf, sources: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut paths = vec![document];
    for source in sources {
        paths.push(source.clone());
        paths.push(source.with_extension("json"));
        if source.with_extension("block").exists() {
            paths.push(source.with_extension("block"));
        }
    }
    paths
        .into_iter()
        .map(|p| {
            let bytes = fs::read(&p).unwrap();
            (p, bytes)
        })
        .collect()
}
fn unchanged(inputs: &[(PathBuf, Vec<u8>)]) {
    for (path, before) in inputs {
        assert_eq!(
            fs::read(path).unwrap(),
            *before,
            "input changed: {}",
            path.display()
        );
    }
}
fn probed_once(path: &Path) {
    assert_eq!(
        fs::read_to_string(path.with_extension("invocations"))
            .unwrap()
            .trim(),
        "1",
        "each unique candidate is probed only once: {}",
        path.display()
    );
    assert_eq!(
        fs::read_to_string(path.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
}

#[test]
fn mixed_search_commits_paths_only_with_exact_counts_duplicates_and_one_historical_undo() {
    let d = Scratch::new();
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(24, 1).unwrap();
    add_missing(&mut p, "av-a", &av(), "gone/clip.mp4");
    add_missing(&mut p, "av-b", &av(), "gone/clip.mp4");
    add_missing(&mut p, "audio", &audio(6001), "gone/sound.wav");
    add_missing(&mut p, "still", &image(), "gone/poster.png");
    add_missing(&mut p, "ambiguous", &av(), "gone/take.mp4");
    add_missing(&mut p, "not-found", &av(), "gone/absent.mp4");
    add_missing(&mut p, "incompatible", &audio(6001), "gone/mismatch.wav");
    // Preserve representative non-path project data through the single transaction.
    p.media_bins = vec![MediaBin {
        id: "bin-main".into(),
        name: "Main".into(),
    }];
    p.asset_bins.insert(id("av-a"), "bin-main".into());
    p.source_ranges.insert(
        id("av-a"),
        SourceRange {
            in_frame: SourceFrame::new(1, 2).unwrap(),
            out_frame: SourceFrame::new(101, 2).unwrap(),
        },
    );
    p.notes = "preserve editorial notes".into();
    p.markers.push(Marker {
        at: Frame(8),
        label: "keep marker".into(),
    });
    p.tracks[0].clips.push(Clip {
        id: "clip-av".into(),
        asset_id: id("av-a"),
        start: Frame(3),
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(91, 2).unwrap(),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(45)),
    });
    p.tracks[0].clips[0].effects.volume.value = -6000;
    p.subtitle_tracks.push(SubtitleTrack {
        id: "captions".into(),
        name: "Captions".into(),
        hidden: false,
        locked: false,
        cues: vec![SubtitleCue {
            id: "cue-1".into(),
            start: Frame(4),
            end: Frame(12),
            text: "unchanged subtitle".into(),
            style: TextStyle::default(),
        }],
    });
    validate(&p).unwrap();
    assert_eq!(p.assets[&id("still")].duration, Frame(150));
    assert_eq!(
        p.assets[&id("still")].duration_rate,
        Rate::new(30, 1).unwrap()
    );
    assert!(p.assets[&id("still")].still_image);
    assert!(p.assets[&id("audio")].video.is_none());
    assert_eq!(
        asset(&audio(6001), "old.wav")
            .duration_at(p.profile.frame_rate)
            .unwrap(),
        asset(&audio(6002), "new.wav")
            .duration_at(p.profile.frame_rate)
            .unwrap(),
        "one audio sample mismatch is stricter than equal project-grid duration"
    );
    let found_av = d.source("search folder/clip.mp4", &av(), false);
    let found_audio = d.source("search folder/sound.wav", &audio(6001), false);
    let found_still = d.source("search folder/poster.png", &image(), false);
    let ambiguous_a = d.source("search folder/a/take.mp4", &av(), false);
    let ambiguous_b = d.source(
        "search folder/b/take.mp4",
        &av().replace("1280", "1278"),
        false,
    );
    let incompatible = d.source("search folder/mismatch.wav", &audio(6002), false);
    let sentinel = d.source("search folder/sentinel.dat", "{}", false);
    let mut s = d.open(&p);
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: "clip-av".into(),
    }));
    s.seek(17);
    let selected = s.selected.clone();
    let playhead = s.playhead;
    let inputs = freeze_inputs(
        d.path("original.json"),
        &[
            found_av.clone(),
            found_audio.clone(),
            found_still.clone(),
            ambiguous_a.clone(),
            ambiguous_b.clone(),
            incompatible.clone(),
            sentinel,
        ],
    );
    let old_missing = s.missing.clone();
    let stamp = s.gesture_stamp();

    s.relink_missing(d.path("search folder"));
    assert!(s.missing_searching() && s.relinking());
    terminal(&mut s, true);
    let expected_report = MissingSearchReport {
        matched: 4,
        ambiguous: 1,
        not_found: 1,
        incompatible: 1,
        skipped_links: 0,
    };
    assert_eq!(s.missing_search_report(), Some(&expected_report));
    let mut expected = p.clone();
    expected.assets.get_mut(&id("av-a")).unwrap().path = PathBuf::from("search folder/clip.mp4");
    expected.assets.get_mut(&id("av-b")).unwrap().path = PathBuf::from("search folder/clip.mp4");
    expected.assets.get_mut(&id("audio")).unwrap().path = PathBuf::from("search folder/sound.wav");
    expected.assets.get_mut(&id("still")).unwrap().path = PathBuf::from("search folder/poster.png");
    assert_eq!(
        s.project, expected,
        "search may alter only eligible Asset.path values"
    );
    assert_eq!(
        s.project.assets[&id("av-a")].path,
        s.project.assets[&id("av-b")].path,
        "same candidate updates both distinct IDs without merging them"
    );
    assert_eq!(s.selected, selected);
    assert_eq!(s.playhead, playhead);
    assert!(s.dirty && s.can_undo() && !s.can_redo());
    assert_eq!(
        s.gesture_stamp(),
        (stamp.0, stamp.1 + 1),
        "all matched paths commit exactly one document revision"
    );
    assert!(found_av.with_extension("started").is_file());
    assert!(found_audio.with_extension("started").is_file());
    assert!(found_still.with_extension("started").is_file());
    assert!(
        !ambiguous_a.with_extension("started").exists()
            && !ambiguous_b.with_extension("started").exists(),
        "ambiguous candidates must not be probed"
    );
    assert!(incompatible.with_extension("started").is_file());
    assert!(!d.path("search folder/sentinel.started").exists());
    for path in [&found_av, &found_audio, &found_still, &incompatible] {
        probed_once(path);
    }
    unchanged(&inputs);
    let accepted_missing = s.missing.clone();
    // Deliberately change the live filesystem after all worker immutability checks.
    // Undo/Redo must restore diagnostic snapshots, not rediagnose today's files.
    d.source("gone/clip.mp4", &av(), false);
    s.undo();
    assert_eq!(s.project, p);
    assert!(
        !s.dirty && !s.can_undo() && s.can_redo(),
        "all path changes are one Undo transaction"
    );
    assert_eq!(
        s.missing, old_missing,
        "Undo diagnostics are the historical pre-search observation"
    );
    s.redo();
    assert_eq!(s.project, expected);
    assert!(s.dirty && s.can_undo() && !s.can_redo());
    assert_eq!(s.missing, accepted_missing);
    assert_eq!(s.missing.len(), 3);
    unchanged(&inputs);
    assert!(
        s.missing_search_report().is_none(),
        "Undo/Redo clears the transient search report"
    );
}

#[test]
fn malformed_unique_probe_after_earlier_match_aborts_the_whole_search() {
    let d = Scratch::new();
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(24, 1).unwrap();
    // IDs and filenames both force deterministic success-before-failure ordering.
    add_missing(&mut p, "a-first", &av(), "missing/a-first.mp4");
    add_missing(&mut p, "z-malformed", &av(), "missing/z-malformed.mp4");
    let first = d.source("search/a-first.mp4", &av(), false);
    let malformed = d.source("search/z-malformed.mp4", "not JSON", false);
    let mut s = d.open(&p);
    let before = s.project.clone();
    let inputs = freeze_inputs(d.path("original.json"), &[first.clone(), malformed.clone()]);
    let old_missing = s.missing.clone();
    let stamp = s.gesture_stamp();

    s.relink_missing(d.path("search"));
    assert!(s.missing_searching() && s.relinking());
    terminal(&mut s, false);
    assert!(!s.missing_searching());
    assert!(s.missing_search_report().is_none());
    assert_eq!(
        s.project, before,
        "earlier successful match must not partially commit"
    );
    assert_eq!(s.missing, old_missing);
    assert_eq!(s.gesture_stamp(), stamp);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    assert!(
        s.status.contains("Cannot search missing media")
            && s.status.contains("invalid ffprobe JSON"),
        "{}",
        s.status
    );
    assert!(first.with_extension("started").is_file());
    assert_eq!(
        fs::read_to_string(first.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
    assert!(malformed.with_extension("started").is_file());
    assert_eq!(
        fs::read_to_string(malformed.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
    probed_once(&first);
    probed_once(&malformed);
    unchanged(&inputs);
}

#[test]
fn explicit_cancel_recovers_serial_worker_and_windows_witnesses_child_termination() {
    let d = Scratch::new();
    let p = {
        let mut p = Project::default();
        p.profile.frame_rate = Rate::new(24, 1).unwrap();
        add_missing(&mut p, "selected", &av(), "missing/old.mp4");
        p
    };
    let blocked = d.source("first/old.mp4", &av(), true);
    let fresh = d.source("second/old.mp4", &av(), false);
    let mut s = d.open(&p);
    let inputs = freeze_inputs(d.path("original.json"), &[blocked.clone(), fresh.clone()]);

    s.relink_missing(d.path("first"));
    assert!(s.missing_searching() && s.relinking());
    started(&blocked);
    #[cfg(windows)]
    let child = child_witness::ChildWitness::open_blocked(&blocked);
    #[cfg(not(windows))]
    eprintln!("CHILD_TERMINATION_NOT_QUALIFIED: this platform checks serial-worker recovery only");
    s.cancel_missing_search();
    assert!(
        !s.missing_searching() && !s.relinking(),
        "explicit cancellation clears public pending state immediately"
    );
    assert_eq!(s.project, p);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    assert!(s.missing_search_report().is_none());
    assert!(!blocked.with_extension("release").exists());

    s.relink_missing(d.path("second"));
    terminal(&mut s, true);
    #[cfg(windows)]
    child.assert_terminated();
    assert_eq!(
        s.project.assets[&id("selected")].path,
        PathBuf::from("second/old.mp4")
    );
    assert_eq!(
        s.missing_search_report(),
        Some(&MissingSearchReport {
            matched: 1,
            ..MissingSearchReport::default()
        })
    );
    let mut expected = p;
    expected.assets.get_mut(&id("selected")).unwrap().path = "second/old.mp4".into();
    assert_eq!(s.project, expected);
    assert!(
        !blocked.with_extension("release").exists(),
        "old native child was not released by fixture"
    );
    assert!(
        fresh.with_extension("started").is_file(),
        "second search ran on actual serial worker"
    );
    assert!(
        !blocked.with_extension("exits").exists(),
        "blocked child did not return successfully; termination is checked separately on Windows"
    );
    probed_once(&fresh);
    unchanged(&inputs);
}
