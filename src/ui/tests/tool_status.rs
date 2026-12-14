use super::*;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn test_dir(label: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "tool-status-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    fs::create_dir_all(&dir).unwrap();
    dir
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

fn render_terminal_status(app: &mut DesktopApp, prefix: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let output = super::render(app, egui::vec2(1000.0, 760.0));
        if app.studio.status.starts_with(prefix) || Instant::now() >= deadline {
            return rendered_text(&output);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn assert_tool_warning_and_operation(text: &[String], operation: &str) {
    assert!(
        text.iter()
            .any(|line| line.contains("FFmpeg/ffprobe unavailable")),
        "missing-tool condition is not discoverable in rendered output: {text:?}"
    );
    assert!(
        text.iter().any(|line| line.contains(operation)),
        "operation result is not discoverable in rendered output: {text:?}"
    );
}

#[test]
fn malformed_project_open_error_is_visible_with_missing_tool_warning() {
    let dir = test_dir("open");
    let malformed = dir.join("malformed.json");
    fs::write(&malformed, "not a project").unwrap();

    let mut app = DesktopApp::new(None, dir.clone());
    app.studio.open(malformed);
    let text = render_terminal_status(&mut app, "Error opening:");
    let status = app.studio.status.clone();

    drop(app);
    fs::remove_dir_all(dir).unwrap();
    assert!(status.starts_with("Error opening:"), "{status}");
    assert_tool_warning_and_operation(&text, "Error opening:");
}

#[test]
fn no_replace_save_error_is_visible_with_missing_tool_warning() {
    let dir = test_dir("save");
    let existing = dir.join("already-exists.json");
    fs::write(&existing, "preserve existing file").unwrap();

    let mut app = DesktopApp::new(None, dir.clone());
    app.studio.save(existing.clone());
    let text = render_terminal_status(&mut app, "Error saving:");
    let status = app.studio.status.clone();

    drop(app);
    assert_eq!(
        fs::read_to_string(&existing).unwrap(),
        "preserve existing file"
    );
    fs::remove_dir_all(dir).unwrap();
    assert!(status.starts_with("Error saving:"), "{status}");
    assert_tool_warning_and_operation(&text, "Error saving:");
}
