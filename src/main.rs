#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

use shotcut::{media::Toolchain, ui::DesktopApp};

fn main() -> eframe::Result {
    // Discovery is intentionally startup-only; update() never performs filesystem IO.
    let discovery = Toolchain::discover();
    let (tools, error) = match discovery {
        Ok(tools) => (Some(tools), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 900.0])
            .with_min_inner_size([1000.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Video Editor Rush",
        options,
        Box::new(move |_cc| {
            let mut app = DesktopApp::new(tools, base_dir);
            if let Some(error) = error {
                app.set_tool_error(error);
            }
            Ok(Box::new(app))
        }),
    )
}
