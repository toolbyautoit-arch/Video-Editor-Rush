use shotcut::media::Toolchain;
use std::{env, fs, path::PathBuf};

struct PortableDir(PathBuf);

impl Drop for PortableDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn portable_tools_resolve_beside_executable_without_path_from_unrelated_cwd() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!(".portable-discovery-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let bundle = PortableDir(root);
    let app = bundle.0.join("Portable Editor");
    let bin = app.join("tools/ffmpeg/bin");
    fs::create_dir_all(&bin).unwrap();
    let suffix = env::consts::EXE_SUFFIX;
    let exe = app.join(format!("shotcut{suffix}"));
    let ffmpeg = bin.join(format!("ffmpeg{suffix}"));
    let ffprobe = bin.join(format!("ffprobe{suffix}"));
    for file in [&exe, &ffmpeg, &ffprobe] {
        fs::write(file, []).unwrap();
    }

    // Inject the executable and absent PATH without changing process-wide state.
    assert!(!env::current_dir().unwrap().starts_with(&bundle.0));
    let found = Toolchain::discover_with_locations(None, None, None, Some(&exe), None).unwrap();
    assert_eq!(found.ffmpeg, ffmpeg);
    assert_eq!(found.ffprobe, ffprobe);
}
