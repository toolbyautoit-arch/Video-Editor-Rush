use super::markers::Editor;
use super::*;
use crate::render::timeline::capabilities::EncoderProbeEvent;
use crate::render::timeline::{EncodingBackend, ExportQuality, ExportSettings, VideoCodec};

fn editor() -> Editor {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app = populated();
    e.app.open_path_dialog(dialogs::PathKind::Export, None);
    e.frame(vec![]);
    e.frame(vec![]);
    e
}
fn settings(e: &Editor) -> &ExportSettings {
    let Some(Dialog::ConfiguredExport { settings, .. }) = &e.app.dialog else {
        panic!("configured export draft missing")
    };
    settings
}
fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
#[test]
fn actual_export_defaults_cpu_high_and_cancel_isolated() {
    let mut e = editor();
    assert_eq!(settings(&e).backend, EncodingBackend::Cpu);
    assert_eq!(settings(&e).quality, ExportQuality::High);
    assert_eq!(settings(&e).audio_bitrate_kbps, 320);
    assert!(e.rect("Export video").is_some());
    let project = e.app.studio.project.clone();
    let last = e.app.export_ui.last_settings.clone();
    let old = e.app.studio.export_options.clone();
    e.click("Rendered master (CPU)");
    assert_eq!(settings(&e).video_codec, VideoCodec::Ffv1);
    e.click("Cancel");
    assert!(e.app.dialog.is_none());
    assert_eq!(e.app.export_ui.last_settings, last);
    assert_eq!(e.app.studio.export_options, old);
    assert_eq!(e.app.studio.project, project);
}
#[test]
fn actual_unicode_path_never_rewritten_by_codec_selection() {
    let mut e = editor();
    let generated = dialogs::generated_path_text(&e.app.studio.base_dir.join("export.mp4"));
    let exact = "C:/workspace/caf\u{e9} \u{6771}\u{4eac} \u{1f642}.custom\u{a0}";
    e.type_text(&generated, exact);
    e.click("VP9 / WebM (CPU)");
    let Some(Dialog::ConfiguredExport { path, .. }) = &e.app.dialog else {
        panic!()
    };
    assert_eq!(path, exact);
    assert_eq!(e.app.export_ui.last_settings, ExportSettings::default());
}
#[test]
fn fake_capability_arrival_gates_hardware_without_resetting_selection() {
    let mut e = editor();
    e.app.tools_available = true; // Admission fixture; no real tool/probe is created.
    let (tx, rx) = std::sync::mpsc::channel();
    e.app.export_ui.set_test_events(rx);
    let requested = ExportSettings {
        backend: EncodingBackend::Nvenc,
        ..Default::default()
    };
    assert!(
        !e.app
            .configured_export_enabled("C:/workspace/new.mp4", &requested)
    );
    e.click("NVIDIA NVENC");
    assert_eq!(settings(&e).backend, EncodingBackend::Cpu);
    tx.send(EncoderProbeEvent::Checked {
        codec: VideoCodec::H264,
        backend: EncodingBackend::Nvenc,
        available: true,
        detail: "initialized test pair".into(),
    })
    .unwrap();
    e.frame(vec![]);
    assert!(
        e.app
            .configured_export_enabled("C:/workspace/new.mp4", &requested)
    );
    e.click("NVIDIA NVENC");
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    assert!(e.rect("NVENC uses constant QP (High: QP 18). QP and CPU CRF values are not cross-encoder equivalents.").is_some());
    tx.send(EncoderProbeEvent::Checked {
        codec: VideoCodec::H264,
        backend: EncodingBackend::Nvenc,
        available: false,
        detail: "driver unavailable".into(),
    })
    .unwrap();
    e.frame(vec![]);
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    assert!(
        !e.app
            .configured_export_enabled("C:/workspace/new.mp4", settings(&e))
    );
    assert!(e.rect("driver unavailable").is_some());
}
#[test]
fn closing_and_reopening_export_preserve_active_checks_and_completed_results() {
    let mut e = editor();
    e.app.tools_available = true;
    let (tx, rx) = std::sync::mpsc::channel();
    e.app.export_ui.set_test_events(rx);
    e.click("Cancel");
    e.app.open_path_dialog(dialogs::PathKind::Export, None);
    tx.send(EncoderProbeEvent::Checked {
        codec: VideoCodec::H264,
        backend: EncodingBackend::Nvenc,
        available: true,
        detail: "session verified".into(),
    })
    .unwrap();
    e.frame(vec![]);
    e.click("NVIDIA NVENC");
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    e.click("Cancel");
    tx.send(EncoderProbeEvent::Finished).unwrap();
    e.frame(vec![]);
    e.app.open_path_dialog(dialogs::PathKind::Export, None);
    e.click("NVIDIA NVENC");
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    assert!(
        e.rect("Checking runtime encoder initialization...")
            .is_none()
    );
    e.click("Refresh encoders");
    // No real toolchain in this fixture. Manual refresh invalidates old proof.
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    assert!(
        !e.app
            .configured_export_enabled("C:/workspace/new.mp4", settings(&e))
    );
}

