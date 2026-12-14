//! Deterministic races against Studio's actual serial I/O worker.
//! The existing native probe helper supplies parser JSON, not decoded media.
use shotcut::{
    document_io,
    media::{self, Toolchain},
    studio::Studio,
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
const SOURCE: &[u8] = b"native parser stand-in; not decoded media";
const MUTATED: &[u8] = b"deliberately longer replacement bytes written by the test, not the worker";
fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("target/missing-search-race-tests")
}
fn tools() -> Toolchain {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    let exe = EXE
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
                .expect("compile existing native probe helper");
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
    fn source(&self, name: &str, width: u32, blocked: bool) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, SOURCE).unwrap();
        fs::write(path.with_extension("json"), json(width)).unwrap();
        if blocked {
            fs::write(path.with_extension("block"), b"block").unwrap();
        }
        path
    }
    fn open(&self, p: &Project) -> Studio {
        let file = self.path("original.json");
        document_io::save_new(&file, p).unwrap();
        let mut s = Studio::new(Some(tools()), self.0.clone());
        s.open(file);
        drive(&mut s, "open baseline", |s| s.document_path.is_some());
        assert_eq!(s.project, *p);
        assert!(!s.dirty && !s.can_undo() && !s.can_redo());
        s
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fn release_all(root: &Path) {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        release_all(&path);
                    } else if path.extension().is_some_and(|e| e == "block") {
                        let _ = fs::write(path.with_extension("release"), b"cleanup");
                    }
                }
            }
        }
        release_all(&self.0);
        for _ in 0..100 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
        eprintln!("race scratch cleanup failed: {}", self.0.display());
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
            "probe never started: {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(5));
    }
}
fn id(s: &str) -> AssetId {
    AssetId::new(s).unwrap()
}
fn json(width: u32) -> String {
    format!(
        r#"{{"streams":[{{"index":2,"codec_type":"video","width":{width},"height":720,"avg_frame_rate":"24/1","time_base":"1/24000","start_pts":0,"nb_frames":"240"}}],"format":{{"format_name":"mov,mp4"}}}}"#
    )
}
fn project() -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(24, 1).unwrap();
    p.notes = "editorial notes must survive rejected worker transactions".into();
    p.markers.push(Marker {
        at: Frame(8),
        label: "unchanged marker".into(),
    });
    for (name, path) in [
        ("a-first", "missing/a-first.mp4"),
        ("z-last", "missing/z-last.mp4"),
    ] {
        p.assets.insert(
            id(name),
            media::parse_asset_json(json(1280).as_bytes(), Path::new(path)).unwrap(),
        );
    }
    validate(&p).unwrap();
    p
}
fn freeze(document: PathBuf, sources: &[PathBuf], excluded: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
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
        .filter(|p| !excluded.contains(p))
        .map(|p| {
            let bytes = fs::read(&p).unwrap();
            (p, bytes)
        })
        .collect()
}
fn unchanged(inputs: &[(PathBuf, Vec<u8>)]) {
    for (path, expected) in inputs {
        assert_eq!(
            fs::read(path).unwrap(),
            *expected,
            "immutable input changed: {}",
            path.display()
        );
    }
}
fn probed_once(path: &Path) {
    assert_eq!(
        fs::read_to_string(path.with_extension("invocations"))
            .unwrap()
            .trim(),
        "1"
    );
    assert_eq!(
        fs::read_to_string(path.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
}
fn begin(s: &mut Studio, root: PathBuf, first: &Path, last: &Path) {
    s.relink_missing(root);
    assert!(s.missing_searching() && s.relinking());
    started(last);
    // AssetId ordering plus last.started is the barrier: first finished, and the
    // real serial worker is now inside last's blocked native child process.
    probed_once(first);
    assert!(!last.with_extension("exits").exists());
    assert!(!last.with_extension("release").exists());
    assert!(s.missing_search_report().is_none());
}
fn rejected(s: &mut Studio, p: &Project, stamp: (u64, u64), missing: &[PathBuf], reason: &str) {
    drive(s, "terminal race acknowledgement", |s| {
        !s.missing_searching()
    });
    assert!(!s.relinking());
    assert!(s.missing_search_report().is_none());
    assert_eq!(s.status, format!("Cannot search missing media: {reason}"));
    assert_eq!(
        s.project, *p,
        "no partial path update, including the first match"
    );
    assert_eq!(
        s.missing, missing,
        "rejection preserves diagnostic snapshot"
    );
    assert_eq!(s.gesture_stamp(), stamp);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
}

fn candidate_mutation_race(first_width: u32) {
    let d = Scratch::new();
    let p = project();
    let first = d.source("search/a-first.mp4", first_width, false);
    let last = d.source("search/z-last.mp4", 1280, true);
    let mut s = d.open(&p);
    let stamp = s.gesture_stamp();
    let missing = s.missing.clone();
    let inputs = freeze(
        d.path("original.json"),
        &[first.clone(), last.clone()],
        std::slice::from_ref(&first),
    );
    begin(&mut s, d.path("search"), &first, &last);
    fs::write(&first, MUTATED).unwrap();
    assert_ne!(
        SOURCE.len(),
        MUTATED.len(),
        "length forces changed observation regardless of mtime granularity"
    );
    fs::write(
        last.with_extension("release"),
        b"test release after deliberate mutation",
    )
    .unwrap();
    rejected(
        &mut s,
        &p,
        stamp,
        &missing,
        "media search candidate changed after probing",
    );
    probed_once(&first);
    probed_once(&last);
    unchanged(&inputs);
    assert_eq!(
        fs::read(&first).unwrap(),
        MUTATED,
        "worker must not overwrite deliberate test mutation"
    );
}

#[test]
fn compatible_first_candidate_mutation_while_last_probe_blocked_aborts_all_paths() {
    candidate_mutation_race(1280);
}

#[test]
fn incompatible_first_candidate_is_also_reobserved_after_last_probe() {
    // Original width is 1280; successful JSON with width 1278 is incompatible,
    // not a probe error. Removing incompatible entries from final observation
    // would wrongly commit z-last and publish a report instead of rejecting.
    candidate_mutation_race(1278);
}

#[test]
fn original_recreated_while_last_probe_blocked_aborts_the_full_search() {
    let d = Scratch::new();
    let p = project();
    let first = d.source("search/a-first.mp4", 1280, false);
    let last = d.source("search/z-last.mp4", 1280, true);
    let mut s = d.open(&p);
    let stamp = s.gesture_stamp();
    let missing = s.missing.clone();
    let inputs = freeze(d.path("original.json"), &[first.clone(), last.clone()], &[]);
    let original = d.path("missing/a-first.mp4");
    assert!(!original.exists());
    begin(&mut s, d.path("search"), &first, &last);
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::write(&original, b"original deliberately recreated by test").unwrap();
    fs::write(
        last.with_extension("release"),
        b"test release after original recreation",
    )
    .unwrap();
    rejected(
        &mut s,
        &p,
        stamp,
        &missing,
        "original missing media became available during search",
    );
    probed_once(&first);
    probed_once(&last);
    unchanged(&inputs);
    assert_eq!(
        fs::read(original).unwrap(),
        b"original deliberately recreated by test"
    );
}

#[test]
fn ordinary_root_replacement_with_changed_earlier_candidate_aborts_without_identity_claim() {
    let d = Scratch::new();
    let p = project();
    let root = d.path("search");
    let moved = d.path("moved-search");
    let first = d.source("search/a-first.mp4", 1280, false);
    let last = d.source("search/z-last.mp4", 1280, true);
    let mut s = d.open(&p);
    let stamp = s.gesture_stamp();
    let missing = s.missing.clone();
    let inputs = freeze(d.path("original.json"), &[first.clone(), last.clone()], &[]);
    let canonical = fs::canonicalize(&root).unwrap();
    let last_before = document_io::search::observe(&d.0, &last).unwrap();
    begin(&mut s, root.clone(), &first, &last);
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    // Same names, no links/reparse privileges. Guarantee an observable first-
    // candidate length change rather than pretending to pin directory identity.
    fs::write(&first, MUTATED).unwrap();
    fs::copy(moved.join("a-first.json"), first.with_extension("json")).unwrap();
    fs::copy(moved.join("z-last.mp4"), &last).unwrap();
    fs::copy(moved.join("z-last.json"), last.with_extension("json")).unwrap();
    fs::copy(moved.join("z-last.block"), last.with_extension("block")).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&last)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(last_before.modified))
        .unwrap();
    assert_eq!(
        fs::canonicalize(&root).unwrap(),
        canonical,
        "canonical spelling alone does not pin directory identity"
    );
    assert_eq!(
        document_io::search::observe(&d.0, &last).unwrap(),
        last_before,
        "last's ordinary observation is preserved so final first-candidate check owns the error"
    );
    let replacement_inputs = freeze(d.path("original.json"), &[first.clone(), last.clone()], &[]);
    // Helper resolves its absolute input spelling again after release; these
    // sidecars must exist in the replacement directory, not just the moved one.
    fs::write(
        last.with_extension("release"),
        b"test release after root replacement",
    )
    .unwrap();
    rejected(
        &mut s,
        &p,
        stamp,
        &missing,
        "media search candidate changed after probing",
    );
    probed_once(&moved.join("a-first.mp4"));
    assert_eq!(
        fs::read_to_string(moved.join("z-last.invocations"))
            .unwrap()
            .trim(),
        "1"
    );
    assert_eq!(
        fs::read_to_string(last.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
    assert!(
        !last.with_extension("invocations").exists(),
        "replacement candidate was not reprobed"
    );
    let moved_inputs: Vec<_> = inputs
        .into_iter()
        .map(|(path, bytes)| {
            let path = path
                .strip_prefix(&root)
                .map(|tail| moved.join(tail))
                .unwrap_or(path);
            (path, bytes)
        })
        .collect();
    unchanged(&moved_inputs);
    unchanged(&replacement_inputs);
}
