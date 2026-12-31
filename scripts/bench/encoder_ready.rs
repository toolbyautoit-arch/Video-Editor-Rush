//! Headless egui Export click to first successful NVIDIA selection.
//! Run with an existing single-source Rush project with media on the timeline.
//! Usage: encoder-ready PROJECT.json [idle-ms=3000] [opens=3]
//! Only opens a project and cancels each draft. No video is exported.
//! Link the candidate's release shotcut and matching eframe rlibs.
use eframe::{App, egui};
use shotcut::{media::Toolchain, ui::DesktopApp};
use std::{
    env,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Editor {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
}

impl Editor {
    fn run(&mut self, events: Vec<egui::Event>, path: Option<PathBuf>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 900.),
            )),
            events,
            dropped_files: path
                .map(|p| egui::DroppedFile {
                    path: Some(p),
                    ..Default::default()
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        self.output = self.ctx.run(input, |ctx| {
            self.app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
    }
    fn find(&self, label: &str) -> Option<egui::Pos2> {
        self.output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(g) if g.galley.text() == label => {
                    Some(g.galley.rect.translate(g.pos.to_vec2()).center())
                }
                _ => None,
            })
    }
    fn click(&mut self, label: &str) {
        let pos = self
            .find(label)
            .unwrap_or_else(|| panic!("missing {label}"));
        self.run(vec![egui::Event::PointerMoved(pos)], None);
        for pressed in [true, false] {
            self.run(
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
                None,
            );
        }
        self.run(vec![], None);
    }
    fn wait(&mut self, until: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !until(self) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for UI response"
            );
            thread::sleep(Duration::from_millis(8));
            self.run(vec![], None);
        }
    }
    fn select(&mut self, encoder: &str) {
        let label = format!("Selected video encoder: NVIDIA NVENC (GPU) · {encoder}");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.click("NVIDIA NVENC");
            if self.find(&label).is_some() {
                return;
            }
            assert!(Instant::now() < deadline, "{encoder} unavailable");
            thread::sleep(Duration::from_millis(8));
        }
    }
}

fn main() {
    let mut args = env::args_os().skip(1);
    let project = std::path::absolute(args.next().expect("project.json")).unwrap();
    let mut number = |fallback| {
        args.next()
            .map(|arg| arg.to_str().unwrap().parse::<u64>().unwrap())
            .unwrap_or(fallback)
    };
    let idle = number(3000);
    let opens = number(3);
    let tools = Toolchain::discover().unwrap();
    eprintln!("FFmpeg {}", tools.ffmpeg.display());
    let launch = Instant::now();
    let mut editor = Editor {
        app: DesktopApp::new(Some(tools), project.parent().unwrap().to_owned()),
        ctx: Default::default(),
        output: Default::default(),
    };
    editor.run(vec![], Some(project));
    editor.wait(|e| e.find("1/1 source files").is_some());
    editor.wait(|_| launch.elapsed() >= Duration::from_millis(idle));
    println!("open,uptime_ms,h264_nvenc_ms,both_nvenc_ms,all_ms");
    for index in 1..=opens {
        let start = Instant::now();
        let ms = || start.elapsed().as_secs_f64() * 1000.;
        editor.click("Export…");
        editor.wait(|e| e.find("NVIDIA NVENC").is_some());
        editor.select("h264_nvenc");
        let h264 = ms();
        editor.click("CPU");
        editor.click("HEVC / MP4");
        editor.select("hevc_nvenc");
        let both = ms();
        editor.wait(|e| {
            e.find("Checking runtime encoder initialization...")
                .is_none()
        });
        println!(
            "{index},{:.3},{h264:.3},{both:.3},{:.3}",
            start.duration_since(launch).as_secs_f64() * 1000.,
            ms()
        );
        editor.click("Cancel");
        editor.run(vec![], None);
    }
}
