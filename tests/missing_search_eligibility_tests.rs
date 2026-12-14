//! Public-controller eligibility regressions using the real serial worker and native
//! std-only ffprobe sidecar. JSON fixtures exercise the actual metadata parser;
//! they are not decoded-media or preview-quality evidence.
use shotcut::{
    document_io,
    media::{self, Toolchain},
    render::PreviewFrame,
    studio::{MissingSearchReport, Studio},
    timeline::*,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
const AV: &str = r#"{"streams":[{"index":2,"codec_type":"video","width":1280,"height":720,"avg_frame_rate":"24/1","time_base":"1/24000","start_pts":-1000,"nb_frames":"240"},{"index":3,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":-17,"duration_ts":480000}],"format":{"format_name":"mov,mp4"}}"#;

fn id(name: &str) -> AssetId {
    AssetId::new(name).unwrap()
}
fn add(p: &mut Project, name: &str, path: &str) {
    p.assets.insert(
        id(name),
        media::parse_asset_json(AV.as_bytes(), Path::new(path)).unwrap(),
    );
}
fn project() -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = Rate::new(24, 1).unwrap();
    p.notes = "eligibility sentinel: preserve every non-path field".into();
    p.markers.push(Marker {
        at: Frame(17),
        label: "keep".into(),
    });
    p
}
struct Scratch {
    root: PathBuf,
    tools: Toolchain,
}
impl Scratch {
    fn new() -> Self {
        let suite =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/missing-search-eligibility-tests");
        fs::create_dir_all(&suite).unwrap();
        let root = loop {
            let path = suite.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("scratch: {e}"),
            }
        };
        let executable = root.join(if cfg!(windows) { "probe.exe" } else { "probe" });
        // The executable belongs to this fixture, never a process-global cache.
        // Its owner outlives Studio, so terminal children release it before cleanup.
        let mut d = Self {
            root,
            tools: Toolchain {
                ffmpeg: executable.clone(),
                ffprobe: executable.clone(),
            },
        };
        let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let result = Command::new(compiler)
            .arg("--edition=2024")
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/missing_search_probe.rs"),
            )
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("compile native probe");
        assert!(
            result.status.success(),
            "native helper compilation: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        // Keep the explicit toolchain pointed at this fixture-owned native binary.
        d.tools.ffprobe = executable;
        d
    }
    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    fn source(&self, name: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"regular metadata stand-in; not decoded media").unwrap();
        fs::write(path.with_extension("json"), AV).unwrap();
        path
    }
    fn open(&self, p: &Project) -> Studio {
        validate(p).unwrap();
        document_io::save_new(&self.path("original.json"), p).unwrap();
        let (loaded, _) = document_io::load(&self.path("original.json")).unwrap();
        assert_eq!(loaded, *p, "schema-2 round trip before worker execution");
        let mut s = Studio::new(Some(self.tools.clone()), self.root.clone());
        s.open(self.path("original.json"));
        drive(&mut s, "open", |s| s.document_path.is_some());
        assert_eq!(s.project, *p);
        assert!(!s.dirty && !s.can_undo() && !s.can_redo());
        s
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for _ in 0..100 {
            match fs::remove_dir_all(&self.root) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
        eprintln!(
            "eligibility fixture cleanup failed: {}",
            self.root.display()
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
fn search(s: &mut Studio, root: PathBuf, has_report: bool) {
    s.relink_missing(root);
    assert!(
        s.missing_searching() && s.relinking(),
        "real worker request must be pending"
    );
    drive(s, "terminal search acknowledgement", |s| {
        !s.missing_searching()
    });
    assert!(!s.relinking());
    assert_eq!(
        s.missing_search_report().is_some(),
        has_report,
        "{}",
        s.status
    );
}
fn counts(s: &Studio, expected: MissingSearchReport, eligible: usize) {
    assert_eq!(s.missing_search_report(), Some(&expected));
    assert_eq!(
        expected.matched + expected.ambiguous + expected.not_found + expected.incompatible,
        eligible
    );
    assert_eq!(expected.skipped_links, 0);
}
fn once(candidate: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !candidate.with_extension("exits").is_file() {
        assert!(
            Instant::now() < deadline,
            "probe terminal marker: {}",
            candidate.display()
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert!(candidate.with_extension("started").is_file());
    assert_eq!(
        fs::read_to_string(candidate.with_extension("invocations"))
            .unwrap()
            .trim(),
        "1"
    );
    assert_eq!(
        fs::read_to_string(candidate.with_extension("exits"))
            .unwrap()
            .trim(),
        "0"
    );
}
fn unprobed(candidate: &Path) {
    for extension in ["started", "invocations", "exits"] {
        assert!(
            !candidate.with_extension(extension).exists(),
            "unexpected {extension}: {}",
            candidate.display()
        );
    }
}
fn freeze(d: &Scratch, sources: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut paths = vec![d.path("original.json")];
    for source in sources {
        paths.extend([source.clone(), source.with_extension("json")]);
    }
    paths
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}
fn immutable(inputs: &[(PathBuf, Vec<u8>)]) {
    for (path, bytes) in inputs {
        assert_eq!(
            fs::read(path).unwrap(),
            *bytes,
            "input modified: {}",
            path.display()
        );
    }
}
fn same_project(actual: &Project, expected: &Project) {
    assert_eq!(actual, expected);
    assert_eq!(
        serde_json::to_vec(actual).unwrap(),
        serde_json::to_vec(expected).unwrap(),
        "whole canonical Project bytes"
    );
}

#[test]
fn eligibility_uses_fresh_diagnosis_not_stale_or_empty_public_missing() {
    let d = Scratch::new();
    let present = d.source("original/present.mp4");
    let present_target = d.source("search/present.mp4");
    let missing_target = d.source("search/missing.mp4");
    let mut p = project();
    add(&mut p, "present", "original/present.mp4");
    add(&mut p, "missing", "gone/missing.mp4");
    let mut s = d.open(&p);
    let inputs = freeze(
        &d,
        &[
            present.clone(),
            present_target.clone(),
            missing_target.clone(),
        ],
    );
    assert_eq!(document_io::diagnose(&p, &d.root).unwrap().len(), 1);
    // Cache wrongly says the available source is missing and omits the real one.
    s.missing = vec![present];
    let stamp = s.gesture_stamp();
    search(&mut s, d.path("search"), true);
    counts(
        &s,
        MissingSearchReport {
            matched: 1,
            ..Default::default()
        },
        1,
    );
    let mut expected = p.clone();
    expected.assets.get_mut(&id("missing")).unwrap().path = Path::new("search").join("missing.mp4");
    same_project(&s.project, &expected);
    unprobed(&present_target);
    once(&missing_target);
    assert_eq!(s.gesture_stamp(), (stamp.0, stamp.1 + 1));
    s.undo();
    same_project(&s.project, &p);
    assert!(!s.dirty && !s.can_undo() && s.can_redo());
    // A genuinely missing source remains eligible even with an empty UI cache.
    s.missing.clear();
    fs::remove_file(missing_target.with_extension("started")).unwrap();
    fs::remove_file(missing_target.with_extension("invocations")).unwrap();
    fs::remove_file(missing_target.with_extension("exits")).unwrap();
    search(&mut s, d.path("search"), true);
    counts(
        &s,
        MissingSearchReport {
            matched: 1,
            ..Default::default()
        },
        1,
    );
    same_project(&s.project, &expected);
    assert!(s.dirty && s.can_undo() && !s.can_redo());
    unprobed(&present_target);
    once(&missing_target);
    immutable(&inputs);
}

#[test]
fn exactly_64_ids_share_one_probe_and_transaction_but_65_fail_before_probe() {
    for total in [64, 65] {
        let d = Scratch::new();
        let replacement = d.source("search/clip.mp4");
        let mut p = project();
        for index in 0..total {
            add(&mut p, &format!("source-{index:03}"), "gone/clip.mp4");
        }
        let mut s = d.open(&p);
        let inputs = freeze(&d, std::slice::from_ref(&replacement));
        let missing = s.missing.clone();
        let stamp = s.gesture_stamp();
        search(&mut s, d.path("search"), total == 64);
        if total == 65 {
            assert!(s.status.contains("64 unavailable AssetIds"), "{}", s.status);
            same_project(&s.project, &p);
            assert_eq!(s.gesture_stamp(), stamp);
            assert_eq!(s.missing, missing);
            assert!(!s.dirty && !s.can_undo() && !s.can_redo());
            unprobed(&replacement);
        } else {
            counts(
                &s,
                MissingSearchReport {
                    matched: 64,
                    ..Default::default()
                },
                64,
            );
            let mut expected = p.clone();
            for asset in expected.assets.values_mut() {
                asset.path = Path::new("search").join("clip.mp4");
            }
            same_project(&s.project, &expected);
            assert_eq!(s.project.assets.len(), 64);
            assert!(s.missing.is_empty());
            assert!(s.dirty && s.can_undo() && !s.can_redo());
            assert_eq!(s.gesture_stamp(), (stamp.0, stamp.1 + 1));
            once(&replacement);
            let persisted = d.path("accepted.json");
            document_io::save_new(&persisted, &s.project).unwrap();
            let (loaded, diagnostic) = document_io::load(&persisted).unwrap();
            same_project(&loaded, &expected);
            assert!(diagnostic.is_empty());
            s.undo();
            same_project(&s.project, &p);
            assert!(
                !s.dirty && !s.can_undo() && s.can_redo(),
                "one Undo restores all 64 IDs"
            );
            assert_eq!(s.missing, missing);
            s.redo();
            same_project(&s.project, &expected);
            assert!(s.dirty && s.can_undo() && !s.can_redo());
        }
        immutable(&inputs);
    }
}

#[test]
fn ordinary_directory_original_is_unavailable_and_can_be_reconnected_without_touching_it() {
    let d = Scratch::new();
    let original = d.path("original/clip.mp4");
    fs::create_dir_all(&original).unwrap();
    let sentinel = original.join("directory-sentinel.txt");
    fs::write(&sentinel, b"directory must remain a directory").unwrap();
    let replacement = d.source("search/clip.mp4");
    let mut p = project();
    add(&mut p, "non-file", "original/clip.mp4");
    let diagnostic = document_io::diagnose(&p, &d.root).unwrap();
    assert_eq!(diagnostic.len(), 1);
    assert_eq!(
        diagnostic[0].stored_path,
        PathBuf::from("original/clip.mp4")
    );
    let mut s = d.open(&p); // save_new/load must accept non-file unavailable sources.
    let mut inputs = freeze(&d, std::slice::from_ref(&replacement));
    inputs.push((sentinel.clone(), fs::read(&sentinel).unwrap()));
    let stamp = s.gesture_stamp();
    search(&mut s, d.path("search"), true);
    counts(
        &s,
        MissingSearchReport {
            matched: 1,
            ..Default::default()
        },
        1,
    );
    let mut expected = p;
    expected.assets.get_mut(&id("non-file")).unwrap().path = Path::new("search").join("clip.mp4");
    same_project(&s.project, &expected);
    assert!(s.missing.is_empty());
    assert_eq!(s.gesture_stamp(), (stamp.0, stamp.1 + 1));
    once(&replacement);
    assert!(original.is_dir());
    assert_eq!(fs::read_dir(&original).unwrap().count(), 1);
    immutable(&inputs);
}

#[test]
fn zero_eligible_not_found_and_ambiguous_searches_preserve_history_diagnostics_and_preview() {
    for case in ["zero", "not-found", "ambiguous"] {
        let d = Scratch::new();
        let mut p = project();
        let mut sources = vec![d.source("search/unrelated.mp4")];
        let expected = match case {
            "zero" => {
                sources.push(d.source("original/clip.mp4"));
                sources.push(d.source("search/clip.mp4"));
                add(&mut p, "source", "original/clip.mp4");
                MissingSearchReport::default()
            }
            "not-found" => {
                add(&mut p, "source", "gone/clip.mp4");
                MissingSearchReport {
                    not_found: 1,
                    ..Default::default()
                }
            }
            _ => {
                add(&mut p, "source", "gone/clip.mp4");
                sources.push(d.source("search/a/clip.mp4"));
                sources.push(d.source("search/b/clip.mp4"));
                MissingSearchReport {
                    ambiguous: 1,
                    ..Default::default()
                }
            }
        };
        let mut s = d.open(&p);
        s.edit(Edit::SetNotes {
            notes: "retained dirty edit".into(),
        });
        let retained = s.project.clone();
        s.edit(Edit::SetNotes {
            notes: "redo sentinel".into(),
        });
        let redo_project = s.project.clone();
        s.undo();
        assert!(s.dirty && s.can_undo() && s.can_redo());
        if case == "zero" {
            s.missing = vec![d.path("original/clip.mp4")];
        }
        s.seek(17);
        let playhead = s.playhead; // Empty timelines clamp the requested seek to zero.
        s.preview = Some(PreviewFrame {
            width: 1,
            height: 1,
            rgba: vec![11, 22, 33, 255],
        });
        s.preview_revision = 12345;
        let missing = s.missing.clone();
        let stamp = s.gesture_stamp();
        let selected = s.selected.clone();
        let track = s.selected_track.clone();
        let inputs = freeze(&d, &sources);
        search(&mut s, d.path("search"), true);
        counts(&s, expected, usize::from(case != "zero"));
        same_project(&s.project, &retained);
        assert_eq!(s.gesture_stamp(), stamp);
        assert!(s.dirty && s.can_undo() && s.can_redo());
        assert_eq!(s.missing, missing);
        assert_eq!(s.selected, selected);
        assert_eq!(s.selected_track, track);
        assert_eq!(s.playhead, playhead);
        assert_eq!(s.preview_revision, 12345);
        let preview = s
            .preview
            .as_ref()
            .expect("no-op must preserve seeded public preview");
        assert_eq!(
            (preview.width, preview.height, preview.rgba.as_slice()),
            (1, 1, &[11, 22, 33, 255][..])
        );
        for source in &sources {
            unprobed(source);
        }
        immutable(&inputs);
        s.redo();
        same_project(&s.project, &redo_project);
        s.undo();
        same_project(&s.project, &retained);
        s.undo();
        same_project(&s.project, &p);
        assert!(
            !s.dirty && !s.can_undo() && s.can_redo(),
            "search inserted no history snapshot"
        );
    }
}
