mod chapter_dispatch;
mod chapter_text;
mod interaction;
mod marker_large_list;
mod media_bins;
mod missing_search;

use super::*;
use crate::timeline::{Edit, Frame, TrackKind};
fn render(app: &mut DesktopApp, size: egui::Vec2) -> egui::FullOutput {
    let ctx = egui::Context::default();
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        },
        |ctx| app.show(ctx),
    )
}
#[test]
fn shell_button_text_meets_contrast_in_each_enabled_state() {
    fn luminance(color: Color32) -> f32 {
        let c = egui::Rgba::from(color);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
    }

    fn check(name: &str, text: Color32, fill: Color32) {
        let (fg, bg) = (luminance(text), luminance(fill));
        let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
        assert!(contrast >= 4.5, "{name} button contrast {contrast:.2}:1");
    }

    let ctx = egui::Context::default();
    DesktopApp::new(None, PathBuf::new()).style(&ctx);
    let style = ctx.style();
    let widgets = &style.visuals.widgets;
    for (name, state) in [
        ("inactive", &widgets.inactive),
        ("hovered", &widgets.hovered),
        ("active", &widgets.active),
        ("open", &widgets.open),
    ] {
        check(name, state.text_color(), state.weak_bg_fill);
    }
    // egui replaces both button colors when a tab or toggle is selected.
    let selection = &style.visuals.selection;
    check("selected", selection.stroke.color, selection.bg_fill);
}

#[test]
fn shell_renders_at_supported_window_sizes() {
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
        app.set_tool_error("test diagnostics".into());
        let output = render(&mut app, size);
        assert!(!output.shapes.is_empty());
        assert_eq!(app.studio.project.tracks.len(), 2);
        assert!(!app.tools_available);
    }
}
#[test]
fn absent_preview_records_revision_without_texture() {
    let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    let ctx = egui::Context::default();
    app.studio.preview_revision = 7;
    app.update_texture(&ctx);
    assert_eq!(app.texture_revision, Some(7));
    assert!(app.texture.is_none());
}
#[test]
fn import_is_disabled_while_save_pending() {
    let mut app = DesktopApp::new(
        Some(Toolchain {
            ffmpeg: "unused-ffmpeg".into(),
            ffprobe: "unused-ffprobe".into(),
        }),
        PathBuf::from("C:/workspace"),
    );
    assert!(app.import_enabled());
    app.studio.saving = true;
    assert!(!app.import_enabled());
}
#[test]
fn dirty_new_requires_confirmation_and_cancel_preserves_project() {
    let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    app.studio.edit(Edit::SetNotes {
        notes: "keep me".into(),
    });
    app.request_intent(Intent::New, &egui::Context::default());
    assert!(matches!(app.dialog, Some(Dialog::Confirm(Intent::New))));
    app.dialog = None;
    assert_eq!(app.studio.project.notes, "keep me");
}
#[test]
fn failed_pending_save_never_performs_destructive_intent() {
    let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    app.studio.edit(Edit::SetNotes {
        notes: "unsaved".into(),
    });
    app.pending_save = Some(Intent::New);
    app.finish_pending_save(&egui::Context::default());
    assert_eq!(app.studio.project.notes, "unsaved");
    assert!(app.pending_save.is_none());
}
#[test]
fn populated_track_controls_and_all_inspector_tabs_render() {
    let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    app.studio.add_track(TrackKind::Video);
    app.studio.edit(Edit::AddMarker {
        marker: crate::timeline::Marker {
            at: Frame(45),
            label: "Cut".into(),
        },
    });
    for tab in [
        InspectorTab::Properties,
        InspectorTab::Filters,
        InspectorTab::Keyframes,
        InspectorTab::Notes,
    ] {
        app.inspector_tab = tab;
        assert!(
            !render(&mut app, egui::vec2(1000.0, 760.0))
                .shapes
                .is_empty()
        );
    }
}
#[test]
fn timecode_uses_project_rate_not_fixed_thirty() {
    assert_eq!(
        preview::timecode(50, crate::timeline::Rate { num: 25, den: 1 }),
        "00:00:02:00"
    );
}
pub(super) fn populated() -> DesktopApp {
    use crate::timeline::{Asset, AssetId, Clip, Effects, Rate, SourceFrame, VideoInfo};
    let mut app = DesktopApp::new(None, PathBuf::from("C:/workspace"));
    let id = AssetId::new("source-1").unwrap();
    app.studio.project.assets.insert(
        id.clone(),
        Asset {
            path: "clip.mp4".into(),
            duration: Frame(300),
            duration_rate: Rate { num: 30, den: 1 },
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: Rate { num: 30, den: 1 },
                time_base: Rate { num: 1, den: 30 },
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    app.studio.edit(Edit::Insert {
        track: "track-1".into(),
        clip: Clip {
            id: "test-clip".into(),
            asset_id: id,
            start: Frame(30),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(120),
            speed: Rate { num: 1, den: 1 },
            effects: Effects::neutral(Frame(120)),
        },
    });
    app.studio.select(Some(crate::studio::Selection {
        track: "track-1".into(),
        clip: "test-clip".into(),
    }));
    app
}
#[test]
fn populated_clip_and_actual_inspector_controls_render_at_both_sizes() {
    let mut app = populated();
    assert!(app.studio.selected_clip().is_some());
    for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
        for tab in [
            InspectorTab::Properties,
            InspectorTab::Filters,
            InspectorTab::Keyframes,
        ] {
            app.inspector_tab = tab;
            assert!(!render(&mut app, size).shapes.is_empty());
        }
    }
}
#[test]
fn modal_and_focused_text_prevent_timeline_shortcuts() {
    let mut app = populated();
    let ctx = egui::Context::default();
    app.dialog = Some(Dialog::Help);
    let event = egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = ctx.run(
        egui::RawInput {
            events: vec![event.clone()],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(app.studio.selected_clip().is_some());
    app.dialog = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.text_edit_singleline(&mut app.search).request_focus();
        });
    });
    let _ = ctx.run(
        egui::RawInput {
            events: vec![event],
            ..Default::default()
        },
        |ctx| app.shortcuts(ctx),
    );
    assert!(app.studio.selected_clip().is_some());
}
mod relink;
mod source_range;

mod chapter_export;
mod markers;
mod subtitle_find;

mod external_drop;
mod tool_status;

mod export_settings;

mod track_context;
