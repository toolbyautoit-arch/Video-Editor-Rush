//! Native egui presentation of the canonical Studio. No media I/O on the UI thread.
mod actions;
mod analysis;
mod chapter_export;
mod dialogs;
mod export_settings;
mod geometry;
mod inspector;
mod markers;
mod media_bin;
mod preview;
mod shell;
mod subtitle_find;
mod subtitles;
#[cfg(test)]
mod tests;
mod timeline;
mod track_context;
mod transitions;

use crate::{media::Toolchain, studio::Studio};
use actions::Intent;
use dialogs::Dialog;
use eframe::egui::{self, Color32};
use std::{path::PathBuf, time::Duration};

const TEAL: Color32 = Color32::from_rgb(88, 223, 205);
const AMBER: Color32 = Color32::from_rgb(255, 186, 105);
const MUTED: Color32 = Color32::from_rgb(164, 174, 193);
const PANEL: Color32 = Color32::from_rgb(27, 30, 38);
const CHROME: Color32 = Color32::from_rgb(19, 21, 28);
const EDGE: Color32 = Color32::from_rgb(53, 58, 72);
const SURFACE: Color32 = Color32::from_rgb(37, 41, 52);
const TEXT: Color32 = Color32::from_rgb(228, 232, 243);
#[derive(Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Properties,
    Filters,
    Keyframes,
    Notes,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum BinTab {
    Media,
    History,
}

pub struct DesktopApp {
    studio: Studio,
    tools_available: bool,
    export_ui: export_settings::ExportUi,
    analysis: analysis::AnalysisUi,
    subtitles: subtitles::SubtitleState,
    transitions: transitions::TransitionState,
    tool_error: Option<String>,
    drop_notice: Option<String>,
    texture: Option<egui::TextureHandle>,
    texture_revision: Option<u64>,
    styled: bool,
    dialog: Option<Dialog>,
    pending_save: Option<Intent>,
    close_allowed: bool,
    search: String,
    bin_tab: BinTab,
    named_bins: media_bin::named_bins::NamedBinsState,
    selected_asset: Option<crate::timeline::AssetId>,
    source_monitor: media_bin::source_monitor::SourceMonitorState,
    inspector_tab: InspectorTab,
    inspector: inspector::InspectorState,
    timeline: timeline::TimelineState,
    timeline_document_epoch: u64,
    show_jobs: bool,
    show_bin: bool,
    show_inspector: bool,
    notes: String,
    notes_origin: String,
}