#[test]
fn actual_export_submit_disabled_without_tools_and_preserves_snapshot() {
    let mut e = editor();
    let before = e.app.studio.project.clone();
    e.click("Export video");
    assert!(e.app.dialog.is_some());
    assert!(e.app.studio.jobs.is_empty());
    assert_eq!(e.app.studio.project, before);
}
#[test]
fn actual_profile_match_is_explicit_geometry_only_and_undoable() {
    let mut e = editor();
    e.click("Cancel");
    let asset = e.app.studio.project.assets.values_mut().next().unwrap();
    asset.video.as_mut().unwrap().width = 1920;
    asset.video.as_mut().unwrap().height = 1080;
    asset.video.as_mut().unwrap().frame_rate = crate::timeline::Rate {
        num: 30000,
        den: 1001,
    };
    let before = e.app.studio.project.profile.clone();
    e.app.dialog = Some(Dialog::Profile(before.clone()));
    e.frame(vec![]);
    assert!(e.rect("Match geometry only").is_some());
    assert_eq!(e.app.studio.project.profile, before);
    e.click("Match geometry only");
    assert_eq!(e.app.studio.project.profile.width, 1920);
    assert_eq!(e.app.studio.project.profile.frame_rate, before.frame_rate);
    e.app.studio.undo();
    assert_eq!(e.app.studio.project.profile, before);
}
#[test]
fn shift_delete_is_media_only_and_save_guarded() {
    let mut e = editor();
    e.click("Cancel");
    let before = e.app.studio.project.clone();
    e.app.studio.saving = true;
    e.frame(vec![key(egui::Key::Delete, egui::Modifiers::SHIFT)]);
    assert_eq!(e.app.studio.project, before);
    e.app.studio.saving = false;
    e.frame(vec![egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: egui::Modifiers::SHIFT,
    }]);
    e.frame(vec![key(egui::Key::Delete, egui::Modifiers::SHIFT)]);
    assert!(e.app.studio.project.tracks[0].clips.is_empty());
}
#[test]
fn center_shortcut_ignores_text_focus_modal_and_modified_f() {
    let mut app = populated();
    let ctx = egui::Context::default();
    app.dialog = Some(Dialog::Help);
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::F, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(ctx.input(|i| i.key_pressed(egui::Key::F)));
    app.dialog = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.text_edit_singleline(&mut app.search).request_focus();
        });
    });
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::F, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(ctx.input(|i| i.key_pressed(egui::Key::F)));
    ctx.memory_mut(|m| m.stop_text_input());
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::F, egui::Modifiers::SHIFT)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(ctx.input(|i| i.key_pressed(egui::Key::F)));
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::F, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(!ctx.input(|i| i.key_pressed(egui::Key::F)));
}
#[test]
fn profile_fps_controls_obey_marker_only_guard_and_catalog_allows_change() {
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app.studio.project.markers.push(crate::timeline::Marker {
        at: Frame(12),
        label: "Timing".into(),
    });
    e.app.dialog = Some(Dialog::Profile(e.app.studio.project.profile.clone()));
    e.frame(vec![]);
    e.click("30/1 fps");
    assert!(e.rect("25").is_none());
    e.click("Cancel");
    e.app.studio.project.markers.clear();
    e.app.studio.project.assets = populated().studio.project.assets.clone();
    e.app.dialog = Some(Dialog::Profile(e.app.studio.project.profile.clone()));
    e.frame(vec![]);
    e.click("30/1 fps");
    e.click("25");
    e.click("Apply profile");
    assert_eq!(
        e.app.studio.project.profile.frame_rate,
        crate::timeline::Rate { num: 25, den: 1 }
    );
}

