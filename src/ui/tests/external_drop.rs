use super::*;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
fn frame(app: &mut DesktopApp, files: Vec<PathBuf>) {
    let ctx = egui::Context::default();
    let _ = ctx.run(
        egui::RawInput {
            dropped_files: files
                .into_iter()
                .map(|path| egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        },
        |ctx| app.handle_drops(ctx),
    );
}
fn rendered_text(output: &egui::FullOutput) -> Vec<String> {
    fn collect(shape: &egui::Shape, text: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(shape) => text.push(shape.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, text);
                }
            }
            _ => {}
        }
    }
    let mut text = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut text);
    }
    text
}
#[test]
fn external_drop_terminal_status_is_rendered_without_dismiss() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "drop-status-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    fs::create_dir_all(&root).unwrap();
    let source = root.join("invalid.mp4");
    fs::write(&source, b"not valid media").unwrap();
    let mut app = DesktopApp::new(Some(Toolchain::discover().unwrap()), root.clone());
    frame(&mut app, vec![source]);
    assert!(
        app.drop_notice
            .as_deref()
            .unwrap()
            .contains("1 import(s) queued")
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = loop {
        let output = render(&mut app, egui::vec2(1000.0, 760.0));
        if app.studio.status.starts_with("Error importing:") || Instant::now() >= deadline {
            break rendered_text(&output);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let status = app.studio.status.clone();
    drop(app);
    fs::remove_dir_all(root).unwrap();
    assert!(status.starts_with("Error importing:"), "{status}");
    assert_eq!(
        text.iter()
            .filter(|s| s.starts_with("Error importing:"))
            .count(),
        1,
        "terminal import error must be rendered once without Dismiss; status={status}; rendered={text:?}"
    );
    assert!(
        !text
            .iter()
            .any(|s| s.contains("import(s) queued") || s == "Dismiss")
    );
}
#[test]
fn external_drop_real_av_unicode_copies_and_reveals_media() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "drop-real-av-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(root.join("workspace")).unwrap();
    let source = root.join("outside vidéo 片.mp4");
    let tools = Toolchain::discover().expect("real FFmpeg required");
    let out = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=size=32x32:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=sample_rate=48000",
            "-t",
            "0.2",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
            "-n",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = fs::read(&source).unwrap();
    let mut app = DesktopApp::new(Some(tools), root.join("workspace"));
    app.show_bin = false;
    app.bin_tab = BinTab::History;
    frame(&mut app, vec![source.clone(), source.clone()]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.studio.project.assets.is_empty() && Instant::now() < deadline {
        app.studio.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.studio.project.assets.len(), 1, "{}", app.studio.status);
    assert!(app.show_bin && app.bin_tab == BinTab::Media);
    let asset = app.studio.project.assets.values().next().unwrap();
    assert!(asset.video.is_some() && asset.audio.is_some());
    assert!(!asset.path.is_absolute());
    assert_eq!(
        fs::read(app.studio.base_dir.join(&asset.path)).unwrap(),
        bytes
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert!(app.studio.project.tracks.iter().all(|t| t.clips.is_empty()));
    crate::timeline::validate(&app.studio.project).unwrap();
    drop(app);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn external_drop_rejections_are_explicit() {
    let mut app = DesktopApp::new(None, ".".into());
    frame(&mut app, vec!["clip.mp4".into()]);
    assert!(
        app.studio.status.contains("Drop rejected"),
        "{}",
        app.studio.status
    );
    let text = rendered_text(&render(&mut app, egui::vec2(1000.0, 760.0)));
    assert_eq!(
        text.iter()
            .filter(|s| s.starts_with("Drop rejected:"))
            .count(),
        1,
        "explicit no-tools rejection must remain visible: {text:?}"
    );
    assert!(text.iter().any(|s| s == "Dismiss"));
    app.dialog = Some(Dialog::Help);
    frame(&mut app, vec!["clip.mp4".into()]);
    assert!(
        app.studio.status.contains("dialog"),
        "{}",
        app.studio.status
    );
}
#[test]
fn external_drop_mixed_json_media_rejected_before_dispatch_in_either_order() {
    for files in [
        vec!["clip.mp4".into(), "project.json".into()],
        vec!["project.json".into(), "clip.mp4".into()],
    ] {
        let mut app = DesktopApp::new(None, ".".into());
        frame(&mut app, files);
        assert!(app.studio.status.contains("mixed"), "{}", app.studio.status);
    }
}
