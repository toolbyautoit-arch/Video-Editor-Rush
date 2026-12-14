//! Startup-only executable discovery. All inputs are injected by Toolchain, never
//! written to the process environment. Files are inspected, not launched.
use super::MediaError;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn find_tool(
    name: &str,
    explicit: Option<&OsStr>,
    search: Option<&OsStr>,
    executable: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Result<PathBuf, MediaError> {
    if let Some(value) = explicit {
        let path = PathBuf::from(value);
        return if path.is_file() {
            Ok(path)
        } else {
            // Even an empty or invalid override is intentional: never fall back.
            Err(MediaError::ToolUnavailable {
                tool: path.display().to_string(),
            })
        };
    }
    let filename = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    };
    // A direct target/{debug,release}/shotcut.exe launch must find checkout-local
    // tools even when Explorer supplies an unrelated working directory.
    if let Some(parent) = executable.and_then(Path::parent) {
        // Normal Cargo/product layout: .../target/{debug,release}/shotcut.exe.
        // Search through the target folder and checkout root, but never wander
        // above the checkout looking for unrelated ancestor-level tools.
        let target_ancestor = parent
            .ancestors()
            .find(|root| root.file_name().is_some_and(|name| name == "target"));
        let roots: Vec<_> = if let Some(target) = target_ancestor {
            let checkout = target.parent().filter(|root| {
                root.join("Cargo.toml").is_file() && valid_cargo_output_path(target, parent)
            });
            if let Some(checkout) = checkout {
                parent
                    .ancestors()
                    .take_while(|root| *root != target)
                    .chain([target, checkout])
                    .collect()
            } else {
                vec![parent]
            }
        } else {
            vec![parent]
        };
        for root in roots {
            let candidate = root
                .join("tools")
                .join("ffmpeg")
                .join("bin")
                .join(&filename);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Some(paths) = search {
        for directory in std::env::split_paths(paths) {
            let candidate = directory.join(&filename);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Some(local) = local_app_data {
        let packages = local.join("Microsoft").join("WinGet").join("Packages");
        // Sort both levels: filesystem enumeration order is not a preference.
        // Do not pin an FFmpeg version or install/download missing packages.
        for package in directories(&packages) {
            if !package.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("gyan.ffmpeg_")
            }) {
                continue;
            }
            for version in directories(&package) {
                let candidate = version.join("bin").join(&filename);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    Err(MediaError::ToolUnavailable { tool: name.into() })
}

fn valid_cargo_output_path(target: &Path, executable_parent: &Path) -> bool {
    let Ok(relative) = executable_parent.strip_prefix(target) else {
        return false;
    };
    let parts: Vec<_> = relative
        .components()
        .map(|component| component.as_os_str())
        .collect();
    let is_profile = |part: &OsStr| part == OsStr::new("debug") || part == OsStr::new("release");
    let is_deps = |part: &OsStr| part == OsStr::new("deps");
    match parts.as_slice() {
        [profile] => is_profile(profile),
        [first, second] => {
            (is_profile(first) && is_deps(second)) || (!is_profile(first) && is_profile(second))
        }
        [triple, profile, deps] => !is_profile(triple) && is_profile(profile) && is_deps(deps),
        _ => false,
    }
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    paths
}
