use shotcut::document_io::search::{self, Observation, Scan};
use std::{
    cell::Cell,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/missing-search-document-tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "scanner-5188-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn put(&self, name: &str, bytes: &[u8]) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn sorted(paths: &[&str]) -> Vec<PathBuf> {
    let mut result: Vec<_> = paths.iter().map(PathBuf::from).collect();
    result.sort();
    result
}
fn assert_contract<T: Clone + std::fmt::Debug + Eq + PartialEq>(value: &T) {
    assert_eq!(&value.clone(), value);
}

#[test]
fn root_equal_base_and_subtree_are_canonical_and_globally_sorted() {
    let s = Scratch::new();
    s.put("z.mp4", b"z");
    s.put("a/z.mp4", b"az");
    s.put("a.mp4", b"a");
    let expected = sorted(&["z.mp4", "a/z.mp4", "a.mp4"]);
    for root in [PathBuf::from("."), s.0.clone()] {
        let scan: Scan = search::scan(&s.0, &root, || false).unwrap();
        assert_contract(&scan);
        assert_eq!(scan.files, expected);
        assert_eq!(scan.skipped_links, 0);
        assert_eq!(
            search::validate_root(&s.0, &root).unwrap(),
            fs::canonicalize(&s.0).unwrap()
        );
    }
    assert_eq!(
        search::scan(&s.0, Path::new("a"), || false).unwrap().files,
        sorted(&["a/z.mp4"])
    );
    assert_eq!(fs::read(s.path("a/z.mp4")).unwrap(), b"az");
}

#[test]
fn both_separators_and_exact_exotic_case_spelling_are_preserved() {
    let s = Scratch::new();
    let stored = PathBuf::from(" Media/ leading\u{a0}MiXeD.mp4");
    s.put(stored.to_str().unwrap(), b"exact source bytes");
    let observed: Observation =
        search::observe(&s.0, Path::new(".\\ Media\\ leading\u{a0}MiXeD.mp4")).unwrap();
    assert_contract(&observed);
    assert_eq!(observed.relative, stored);
    assert_eq!(
        observed.canonical,
        fs::canonicalize(s.0.join(&stored)).unwrap()
    );
    assert_eq!(observed.length, 18);
    assert_eq!(
        observed.modified,
        fs::metadata(s.0.join(&stored)).unwrap().modified().unwrap()
    );
    assert_eq!(
        search::scan(&s.0, Path::new(".\\ Media"), || false)
            .unwrap()
            .files,
        vec![stored.clone()]
    );
    assert_eq!(fs::read(s.0.join(stored)).unwrap(), b"exact source bytes");
}

#[test]
fn unsafe_root_spellings_and_missing_or_file_roots_fail() {
    let s = Scratch::new();
    s.put("base/source.mp4", b"source");
    s.put("outside.mp4", b"sentinel");
    let base = s.path("base");
    for bad in [
        "",
        "..",
        "../base",
        "..\\base",
        "a/../b",
        "a\\..\\b",
        "https://host/root",
        "file:///root",
        "source.mp4:ads",
        "C:relative",
        "\\\\host\\share",
        "//host/share",
        "\\\\?\\C:\\root",
        "\\\\.\\NUL",
        "a\0b",
        "missing",
        "source.mp4",
    ] {
        assert!(
            search::validate_root(&base, Path::new(bad)).is_err(),
            "accepted {bad:?}"
        );
        assert!(
            search::scan(&base, Path::new(bad), || false).is_err(),
            "scanned {bad:?}"
        );
    }
    assert!(search::validate_root(&base, &s.0).is_err());
    fs::create_dir(s.path("base-lookalike")).unwrap();
    assert!(search::validate_root(&base, &s.path("base-lookalike")).is_err());
    assert_eq!(fs::read(s.path("outside.mp4")).unwrap(), b"sentinel");
    assert_eq!(fs::read(base.join("source.mp4")).unwrap(), b"source");
}

