//! Public eframe/RawInput follow-up: actual File-menu widgets and real serial workers.
//! The existing native probe supplies parser JSON only, not decoded media.
use eframe::{App, egui};
use shotcut::{
    document_io,
    media::{self, Toolchain},
    timeline::*,
    ui::DesktopApp,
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
const REPORT: &str = "1 reconnected / 1 ambiguous / 1 not found / 1 incompatible / 0 links skipped";
fn tools() -> Toolchain {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    let exe = EXE
        .get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/missing-search-ui-followup-native");
            fs::create_dir_all(&root).unwrap();
            let exe = root.join(format!(
                "probe-{}{}",
                std::process::id(),
                std::env::consts::EXE_SUFFIX
            ));
            let output = Command::new("rustc")
                .arg("--edition=2024")
                .arg(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/support/missing_search_probe.rs"),
                )
                .arg("-o")
                .arg(&exe)
                .output()
                .expect("compile existing native probe");
            assert!(
                output.status.success(),
                "{}",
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
fn json(width: u32) -> String {
    format!(
        r#"{{"streams":[{{"index":2,"codec_type":"video","width":{width},"height":720,"avg_frame_rate":"24/1","time_base":"1/24000","start_pts":0,"nb_frames":"240"}}],"format":{{"format_name":"mov,mp4"}}}}"#
    )
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/missing-search-ui-followup-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn candidate(&self, name: &str, width: u32, blocked: bool) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"parser stand-in, not decoded media").unwrap();
        fs::write(path.with_extension("json"), json(width)).unwrap();
        if blocked {
            fs::write(path.with_extension("block"), b"block").unwrap();
        }
        path
    }
    fn project(&self, names: &[&str]) -> PathBuf {
        let mut p = Project::default();
        p.profile.frame_rate = Rate::new(24, 1).unwrap();
        for name in names {
            p.assets.insert(
                AssetId::new(*name).unwrap(),
                media::parse_asset_json(
                    json(1280).as_bytes(),
                    Path::new(&format!("missing/{name}.mp4")),
                )
                .unwrap(),
            );
        }
        let file = self.0.join("original.json");
        document_io::save_new(&file, &p).unwrap();
        file
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fn release(root: &Path) {
            if let Ok(entries) = fs::read_dir(root) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        release(&p);
                    } else if p.extension().is_some_and(|x| x == "block") {
                        let _ = fs::write(p.with_extension("release"), b"cleanup");
                    }
                }
            }
        }
        release(&self.0);
        for _ in 0..50 {
            if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}
struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
}
impl Editor {
    fn new(base: &Path) -> Self {
        let mut e = Self {
            app: DesktopApp::new(Some(tools()), base.into()),
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
        };
        e.frame(vec![]);
        e.frame(vec![]);
        e
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.input(events, None);
    }
    fn input(&mut self, events: Vec<egui::Event>, drop: Option<&Path>) {
        self.time += 0.15;
        let mut frame = eframe::Frame::_new_kittest();
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(self.time),
                events,
                dropped_files: drop
                    .map(|p| {
                        vec![egui::DroppedFile {
                            path: Some(p.into()),
                            ..Default::default()
                        }]
                    })
                    .unwrap_or_default(),
                ..Default::default()
            },
            |ctx| self.app.update(ctx, &mut frame),
        );
    }
    fn rect(&self, text: &str) -> Option<egui::Rect> {
        fn find(s: &egui::Shape, text: &str) -> Option<egui::Rect> {
            match s {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        self.output
            .shapes
            .iter()
            .rev()
            .find_map(|s| find(&s.shape, text))
    }
    fn click(&mut self, text: &str) {
        let pos = self
            .rect(text)
            .unwrap_or_else(|| panic!("actual widget {text:?} absent"))
            .center();
        self.frame(vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        self.frame(vec![]);
    }
    fn wait(&mut self, purpose: &str, ready: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.frame(vec![]);
            if ready(self) {
                return;
            }
            assert!(Instant::now() < deadline, "{purpose}");
            thread::sleep(Duration::from_millis(5));
        }
    }
    fn open(&mut self, file: &Path, missing: usize) {
        self.input(vec![], Some(file));
        let status = format!("Project opened: {missing} missing media files");
        self.wait("open baseline through actual dropped-file UI", |e| {
            e.rect(&status).is_some()
        });
    }
    fn search(&mut self) {
        self.click("File");
        self.click("Search missing media...");
        assert!(self.rect("Search missing media").is_some());
        self.click("Search and reconnect");
    }
}
fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn file_menu_completion_renders_actual_report_counts() {
    let f = Fixture::new();
    f.candidate("found.mp4", 1280, false);
    f.candidate("a/ambiguous.mp4", 1280, false);
    f.candidate("b/ambiguous.mp4", 1280, false);
    f.candidate("incompatible.mp4", 1920, false);
    let file = f.project(&["found", "ambiguous", "absent", "incompatible"]);
    let original = fs::read(&file).unwrap();
    let mut e = Editor::new(&f.0);
    e.open(&file, 4);
    e.search();
    e.click("File");
    e.wait("actual File menu completion report", |e| {
        e.rect(REPORT).is_some()
    });
    assert!(e.rect("Cancel media search").is_none());
    assert!(e.rect("Searching missing media...").is_none());
    assert_eq!(
        fs::read(&file).unwrap(),
        original,
        "search must not overwrite document"
    );
}

#[test]
fn file_menu_active_cancel_click_removes_progress_and_never_publishes_report() {
    let f = Fixture::new();
    let candidate = f.candidate("blocked.mp4", 1280, true);
    let file = f.project(&["blocked"]);
    let original = fs::read(&file).unwrap();
    let source = fs::read(&candidate).unwrap();
    let mut e = Editor::new(&f.0);
    e.open(&file, 1);
    e.search();
    e.wait("real blocked native probe must start", |_| {
        candidate.with_extension("started").is_file()
    });
    e.click("File");
    assert!(e.rect("Searching missing media...").is_some());
    e.click("Cancel media search");
    assert!(e.rect("Media search cancelled").is_some());
    assert!(e.rect("Searching missing media...").is_none());
    assert!(e.rect("Cancel media search").is_none());
    fs::write(candidate.with_extension("release"), b"release after cancel").unwrap();
    for _ in 0..12 {
        thread::sleep(Duration::from_millis(5));
        e.frame(vec![]);
    }
    assert!(e.rect("Media search cancelled").is_some());
    assert!(
        e.rect("0 reconnected / 0 ambiguous / 0 not found / 0 incompatible / 0 links skipped")
            .is_none()
    );
    assert!(
        e.rect("1 reconnected / 0 ambiguous / 0 not found / 0 incompatible / 0 links skipped")
            .is_none()
    );
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_eq!(fs::read(&candidate).unwrap(), source);
    // Reopening the original through the real UI must not ask to save changes:
    // cancellation must not have committed a path replacement/dirty transaction.
    e.open(&file, 1);
}