impl DesktopApp {
    pub fn new(tools: Option<Toolchain>, base_dir: PathBuf) -> Self {
        Self {
            tools_available: tools.is_some(),
            export_ui: export_settings::ExportUi::new(tools.clone()),
            analysis: analysis::AnalysisUi::new(tools.clone()),
            source_monitor: media_bin::source_monitor::SourceMonitorState::new(tools.clone()),
            subtitles: subtitles::SubtitleState::default(),
            transitions: transitions::TransitionState::default(),
            studio: Studio::new(tools, base_dir),
            tool_error: None,
            drop_notice: None,
            texture: None,
            texture_revision: None,
            styled: false,
            dialog: None,
            pending_save: None,
            close_allowed: false,
            search: String::new(),
            bin_tab: BinTab::Media,
            named_bins: Default::default(),
            selected_asset: None,
            inspector_tab: InspectorTab::Properties,
            inspector: inspector::InspectorState::default(),
            timeline: timeline::TimelineState::default(),
            timeline_document_epoch: 0,
            show_jobs: false,
            show_bin: true,
            show_inspector: true,
            notes: String::new(),
            notes_origin: String::new(),
        }
    }
    pub fn set_tool_error(&mut self, error: String) {
        self.tool_error = Some(error);
    }
    fn total(&self) -> i64 {
        self.studio.project.duration().map(|v| v.0).unwrap_or(0)
    }
    fn import_enabled(&self) -> bool {
        self.tools_available && !self.studio.saving
    }
    fn selected_effects_unlocked(&self) -> bool {
        self.studio
            .selected
            .as_ref()
            .and_then(|s| self.studio.project.find_clip(&s.clip))
            .is_some_and(|(t, _)| !t.locked)
            && !self.studio.saving
    }
    fn selected_unlocked(&self) -> bool {
        self.selected_effects_unlocked()
            && self
                .studio
                .selected
                .as_ref()
                .is_some_and(|s| !self.incident_transition(&s.clip))
    }
    fn incident_transition(&self, clip: &str) -> bool {
        self.studio
            .project
            .transitions
            .iter()
            .any(|t| t.left_clip == clip || t.right_clip == clip)
    }
    fn style(&mut self, ctx: &egui::Context) {
        if self.styled {
            return;
        }
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = SURFACE;
        visuals.window_stroke = egui::Stroke::new(1.0_f32, EDGE);
        visuals.extreme_bg_color = Color32::from_rgb(13, 15, 20);
        visuals.faint_bg_color = Color32::from_rgb(32, 35, 44);
        visuals.code_bg_color = CHROME;
        visuals.selection.bg_fill = Color32::from_rgb(32, 82, 83);
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, TEAL);
        visuals.hyperlink_color = TEAL;
        visuals.warn_fg_color = AMBER;
        visuals.error_fg_color = Color32::from_rgb(255, 126, 137);
        visuals.window_corner_radius = egui::CornerRadius::same(10);
        visuals.menu_corner_radius = egui::CornerRadius::same(7);
        let widgets = &mut visuals.widgets;
        for (widget, fill, border, text) in [
            (&mut widgets.noninteractive, PANEL, EDGE, TEXT),
            (
                &mut widgets.inactive,
                Color32::from_rgb(44, 49, 61),
                EDGE,
                TEXT,
            ),
            (
                &mut widgets.hovered,
                Color32::from_rgb(55, 62, 77),
                Color32::from_rgb(91, 106, 124),
                Color32::WHITE,
            ),
            (
                &mut widgets.active,
                Color32::from_rgb(33, 88, 87),
                TEAL,
                Color32::WHITE,
            ),
            (
                &mut widgets.open,
                Color32::from_rgb(35, 61, 66),
                Color32::from_rgb(53, 106, 105),
                TEAL,
            ),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0_f32, border);
            widget.fg_stroke = egui::Stroke::new(1.0_f32, text);
            widget.corner_radius = egui::CornerRadius::same(5);
            widget.expansion = 0.0;
        }
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(17.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.window_margin = egui::Margin::same(12);
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 3.0);
        style.spacing.indent = 16.0;
        style.spacing.interact_size = egui::vec2(40.0, 20.0);
        ctx.set_style(style);
        self.styled = true;
    }
    // Also used by headless tests, without manufacturing an eframe Frame.
    fn show(&mut self, ctx: &egui::Context) {
        self.style(ctx);
        // Open admission invalidates workers too; reset only on replacement in poll.
        let before_poll_epoch = self.studio.gesture_stamp().0;
        self.studio.poll();
        let document_epoch = self.studio.gesture_stamp().0;
        if self.timeline_document_epoch != document_epoch {
            self.timeline_document_epoch = document_epoch;
            if document_epoch != before_poll_epoch {
                self.reset_timeline_view_ui(ctx);
            }
        }
        self.export_ui.poll(ctx);
        // Drop guidance describes the status at dispatch, not later worker results.
        if self
            .drop_notice
            .as_deref()
            .is_some_and(|notice| notice != self.studio.status)
        {
            self.drop_notice = None;
        }
        self.named_bins
            .sync(&self.studio, self.selected_asset.as_ref());
        self.source_monitor
            .sync(&self.studio, self.selected_asset.as_ref(), ctx);
        self.analysis.sync(&self.studio);
        self.finish_pending_save(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_allowed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !matches!(self.dialog, Some(Dialog::Confirm(_))) {
                self.request_intent(Intent::Close, ctx);
            }
        }
        self.handle_drops(ctx);
        self.shortcuts(ctx);
        self.update_texture(ctx);
        self.shell(ctx);
        self.analysis.show(ctx);
        self.dialogs(ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.studio.playing {
            16
        } else {
            60
        }));
    }
}
impl eframe::App for DesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.show(ctx);
    }
}