#[test]
fn unsafe_base_spelling_is_not_hidden_by_canonicalization() {
    let s = Scratch::new();
    fs::create_dir(s.path("base")).unwrap();
    for base in [
        s.path("base/.."),
        s.path("base\\.."),
        s.path("missing"),
        PathBuf::from("https://host/base"),
    ] {
        assert!(
            search::validate_root(&base, Path::new(".")).is_err(),
            "base {base:?}"
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_sensitive_root_and_base_bytes_are_not_rewritten() {
    let s = Scratch::new();
    fs::create_dir(s.path("ordinary")).unwrap();
    s.put("ordinary/source.mp4", b"original");
    for bad in [
        "ordinary ",
        "ordinary.",
        "NUL",
        "con.txt",
        "COM1",
        "COM\u{b9}",
        "LPT\u{b2}.txt",
        "CONIN$",
        "bad?name",
    ] {
        assert!(
            search::validate_root(&s.0, Path::new(bad)).is_err(),
            "relative {bad:?}"
        );
        assert!(
            search::validate_root(&s.0, &s.path(bad)).is_err(),
            "absolute {bad:?}"
        );
        assert!(
            search::validate_root(&s.path(bad), Path::new(".")).is_err(),
            "base {bad:?}"
        );
    }
    let canonical_base = fs::canonicalize(&s.0).unwrap();
    assert_eq!(
        search::validate_root(&canonical_base, Path::new(".")).unwrap(),
        canonical_base
    );
    assert!(
        search::validate_root(&s.0, &canonical_base).is_err(),
        "typed device namespace root"
    );
    assert_eq!(
        fs::read(s.path("ordinary/source.mp4")).unwrap(),
        b"original"
    );
}

#[test]
fn observe_requires_regular_existing_safe_underbase_file_and_detects_changes() {
    let s = Scratch::new();
    fs::create_dir(s.path("base")).unwrap();
    s.put("outside.mp4", b"sentinel");
    s.put("base/media.mp4", b"old");
    let base = s.path("base");
    let before = search::observe(&base, Path::new("media.mp4")).unwrap();
    assert_eq!(
        before,
        search::observe(&base, &base.join("media.mp4")).unwrap()
    );
    fs::write(base.join("media.mp4"), b"changed bytes").unwrap();
    let after = search::observe(&base, Path::new("media.mp4")).unwrap();
    assert_ne!(before, after);
    assert_eq!(after.length, 13);
    for candidate in [
        PathBuf::from("."),
        PathBuf::from("missing.mp4"),
        PathBuf::from("../outside.mp4"),
        PathBuf::from("..\\outside.mp4"),
        PathBuf::from("media.mp4:stream"),
        s.path("outside.mp4"),
    ] {
        assert!(
            search::observe(&base, &candidate).is_err(),
            "candidate {candidate:?}"
        );
    }
    assert_eq!(fs::read(s.path("outside.mp4")).unwrap(), b"sentinel");
}

#[test]
fn exact_entry_limit_excludes_root_and_counts_directories() {
    let s = Scratch::new();
    fs::create_dir(s.path("dir")).unwrap();
    for i in 0..9999 {
        fs::write(s.path(&format!("dir/{i:05}.mp4")), b"x").unwrap();
    }
    let scan = search::scan(&s.0, Path::new("."), || false).unwrap();
    assert_eq!(scan.files.len(), 9999);
    assert_eq!(scan.files.first(), Some(&PathBuf::from("dir/00000.mp4")));
    fs::write(s.path("overflow.mp4"), b"immutable").unwrap();
    let error = search::scan(&s.0, Path::new("."), || false).unwrap_err();
    assert!(error.contains("10000"), "{error}");
    assert_eq!(fs::read(s.path("overflow.mp4")).unwrap(), b"immutable");
}

#[test]
fn directory_depth_32_allows_files_but_ordinary_directory_33_fails() {
    let s = Scratch::new();
    let mut deep = PathBuf::new();
    for _ in 0..32 {
        deep.push("d");
    }
    fs::create_dir_all(s.0.join(&deep)).unwrap();
    let file = deep.join("leaf.mp4");
    fs::write(s.0.join(&file), b"leaf").unwrap();
    assert_eq!(
        search::scan(&s.0, Path::new("."), || false).unwrap().files,
        vec![file.clone()]
    );
    fs::create_dir(s.0.join(&deep).join("too-deep")).unwrap();
    let error = search::scan(&s.0, Path::new("."), || false).unwrap_err();
    assert!(error.contains("32"), "{error}");
    assert_eq!(fs::read(s.0.join(file)).unwrap(), b"leaf");
}

#[test]
fn cancellation_before_during_and_after_empty_walk_fails_whole() {
    let s = Scratch::new();
    assert!(
        search::scan(&s.0, Path::new("."), || true)
            .unwrap_err()
            .contains("cancel")
    );
    let calls = Cell::new(0);
    let empty = search::scan(&s.0, Path::new("."), || {
        calls.set(calls.get() + 1);
        false
    })
    .unwrap();
    assert!(empty.files.is_empty());
    assert!(calls.get() >= 2, "must check after traversal");
    let last = calls.get();
    calls.set(0);
    assert!(
        search::scan(&s.0, Path::new("."), || {
            calls.set(calls.get() + 1);
            calls.get() == last
        })
        .is_err()
    );
    for i in 0..8 {
        s.put(&format!("{i}.mp4"), b"x");
    }
    calls.set(0);
    assert!(
        search::scan(&s.0, Path::new("."), || {
            calls.set(calls.get() + 1);
            calls.get() >= 4
        })
        .unwrap_err()
        .contains("cancel")
    );
}

#[test]
fn metadata_failure_during_walk_aborts_without_partial_scan() {
    let s = Scratch::new();
    s.put("removed/file.mp4", b"immutable");
    let calls = Cell::new(0);
    let result = search::scan(&s.0, Path::new("."), || {
        calls.set(calls.get() + 1);
        // scan precheck, directory precheck, then the first yielded entry.
        // Removing before read_dir would merely create a valid empty scan.
        if calls.get() == 3 {
            fs::remove_file(s.path("removed/file.mp4")).unwrap();
            fs::remove_dir(s.path("removed")).unwrap();
        }
        false
    });
    assert!(
        result.is_err(),
        "metadata/read failure returned a partial scan: {result:?}"
    );
}

fn symlink(target: &Path, link: &Path, directory: bool) -> bool {
    #[cfg(windows)]
    let result = if directory {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
    #[cfg(unix)]
    let result = {
        let _ = directory;
        std::os::unix::fs::symlink(target, link)
    };
    match result {
        Ok(()) => true,
        #[cfg(windows)]
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(1314) => {
            eprintln!("SCANNER SYMLINK CAPABILITY UNAVAILABLE: {e}; link assertions NOT EXECUTED");
            false
        }
        Err(e) => panic!("symlink fixture: {e}"),
    }
}

#[test]
fn all_links_are_counted_once_not_descended_and_roots_observations_rejected() {
    let s = Scratch::new();
    s.put("base/real/file.mp4", b"inside");
    s.put("outside/sentinel.mp4", b"outside sentinel");
    let base = s.path("base");
    if !symlink(&base.join("real/file.mp4"), &base.join("file-link"), false) {
        return;
    }
    assert!(symlink(&base.join("real"), &base.join("dir-link"), true));
    assert!(symlink(&s.path("outside"), &base.join("escape"), true));
    assert!(symlink(
        &s.path("missing-file"),
        &base.join("dangling-file"),
        false
    ));
    assert!(symlink(
        &s.path("missing-dir"),
        &base.join("dangling-dir"),
        true
    ));
    let scan = search::scan(&base, Path::new("."), || false).unwrap();
    assert_eq!(scan.files, vec![PathBuf::from("real/file.mp4")]);
    assert_eq!(scan.skipped_links, 5);
    for link in ["dir-link", "escape", "dangling-dir"] {
        assert!(search::validate_root(&base, Path::new(link)).is_err());
    }
    for link in [
        "file-link",
        "dir-link/file.mp4",
        "escape/sentinel.mp4",
        "dangling-file",
    ] {
        assert!(search::observe(&base, Path::new(link)).is_err());
    }
    assert_eq!(
        fs::read(s.path("outside/sentinel.mp4")).unwrap(),
        b"outside sentinel"
    );
    assert_eq!(fs::read(base.join("real/file.mp4")).unwrap(), b"inside");
}

#[test]
fn linked_base_or_any_lexical_ancestor_is_rejected_even_if_inside() {
    let s = Scratch::new();
    s.put("real/base/media.mp4", b"immutable");
    if !symlink(&s.path("real"), &s.path("alias"), true) {
        return;
    }
    for base in [s.path("alias/base"), s.path("alias")] {
        assert!(search::validate_root(&base, Path::new(".")).is_err());
        assert!(search::scan(&base, Path::new("."), || false).is_err());
        assert!(search::observe(&base, Path::new("base/media.mp4")).is_err());
    }
    assert!(search::validate_root(&s.path("real"), &s.path("alias/base")).is_err());
    assert!(search::observe(&s.path("real"), &s.path("alias/base/media.mp4")).is_err());
    assert_eq!(
        fs::read(s.path("real/base/media.mp4")).unwrap(),
        b"immutable"
    );
}

#[test]
fn hard_links_remain_two_distinct_candidates() {
    let s = Scratch::new();
    s.put("one.mp4", b"immutable");
    fs::hard_link(s.path("one.mp4"), s.path("two.mp4")).unwrap();
    assert_eq!(
        search::scan(&s.0, Path::new("."), || false).unwrap().files,
        sorted(&["one.mp4", "two.mp4"])
    );
    assert_eq!(fs::read(s.path("one.mp4")).unwrap(), b"immutable");
}
