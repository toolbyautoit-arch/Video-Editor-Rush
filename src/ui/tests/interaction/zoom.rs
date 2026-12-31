use super::*;
use crate::timeline::{Interpolation, Keyframe};

#[test]
fn zoom_presets_and_reset_edit_only_the_base_scale_and_support_history() {
    let mut app = populated();
    let e = &mut app.studio.project.tracks[0].clips[0].effects;
    e.scale.value = 1_123_456;
    e.scale.keys.push(Keyframe {
        at: Frame(60),
        value: 1_800_000,
        interpolation: Interpolation::Linear,
    });
    e.grayscale = true;
    e.x.value = 12;
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    editor.click_label("Filters");
    editor.frame(vec![]);
    assert_eq!(editor.app.studio.project, before);
    editor.click_label("150%");
    let mut expected = before.clone();
    expected.tracks[0].clips[0].effects.scale.value = 1_500_000;
    assert_eq!(editor.app.studio.project, expected);
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
    editor.app.studio.redo();
    editor.frame(vec![]);
    editor.click_label("Reset zoom");
    assert_eq!(
        editor
            .app
            .studio
            .selected_clip()
            .unwrap()
            .effects
            .scale
            .value,
        1_000_000
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, expected);
}

#[test]
fn zoom_drag_applies_once_on_release_and_respects_native_resolution_limit() {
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
    video.width = 4096;
    video.height = 2160;
    app.inspector_tab = InspectorTab::Filters;
    let before = app.studio.project.clone();
    let mut editor = PointerEditor::new(app);
    let p = editor.label_rect("125%").center();
    let y = editor.label_rect("100%").center().y;
    let start = egui::pos2(p.x, y);
    editor.press(start);
    for dx in [20.0, 40.0, 90.0, 150.0] {
        editor.move_to(start + egui::vec2(dx, 0.0));
        assert_eq!(editor.app.studio.project, before);
    }
    editor.release(start + egui::vec2(150.0, 0.0));
    assert_eq!(
        editor
            .app
            .studio
            .selected_clip()
            .unwrap()
            .effects
            .scale
            .value,
        2_000_000
    );
    editor.app.studio.undo();
    assert_eq!(editor.app.studio.project, before);
}

#[test]
fn zoom_is_disabled_when_locked_saving_or_bypassed() {
    for guard in 0..3 {
        let mut app = populated();
        app.inspector_tab = InspectorTab::Filters;
        app.studio.project.tracks[0].locked = guard == 0;
        app.studio.saving = guard == 1;
        app.studio.project.tracks[0].clips[0].effects.enabled = guard != 2;
        let before = app.studio.project.clone();
        let mut editor = PointerEditor::new(app);
        editor.click_label("200%");
        assert_eq!(editor.app.studio.project, before);
    }
}

#[test]
fn zoom_is_hidden_for_audio_from_a_video_asset() {
    let mut app = populated();
    app.studio.project.assets.values_mut().next().unwrap().audio =
        Some(crate::timeline::AudioInfo {
            stream_index: 1,
            codec: "aac".into(),
            sample_rate: 48000,
            channels: 2,
            time_base: crate::timeline::Rate::new(1, 48000).unwrap(),
            start_pts: 0,
        });
    app.studio.detach_audio();
    let selected = app.studio.selected.as_ref().unwrap();
    assert_eq!(
        app.studio.project.track(&selected.track).unwrap().kind,
        TrackKind::Audio
    );
    app.inspector_tab = InspectorTab::Filters;
    let editor = PointerEditor::new(app);
    editor.label_rect("Enable clip effects");
    assert!(
        find_shape(&editor.output, &|shape| match shape {
            egui::Shape::Text(t) if t.galley.text() == "ZOOM" => Some(t.galley.rect),
            _ => None,
        })
        .is_none()
    );
}