#[test]
fn explicit_cpu_codec_choices_change_gpu_draft_only_on_labeled_action() {
    let mut e = editor();
    let (tx, rx) = std::sync::mpsc::channel();
    e.app.export_ui.set_test_events(rx);
    tx.send(EncoderProbeEvent::Checked {
        codec: VideoCodec::H264,
        backend: EncodingBackend::Nvenc,
        available: true,
        detail: "fixture initialized".into(),
    })
    .unwrap();
    e.frame(vec![]);
    e.click("NVIDIA NVENC");
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    e.click("Source lossless");
    assert!(settings(&e).source_lossless());
    assert!(
        e.rect(crate::ui::export_settings::SOURCE_LOSSLESS_HINT)
            .is_some()
    );
    e.click("CPU");
    assert_eq!(settings(&e).quality, ExportQuality::High);
    e.click("NVIDIA NVENC");
    e.click("Source lossless");
    e.click("HEVC / MP4");
    assert_eq!(settings(&e).quality, ExportQuality::High);
    assert_eq!(settings(&e).backend, EncodingBackend::Nvenc);
    e.click("VP9 / WebM (CPU)");
    assert_eq!(settings(&e).backend, EncodingBackend::Cpu);
    assert_eq!(settings(&e).video_codec, VideoCodec::Vp9);
    e.click("Rendered master (CPU)");
    assert_eq!(settings(&e).backend, EncodingBackend::Cpu);
    assert_eq!(settings(&e).quality, ExportQuality::Lossless);
    assert_eq!(e.app.export_ui.last_settings, ExportSettings::default());
}
#[test]
fn export_actions_stay_on_screen_with_expanded_diagnostics_and_custom_quality() {
    let mut e = editor();
    e.app.tools_available = true;
    let (tx, rx) = std::sync::mpsc::channel();
    e.app.export_ui.set_test_events(rx);
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        for backend in [
            EncodingBackend::Nvenc,
            EncodingBackend::Qsv,
            EncodingBackend::Amf,
        ] {
            tx.send(EncoderProbeEvent::Checked {
                codec,
                backend,
                available: false,
                detail: "encoder not listed; driver/device initialization unavailable\n".repeat(12),
            })
            .unwrap();
        }
    }
    if let Some(Dialog::ConfiguredExport { settings, .. }) = &mut e.app.dialog {
        settings.backend = EncodingBackend::Nvenc;
        settings.quality = ExportQuality::Quantizer(18);
    }
    e.frame(vec![]);
    // The warning/custom-quality layout changes the modal's centered position.
    // Settle before pointer-down; otherwise the first header click misses it.
    for _ in 0..10 {
        e.frame(vec![]);
    }
    e.click("Encoder diagnostics");
    let anchor =
        "These checks test encoder startup. GPU decoding depends on the source and timeline.";
    assert!(e.rect(anchor).is_some(), "diagnostics must actually expand");
    e.frame(vec![]);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 760.0));
    for label in ["Cancel", "Export video"] {
        let rect = e
            .rect(label)
            .unwrap_or_else(|| panic!("{label} clipped by expanded form"));
        assert!(
            screen.contains_rect(rect),
            "{label} outside viewport: {rect:?}"
        );
    }
    assert!(
        e.rect("Full path").is_some(),
        "form scrolls instead of growing above viewport"
    );
    let initial_y = e.rect(anchor).unwrap().top();
    assert!(
        e.rect("Review project profile...").is_none(),
        "overflowing bottom initially clipped"
    );
    let form = e.rect("Full path").unwrap().center();
    e.frame(vec![
        egui::Event::PointerMoved(form),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -12.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..5 {
        e.frame(vec![]);
    }
    assert!(
        e.rect(anchor).unwrap().top() < initial_y - 3.0,
        "wheel must translate rendered form content"
    );
    for _ in 0..6 {
        e.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -2500.0),
            modifiers: egui::Modifiers::NONE,
        }]);
        e.frame(vec![]);
        e.frame(vec![]);
    }
    assert!(
        e.rect("Review project profile...").is_some(),
        "bottom content must become reachable"
    );
    assert!(
        e.rect("Full path").is_none(),
        "overflowing form must actually scroll"
    );
    for label in ["Cancel", "Export video"] {
        assert!(
            screen.contains_rect(
                e.rect(label)
                    .expect("actions remain outside scrolling body")
            )
        );
    }
    e.click("Cancel");
    assert!(e.app.dialog.is_none());
}
#[test]
fn shift_delete_never_removes_caption_or_transition() {
    let mut app = populated();
    app.studio.add_subtitle_track();
    let track = app.studio.project.subtitle_tracks[0].id.clone();
    app.studio.add_subtitle(&track);
    let cue = app.studio.project.subtitle_tracks[0].cues[0].id.clone();
    app.studio.select_subtitle(&track, &cue);
    let before = app.studio.project.clone();
    let ctx = egui::Context::default();
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::Delete, egui::Modifiers::SHIFT)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert_eq!(app.studio.project, before);
    assert!(app.studio.selected_subtitle().is_some());
    let mut app = populated();
    app.studio.edit(Edit::Split {
        clip: "test-clip".into(),
        at: Frame(90),
        right_id: "right".into(),
    });
    app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "test-clip".into(),
    }));
    app.studio.add_crossfade(Frame(10));
    let id = app.studio.project.transitions[0].id.clone();
    app.studio.select_transition(&id);
    let before = app.studio.project.clone();
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::Delete, egui::Modifiers::SHIFT)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert_eq!(app.studio.project, before);
    assert!(app.studio.selected_transition().is_some());
}
#[test]
fn center_f_is_not_consumed_during_native_pointer_capture() {
    let mut app = populated();
    app.timeline.caption_capture = true;
    let ctx = egui::Context::default();
    let _ = ctx.run(
        egui::RawInput {
            events: vec![key(egui::Key::F, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(
        ctx.input(|i| i.key_pressed(egui::Key::F)),
        "F belongs to no shortcut while a native drag owns input"
    );
}
// Full-shell lifecycle regressions deliberately use rendered geometry and native wheel input,
// not TimelineState's private follow implementation or a manufactured ScrollArea ID.
struct TimelineShell {
    app: DesktopApp,
    ctx: egui::Context,
    output: egui::FullOutput,
    time: f64,
    origin: f32,
}
impl TimelineShell {
    fn new() -> Self {
        let mut app = populated();
        app.studio.edit(Edit::Move {
            clip: "test-clip".into(),
            track: "track-1".into(),
            start: Frame(4000),
        });
        // Even an empty New document still overflows at this zoom, so clamping
        // an old offset cannot accidentally satisfy the reset assertion.
        app.timeline.zoom = 8.0;
        app.studio.dirty = false;
        let mut shell = Self {
            app,
            ctx: Default::default(),
            output: Default::default(),
            time: 0.0,
            origin: 0.0,
        };
        shell.frame(vec![]);
        shell.frame(vec![]);
        shell.origin = shell.ruler().0.left();
        shell
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 1.0 / 60.0;
        let modifiers = events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        self.output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(self.time),
                modifiers,
                events,
                ..Default::default()
            },
            |ctx| self.app.show(ctx),
        );
    }
    fn shape(&self, predicate: impl Fn(&egui::Shape) -> bool) -> (&egui::Shape, egui::Rect) {
        fn find<'a>(
            shape: &'a egui::Shape,
            predicate: &impl Fn(&egui::Shape) -> bool,
        ) -> Option<&'a egui::Shape> {
            if predicate(shape) {
                return Some(shape);
            }
            if let egui::Shape::Vec(children) = shape {
                children.iter().find_map(|shape| find(shape, predicate))
            } else {
                None
            }
        }
        self.output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape, &predicate).map(|found| (found, shape.clip_rect)))
            .expect("actual timeline shape")
    }
    // egui dims disabled modal backgrounds; keep exact paint-color identification.
    fn timeline_paint_color(&self, color: egui::Color32) -> egui::Color32 {
        if self.app.dialog.is_some() || self.app.pending_save.is_some() || self.app.studio.saving {
            color.gamma_multiply(self.ctx.style().visuals.disabled_alpha())
        } else {
            color
        }
    }
    fn ruler(&self) -> (egui::Rect, egui::Rect) {
        let color = self.timeline_paint_color(crate::ui::PANEL);
        let (egui::Shape::Rect(rect), clip) =
            self.shape(|shape| matches!(shape, egui::Shape::Rect(rect) if rect.fill == color && rect.rect.height() == 27.0))
        else {
            unreachable!()
        };
        (rect.rect, clip)
    }
    fn offset(&self) -> f32 {
        self.origin - self.ruler().0.left()
    }
    fn assert_head_visible(&self) {
        let color = self.timeline_paint_color(AMBER);
        let (egui::Shape::LineSegment { points, .. }, clip) = self.shape(|shape| {
            matches!(shape, egui::Shape::LineSegment { points, stroke }
if stroke.color == color && stroke.width == 1.5
&& points[0].x == points[1].x && points[1].y - points[0].y > 30.0)
        }) else {
            unreachable!()
        };
        assert!(
            clip.contains(points[0] + egui::vec2(0.0, 8.0)),
            "playhead {} must be visible in first replacement frame: {:?}, clip {:?}",
            self.app.studio.playhead,
            points,
            clip
        );
    }
    fn label(&self, label: &str) -> Option<egui::Rect> {
        self.output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    let rect = text.galley.rect.translate(text.pos.to_vec2());
                    shape.clip_rect.contains(rect.center()).then_some(rect)
                }
                _ => None,
            })
    }
    fn click(&mut self, label: &str) {
        self.frame(vec![]);
        self.frame(vec![]);
        let pos = self
            .label(label)
            .unwrap_or_else(|| panic!("missing actual widget {label}"))
            .center();
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        self.frame(vec![]);
    }
    fn manual_scroll(&mut self) {
        let (ruler, clip) = self.ruler();
        let pos = egui::pos2(clip.center().x, ruler.top() + 60.0);
        self.frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-1600.0, 0.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        for _ in 0..30 {
            self.frame(vec![]);
        }
        assert!(
            self.offset() > 1000.0,
            "native horizontal wheel must move the timeline"
        );
        assert!(
            self.label("Follow paused").is_some(),
            "manual navigation suspends follow"
        );
    }
    fn wait_for(&mut self, ready: impl Fn(&DesktopApp) -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !ready(&self.app) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.frame(vec![]);
        }
        assert!(
            ready(&self.app),
            "async operation did not finish: {}",
            self.app.studio.status
        );
    }
}
struct LifecycleFiles(PathBuf);
impl LifecycleFiles {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&root).unwrap();
        let dir = root.join(format!(
            "ui-lifecycle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for LifecycleFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn full_shell_new_shortcut_resets_manual_view_and_preserves_follow_preference() {
    let mut shell = TimelineShell::new();
    shell.click("Follow playhead"); // User preference is off, independently of suspension.
    shell.manual_scroll();
    let zoom = shell.app.timeline.zoom;
    let old_project = shell.app.studio.project.clone();
    let old_epoch = shell.app.studio.gesture_stamp().0;
    shell.frame(vec![key(egui::Key::N, egui::Modifiers::COMMAND)]);
    assert!(shell.app.studio.project.assets.is_empty());
    assert_ne!(shell.app.studio.gesture_stamp().0, old_epoch);
    assert_eq!(shell.app.studio.playhead, 0);
    assert_eq!(shell.app.timeline.zoom, zoom);
    shell.assert_head_visible();
    assert!(
        shell.offset().abs() < 1.0,
        "New must discard the old persisted offset"
    );
    assert!(shell.label("Follow paused").is_none());
    // A long fixture in the replacement distinguishes preserved Follow-off from
    // a reset to the default-on preference without inspecting private state.
    shell.app.studio.project = old_project;
    shell.app.seek_ui(3000);
    shell.frame(vec![]);
    shell.frame(vec![]);
    assert!(shell.offset().abs() < 1.0, "New must preserve Follow-off");
}
#[test]
fn full_shell_saved_new_resets_before_first_timeline_paint() {
    let mut shell = TimelineShell::new();
    shell.manual_scroll();
    shell.app.pending_save = Some(Intent::New);
    shell.frame(vec![]);
    assert!(shell.app.pending_save.is_none());
    assert!(shell.app.studio.project.assets.is_empty());
    assert_eq!(shell.app.studio.playhead, 0);
    shell.assert_head_visible();
    assert!(
        shell.offset().abs() < 1.0,
        "pending Save/New must reset before painting"
    );
    assert!(shell.label("Follow paused").is_none());
}
#[test]
fn full_shell_successful_async_open_resets_frozen_view_and_drops_old_center() {
    let files = LifecycleFiles::new();
    let mut shell = TimelineShell::new();
    let mut replacement = shell.app.studio.project.clone();
    replacement.notes = "replacement document".into();
    let path = files.0.join("replacement.json");
    crate::document_io::save_new(&path, &replacement).unwrap();
    shell.manual_scroll();
    let offset = shell.offset();
    shell.app.studio.playhead = 3000;
    shell.app.center_playhead_ui();
    shell.app.dialog = Some(Dialog::Help); // Keep the old intent queued and geometry frozen.
    shell.frame(vec![]);
    assert_eq!(shell.offset(), offset);
    shell.app.perform_intent(Intent::Open(path), &shell.ctx);
    shell.wait_for(|app| app.studio.project.notes == "replacement document");
    assert_eq!(shell.app.studio.playhead, 0);
    shell.assert_head_visible();
    assert!(
        shell.offset().abs() < 1.0,
        "successful Open resets even under a modal"
    );
    assert!(shell.label("Follow paused").is_none());
    // A stale Center would now navigate the replacement when its modal unfreezes.
    shell.app.studio.playhead = 3000;
    shell.app.dialog = None;
    shell.frame(vec![]);
    shell.frame(vec![]);
    assert!(
        shell.offset().abs() < 1.0,
        "old-document Center must not survive Open"
    );
}
#[test]
fn full_shell_failed_and_cancelled_open_keep_manual_view_and_pending_center() {
    let files = LifecycleFiles::new();
    let mut shell = TimelineShell::new();
    shell.manual_scroll();
    let offset = shell.offset();
    let project = shell.app.studio.project.clone();
    let epoch = shell.app.studio.gesture_stamp().0;
    let missing = files.0.join("missing.json");
    shell.app.studio.dirty = true;
    shell
        .app
        .request_intent(Intent::Open(missing.clone()), &shell.ctx);
    shell.frame(vec![]);
    assert!(matches!(
        shell.app.dialog,
        Some(Dialog::Confirm(Intent::Open(_)))
    ));
    shell.click("Cancel");
    assert!(shell.app.dialog.is_none());
    assert_eq!(shell.app.studio.gesture_stamp().0, epoch);
    assert_eq!(
        shell.offset(),
        offset,
        "cancelled replacement preserves scroll"
    );
    assert!(shell.label("Follow paused").is_some());
    shell
        .app
        .perform_intent(Intent::Open(missing.clone()), &shell.ctx);
    shell.frame(vec![]); // Queue-time invalidation is not a successful replacement.
    assert_eq!(
        shell.offset(),
        offset,
        "Open admission must not reset the viewport"
    );
    shell.wait_for(|app| app.studio.status.starts_with("Error opening:"));
    assert_eq!(shell.app.studio.project, project);
    assert_eq!(shell.offset(), offset, "failed Open preserves scroll");
    assert!(
        shell.label("Follow paused").is_some(),
        "failed Open preserves manual suspension"
    );
    shell.app.dialog = Some(Dialog::Help);
    shell.app.seek_ui(3000);
    shell.app.center_playhead_ui();
    shell.frame(vec![]);
    assert_eq!(shell.offset(), offset);
    shell.app.perform_intent(Intent::Open(missing), &shell.ctx);
    shell.wait_for(|app| app.studio.status.starts_with("Error opening:"));
    assert_eq!(shell.offset(), offset);
    shell.app.dialog = None;
    shell.frame(vec![]);
    shell.frame(vec![]);
    shell.assert_head_visible();
    assert!(
        shell.offset() > offset + 1000.0,
        "failed Open must retain queued Center for the unchanged document"
    );
}
fn competing_sources(audio_bin: bool) -> Editor {
    let mut e = editor();
    e.click("Cancel");
    let clip_id = e.app.studio.selected_clip().unwrap().asset_id.clone();
    let mut bin = e.app.studio.project.assets[&clip_id].clone();
    bin.path = "bin-A.mp4".into();
    if audio_bin {
        bin.video = None;
        bin.audio = Some(crate::timeline::AudioInfo {
            stream_index: 0,
            codec: "pcm_s16le".into(),
            sample_rate: 48000,
            channels: 2,
            time_base: crate::timeline::Rate { num: 1, den: 48000 },
            start_pts: 0,
        });
    }
    let id = crate::timeline::AssetId::new("bin-A").unwrap();
    e.app.studio.project.assets.insert(id.clone(), bin);
    e.app.selected_asset = Some(id);
    let clip = e.app.studio.project.assets.get_mut(&clip_id).unwrap();
    clip.path = "clip-B.mp4".into();
    clip.video.as_mut().unwrap().width = 640;
    clip.video.as_mut().unwrap().height = 360;
    e.app.studio.project.profile.width = 1920;
    e.app.studio.project.profile.height = 1080;
    e.app.dialog = Some(Dialog::Profile(e.app.studio.project.profile.clone()));
    // Allow the centered modal to settle before clicking its real geometry.
    for _ in 0..10 {
        e.frame(vec![]);
    }
    e
}
#[test]
fn conflicting_references_have_named_actions_and_apply_the_clicked_geometry() {
    for (label, width, height) in [
        ("Match timeline clip: clip-B.mp4", 640, 360),
        ("Match media bin: bin-A.mp4", 1280, 720),
    ] {
        let mut e = competing_sources(false);
        let before = e.app.studio.project.profile.clone();
        assert!(e.rect("Match timeline clip: clip-B.mp4").is_some());
        assert!(e.rect("Match media bin: bin-A.mp4").is_some());
        assert!(
            e.rect("Reference: timeline clip: clip-B.mp4 [source-1]")
                .is_some()
        );
        assert!(e.rect("Reference: media bin: bin-A.mp4 [bin-A]").is_some());
        assert!(
            e.rect("Match selected source").is_none(),
            "no ambiguous shared action"
        );
        assert!(e.rect("Proposed: 640 x 360 | 30/1 fps").is_some());
        assert!(e.rect("Proposed: 1280 x 720 | 30/1 fps").is_some());
        assert_eq!(e.app.studio.project.profile, before);
        e.click(label);
        assert_eq!(e.app.studio.project.profile.width, width);
        assert_eq!(e.app.studio.project.profile.height, height);
        assert_eq!(e.app.studio.project.profile.frame_rate, before.frame_rate);
    }
}
#[test]
fn ineligible_bin_does_not_hide_eligible_timeline_reference() {
    let mut e = competing_sources(true);
    let before = e.app.studio.project.profile.clone();
    assert!(e.rect("Match timeline clip: clip-B.mp4").is_some());
    e.click("Match media bin: bin-A.mp4");
    assert_eq!(e.app.studio.project.profile, before);
    e.click("Match timeline clip: clip-B.mp4");
    assert_eq!(e.app.studio.project.profile.width, 640);
    assert_eq!(e.app.studio.project.profile.height, 360);
}
#[test]
fn source_resolution_default_is_visible_and_keeps_live_profile() {
    let mut e = editor();
    let before = e.app.studio.project.clone();
    assert!(e.rect("KEEP SOURCE RESOLUTION (default)").is_some());
    assert!(
        e.rect("Output: 1280 x 720 | 30/1 fps (current project FPS)")
            .is_some()
    );
    e.click("Cancel");
    assert_eq!(e.app.studio.project, before);
}

fn resolution_draft(
    app: &DesktopApp,
) -> (
    Option<crate::render::timeline::ExportResolution>,
    Vec<crate::timeline::AssetId>,
    (u64, u64),
) {
    match app.dialog.as_ref().unwrap() {
        Dialog::ConfiguredExport {
            resolution,
            candidates,
            stamp,
            ..
        } => (resolution.clone(), candidates.clone(), *stamp),
        _ => panic!("missing draft"),
    }
}
fn proposed(app: &DesktopApp) -> Result<crate::timeline::Profile, String> {
    let (resolution, candidates, stamp) = resolution_draft(app);
    app.export_resolution_profile(&resolution, &candidates, stamp)
}
fn add_resolution_source(
    app: &mut DesktopApp,
    id: &str,
    width: u32,
    height: u32,
) -> crate::timeline::AssetId {
    let id = crate::timeline::AssetId::new(id).unwrap();
    let mut asset = app.studio.project.assets.values().next().unwrap().clone();
    asset.path = "same.mp4".into();
    let video = asset.video.as_mut().unwrap();
    video.width = width;
    video.height = height;
    app.studio.project.assets.insert(id.clone(), asset);
    let mut clip = app.studio.project.tracks[0].clips[0].clone();
    clip.id = format!("clip-{id}");
    clip.asset_id = id.clone();
    clip.start = Frame(200);
    app.studio.project.tracks[1].kind = TrackKind::Video;
    app.studio.project.tracks[1].clips.push(clip);
    id
}
#[test]
fn resolution_default_zero_one_many_duplicates_hidden() {
    use crate::render::timeline::ExportResolution;
    let mut empty = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    empty.studio.project.assets = populated().studio.project.assets.clone();
    empty.open_path_dialog(dialogs::PathKind::Export, None);
    assert_eq!(resolution_draft(&empty).0, Some(ExportResolution::Project));
    assert!(resolution_draft(&empty).1.is_empty());
    let mut app = populated();
    let id = app.studio.selected_clip().unwrap().asset_id.clone();
    let mut duplicate = app.studio.project.tracks[0].clips[0].clone();
    duplicate.id = "duplicate".into();
    duplicate.start = Frame(200);
    app.studio.project.tracks[1].kind = TrackKind::Video;
    app.studio.project.tracks[1].clips.push(duplicate);
    app.studio.project.tracks[1].hidden = true;
    app.studio.project.tracks[1].muted = true;
    app.studio.project.tracks[1].locked = true;
    app.open_path_dialog(dialogs::PathKind::Export, None);
    assert_eq!(
        resolution_draft(&app).0,
        Some(ExportResolution::Source(id.clone()))
    );
    assert_eq!(resolution_draft(&app).1, vec![id.clone()]);
    let second = add_resolution_source(&mut app, "another", 1080, 1920);
    app.selected_asset = Some(second.clone());
    app.open_path_dialog(dialogs::PathKind::Export, None);
    assert_eq!(resolution_draft(&app).0, None);
    assert_eq!(resolution_draft(&app).1, vec![second, id]);
    assert!(
        proposed(&app)
            .unwrap_err()
            .contains("Choose a named source")
    );
}
#[test]
fn named_mixed_portrait_landscape_and_project_override_do_not_edit_document() {
    use crate::render::timeline::ExportResolution;
    let mut e = Editor::new(egui::vec2(1000.0, 760.0));
    e.app = populated();
    let id = e.app.studio.selected_clip().unwrap().asset_id.clone();
    e.app.studio.project.assets.get_mut(&id).unwrap().path = "same.mp4".into();
    let portrait = add_resolution_source(&mut e.app, "portrait", 1080, 1920);
    e.app.open_path_dialog(dialogs::PathKind::Export, None);
    let before = e.app.studio.project.clone();
    let revision = e.app.studio.preview_revision;
    e.frame(vec![]);
    e.frame(vec![]);
    e.click("Choose a named source...");
    let label = e.app.export_source_label(&portrait);
    assert_ne!(label, e.app.export_source_label(&id));
    e.click(&label);
    assert_eq!(
        resolution_draft(&e.app).0,
        Some(ExportResolution::Source(portrait))
    );
    assert_eq!(
        (
            proposed(&e.app).unwrap().width,
            proposed(&e.app).unwrap().height
        ),
        (1080, 1920)
    );
    assert!(
        e.rect("Output: 1080 x 1920 | 30/1 fps (current project FPS)")
            .is_some()
    );
    e.app.selected_asset = Some(id);
    e.app.studio.select(None);
    assert_eq!(proposed(&e.app).unwrap().height, 1920);
    e.click(&label);
    e.click("Project resolution (explicit override)");
    assert_eq!(proposed(&e.app).unwrap(), before.profile);
    assert_eq!(e.app.studio.project, before);
    assert_eq!(e.app.studio.preview_revision, revision);
}
#[test]
fn source_2k_and_native_240fps_keep_current_rational_time_grid() {
    let mut app = populated();
    let video = app
        .studio
        .project
        .assets
        .values_mut()
        .next()
        .unwrap()
        .video
        .as_mut()
        .unwrap();
    video.width = 2048;
    video.height = 1080;
    video.frame_rate = crate::timeline::Rate { num: 240, den: 1 };
    app.studio.project.profile.frame_rate = crate::timeline::Rate {
        num: 30000,
        den: 1001,
    };
    app.open_path_dialog(dialogs::PathKind::Export, None);
    let before = app.studio.project.clone();
    let profile = proposed(&app).unwrap();
    assert_eq!((profile.width, profile.height), (2048, 1080));
    assert_eq!(profile.frame_rate, before.profile.frame_rate);
    assert_eq!(app.studio.project, before);
}
#[test]
fn invalid_sole_source_never_falls_back_and_removed_reference_errors() {
    use crate::render::timeline::ExportResolution;
    for width in [2049, 4098, 14] {
        let mut app = populated();
        let id = app.studio.selected_clip().unwrap().asset_id.clone();
        app.studio
            .project
            .assets
            .get_mut(&id)
            .unwrap()
            .video
            .as_mut()
            .unwrap()
            .width = width;
        app.open_path_dialog(dialogs::PathKind::Export, None);
        assert_eq!(resolution_draft(&app).0, Some(ExportResolution::Source(id)));
        assert!(proposed(&app).is_err());
        if let Some(Dialog::ConfiguredExport { resolution, .. }) = &mut app.dialog {
            *resolution = Some(ExportResolution::Project);
        }
        assert_eq!(proposed(&app).unwrap(), app.studio.project.profile);
    }
    let mut app = populated();
    app.open_path_dialog(dialogs::PathKind::Export, None);
    let captured = resolution_draft(&app).0;
    app.studio.project.tracks[0].clips.clear();
    assert!(proposed(&app).is_err());
    assert_eq!(resolution_draft(&app).0, captured);
}
#[test]
fn stale_stamp_requires_reopening_even_after_undo() {
    let mut app = populated();
    app.open_path_dialog(dialogs::PathKind::Export, None);
    let before = app.studio.project.clone();
    app.studio.edit(Edit::SetNotes {
        notes: "intervening".into(),
    });
    assert!(proposed(&app).unwrap_err().contains("reopen Export"));
    app.studio.undo();
    assert_eq!(app.studio.project, before);
    assert!(proposed(&app).is_err());
    app.open_path_dialog(dialogs::PathKind::Export, None);
    assert!(proposed(&app).is_ok());
}

#[test]
fn actual_unresolved_invalid_and_stale_resolution_submit_and_escape_are_safe() {
    for mode in ["unresolved", "invalid", "stale"] {
        let mut e = Editor::new(egui::vec2(1000.0, 760.0));
        e.app = populated();
        e.app.tools_available = true; // CPU admission only; no tool/probe started.
        if mode == "unresolved" {
            add_resolution_source(&mut e.app, "second", 1080, 1920);
        } else if mode == "invalid" {
            e.app
                .studio
                .project
                .assets
                .values_mut()
                .next()
                .unwrap()
                .video
                .as_mut()
                .unwrap()
                .width = 2049;
        }
        e.app.open_path_dialog(dialogs::PathKind::Export, None);
        if mode == "stale" {
            e.app.studio.edit(Edit::SetNotes {
                notes: "changed".into(),
            });
        }
        let before = e.app.studio.project.clone();
        for _ in 0..5 {
            e.frame(vec![]);
        }
        assert!(proposed(&e.app).is_err());
        // Click the footer action, not the identically named heading.
        let pos = e
            .output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Export video" => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                }
                _ => None,
            })
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        for pressed in [true, false] {
            e.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(e.app.dialog.is_some(), "{mode} must not submit");
        assert!(e.app.studio.jobs.is_empty());
        assert_eq!(e.app.studio.project, before);
        e.frame(vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
        assert!(e.app.dialog.is_none());
        assert_eq!(e.app.studio.project, before);
    }
}
