use shotcut::media::{MediaError, Toolchain};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "discovery-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn cargo_checkout(&self, directory: impl AsRef<Path>) -> PathBuf {
        let directory = self.0.join(directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("Cargo.toml"),
            b"[package]\nname = \"discovery-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        directory
    }
    fn executable(&self, relative: impl AsRef<Path>) -> PathBuf {
        let executable = self.0.join(relative);
        if let Some(parent) = executable.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&executable, []).unwrap();
        executable
    }
    fn tools(&self, directory: impl AsRef<Path>) -> (PathBuf, PathBuf) {
        let directory = self.0.join(directory);
        fs::create_dir_all(&directory).unwrap();
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        let ffmpeg = directory.join(format!("ffmpeg{suffix}"));
        let ffprobe = directory.join(format!("ffprobe{suffix}"));
        fs::write(&ffmpeg, []).unwrap();
        fs::write(&ffprobe, []).unwrap();
        (ffmpeg, ffprobe)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn discover(
    ffmpeg: Option<&OsStr>,
    ffprobe: Option<&OsStr>,
    path: Option<&OsStr>,
    exe: Option<&Path>,
    local: Option<&Path>,
) -> Result<Toolchain, MediaError> {
    Toolchain::discover_with_locations(ffmpeg, ffprobe, path, exe, local)
}
#[test]
fn executable_ancestors_find_repo_tools_before_path_with_unicode_and_spaces() {
    let f = Fixture::new();
    f.cargo_checkout("repo có dấu");
    let local = f.tools("repo có dấu/tools/ffmpeg/bin");
    let path_tools = f.tools("path");
    let path = std::env::join_paths([path_tools.0.parent().unwrap()]).unwrap();
    for profile in ["release", "debug", "debug/deps"] {
        let exe = f.executable(format!("repo có dấu/target/{profile}/shotcut.exe"));
        let tools = discover(None, None, Some(&path), Some(&exe), None).unwrap();
        assert_eq!((tools.ffmpeg, tools.ffprobe), local);
    }
}
#[test]
fn explicit_overrides_win_and_invalid_overrides_never_fall_back() {
    let f = Fixture::new();
    let explicit = f.tools("explicit");
    let local = f.tools("repo/tools/ffmpeg/bin");
    let exe = f.0.join("repo/target/release/shotcut.exe");
    let tools = discover(
        Some(explicit.0.as_os_str()),
        Some(explicit.1.as_os_str()),
        None,
        Some(&exe),
        None,
    )
    .unwrap();
    assert_eq!((tools.ffmpeg, tools.ffprobe), explicit);
    for bad in [
        f.0.join("missing.exe"),
        local.0.parent().unwrap().to_path_buf(),
        PathBuf::new(),
    ] {
        for (ffmpeg, ffprobe) in [(Some(bad.as_os_str()), None), (None, Some(bad.as_os_str()))] {
            let error = discover(ffmpeg, ffprobe, None, Some(&exe), None).unwrap_err();
            assert!(
                matches!(error, MediaError::ToolUnavailable { tool } if tool == bad.display().to_string())
            );
        }
    }
}
#[test]
fn path_precedes_existing_version_tolerant_winget_and_roots_are_injected() {
    let f = Fixture::new();
    let old = f.tools("local/Microsoft/WinGet/Packages/Gyan.FFmpeg_Microsoft.Winget.Source_test/ffmpeg-8.0-full_build/bin");
    let newer = f.tools("local/Microsoft/WinGet/Packages/Gyan.FFmpeg_Microsoft.Winget.Source_test/ffmpeg-12.3-full_build/bin");
    f.tools("local/Microsoft/WinGet/Packages/Unrelated.Package/ffmpeg-99/bin");
    let local = f.0.join("local");
    let tools = discover(None, None, None, None, Some(&local)).unwrap();
    // Deterministic lexical order, not filesystem enumeration or a pinned version.
    assert_eq!((tools.ffmpeg, tools.ffprobe), newer);
    let path_tools = f.tools("PATH");
    let path = std::env::join_paths([path_tools.0.parent().unwrap()]).unwrap();
    let tools = discover(None, None, Some(&path), None, Some(&local)).unwrap();
    assert_eq!((tools.ffmpeg, tools.ffprobe), path_tools);
    fs::remove_file(&newer.0).unwrap();
    fs::remove_file(&newer.1).unwrap();
    let tools = discover(None, None, None, None, Some(&local)).unwrap();
    assert_eq!((tools.ffmpeg, tools.ffprobe), old);
    assert!(discover(None, None, None, None, Some(&f.0.join("missing-root"))).is_err());
    assert!(discover(None, None, None, None, None).is_err());
}
#[test]
fn target_level_tools_precede_checkout_tools() {
    let f = Fixture::new();
    f.cargo_checkout("repo");
    let checkout = f.tools("repo/tools/ffmpeg/bin");
    let target = f.tools("repo/target/tools/ffmpeg/bin");
    let executable = f.executable("repo/target/release/shotcut.exe");
    let found = discover(None, None, None, Some(&executable), None).unwrap();
    assert_eq!((found.ffmpeg.clone(), found.ffprobe), target);
    assert_ne!(checkout.0, found.ffmpeg);
}

#[test]
fn portable_executable_below_unrelated_target_uses_path_instead_of_ancestor_tools() {
    let f = Fixture::new();
    let unrelated = f.tools("portable/tools/ffmpeg/bin");
    let path_tools = f.tools("path");
    let path = std::env::join_paths([path_tools.0.parent().unwrap()]).unwrap();
    let executable = f.executable("portable/target/portable-app/shotcut.exe");

    let found = discover(None, None, Some(&path), Some(&executable), None).unwrap();
    assert_eq!((found.ffmpeg.clone(), found.ffprobe), path_tools);
    assert_ne!(unrelated.0, found.ffmpeg);
}

#[test]
fn portable_executable_below_unrelated_target_fails_without_path() {
    let f = Fixture::new();
    let unrelated = f.tools("portable/tools/ffmpeg/bin");
    let executable = f.executable("portable/target/portable-app/shotcut.exe");

    let error = discover(None, None, None, Some(&executable), None).unwrap_err();
    assert!(matches!(error, MediaError::ToolUnavailable { tool } if tool == "ffmpeg"));
    assert!(unrelated.0.is_file());
}

#[test]
fn real_cargo_target_triple_layout_finds_checkout_tools() {
    let f = Fixture::new();
    f.cargo_checkout("checkout");
    let expected = f.tools("checkout/tools/ffmpeg/bin");
    let executable = f.executable("checkout/target/x86_64-pc-windows-msvc/release/shotcut.exe");

    let found = discover(None, None, None, Some(&executable), None).unwrap();
    assert_eq!((found.ffmpeg, found.ffprobe), expected);
}

#[test]
fn portable_executable_adjacent_tools_precede_path_without_target_ancestor() {
    let f = Fixture(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam/continuation-closeout")
            .join(format!("portable-discovery-{}", std::process::id())),
    );
    let expected = f.tools("portable/tools/ffmpeg/bin");
    let path_tools = f.tools("path");
    let path = std::env::join_paths([path_tools.0.parent().unwrap()]).unwrap();
    let executable = f.executable("portable/shotcut.exe");
    assert!(
        !executable
            .ancestors()
            .any(|root| root.file_name().is_some_and(|name| name == "target"))
    );

    let tools = discover(None, None, Some(&path), Some(&executable), None).unwrap();
    assert_eq!((tools.ffmpeg, tools.ffprobe), expected);
}

#[test]
fn executable_adjacent_tools_are_found_without_relying_on_current_directory() {
    let f = Fixture::new();
    f.cargo_checkout("portable");
    let expected = f.tools("portable/tools/ffmpeg/bin");
    let tools = discover(
        None,
        None,
        None,
        Some(&f.executable("portable/target/release/shotcut.exe")),
        None,
    )
    .unwrap();
    assert_eq!((tools.ffmpeg, tools.ffprobe), expected);
}
