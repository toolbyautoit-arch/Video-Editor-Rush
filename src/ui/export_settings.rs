//! Session-only export drafts and nonblocking runtime encoder capability presentation.
use super::{
    DesktopApp,
    dialogs::{AMBER, TEAL, primary, section},
    egui,
};
use crate::{
    media::Toolchain,
    render::timeline::{
        EncodingBackend, ExportContainer, ExportQuality, ExportResolution, ExportSettings,
        VideoCodec,
        capabilities::{EncoderProbeEvent, EncoderProbeHandle, start_encoder_probe},
        project_for_export,
    },
    timeline::{AssetId, Profile, profile_can_change_frame_rate, profile_from_source},
};
use std::path::PathBuf;
pub(super) struct ExportUi {
    tools: Option<Toolchain>,
    probe: Option<EncoderProbeHandle>,
    checked: Vec<(VideoCodec, EncodingBackend, bool, String)>,
    checking: bool,
    error: Option<String>,
    pub last_settings: ExportSettings,
    #[cfg(test)]
    test_events: Option<std::sync::mpsc::Receiver<EncoderProbeEvent>>,
}
impl ExportUi {
    pub fn new(tools: Option<Toolchain>) -> Self {
        Self {
            tools,
            probe: None,
            checked: vec![],
            checking: false,
            error: None,
            last_settings: ExportSettings::default(),
            #[cfg(test)]
            test_events: None,
        }
    }
    pub fn refresh(&mut self) {
        self.probe = None; // Drop requests cancellation; the worker reaps asynchronously.
        self.checked.clear();
        self.error = None;
        self.checking = false;
        #[cfg(test)]
        {
            self.test_events = None;
        }
        let Some(tools) = self.tools.clone() else {
            self.error =
                Some("FFmpeg tools unavailable; runtime hardware checks cannot run.".into());
            return;
        };
        match start_encoder_probe(tools) {
            Ok(probe) => {
                self.probe = Some(probe);
                self.checking = true;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
    fn accept(&mut self, event: EncoderProbeEvent) {
        match event {
            EncoderProbeEvent::Checked {
                codec,
                backend,
                available,
                detail,
            } => {
                self.checked
                    .retain(|(c, b, _, _)| *c != codec || *b != backend);
                self.checked.push((codec, backend, available, detail));
            }
            EncoderProbeEvent::Finished => self.checking = false,
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        let events = self
            .probe
            .as_ref()
            .map(|p| p.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        #[cfg(test)]
        let events = {
            let mut events = events;
            if let Some(rx) = &self.test_events {
                events.extend(rx.try_iter());
            }
            events
        };
        for event in events {
            self.accept(event);
        }
        if self.checking {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
    fn available(&self, codec: VideoCodec, backend: EncodingBackend) -> bool {
        backend == EncodingBackend::Cpu
            || self
                .checked
                .iter()
                .any(|(c, b, a, _)| *c == codec && *b == backend && *a)
    }
    fn detail(&self, codec: VideoCodec, backend: EncodingBackend) -> &str {
        self.checked
            .iter()
            .find(|(c, b, _, _)| *c == codec && *b == backend)
            .map(|(_, _, _, d)| d.as_str())
            .unwrap_or(if self.checking {
                "Checking runtime initialization..."
            } else {
                "Not checked / unavailable"
            })
    }
    pub fn close(&mut self) {
        self.probe = None;
        self.checking = false;
    }
    #[cfg(test)]
    pub fn set_test_events(&mut self, events: std::sync::mpsc::Receiver<EncoderProbeEvent>) {
        self.probe = None;
        self.checked.clear();
        self.checking = true;
        self.test_events = Some(events);
    }
}
pub(super) enum ExportDialogAction {
    Keep,
    Close,
    Profile,
}
impl DesktopApp {
    /// A captured draft never follows live bin/timeline selection.
    pub(super) fn export_resolution_profile(
        &self,
        resolution: &Option<ExportResolution>,
        candidates: &[AssetId],
        stamp: (u64, u64),
    ) -> Result<Profile, String> {
        if stamp != self.studio.gesture_stamp() {
            return Err("Document changed; reopen Export to choose a current resolution.".into());
        }
        let resolution = resolution.as_ref().ok_or_else(|| {
            "Choose a named source or explicitly select Project resolution.".to_owned()
        })?;
        if matches!(resolution, ExportResolution::Source(id) if !candidates.contains(id)) {
            return Err("Source was not captured by this export draft; reopen Export.".into());
        }
        project_for_export(&self.studio.project, resolution)
            .map(|project| project.profile)
            .map_err(|error| error.to_string())
    }
    pub(super) fn export_source_label(&self, id: &AssetId) -> String {
        match self.studio.project.assets.get(id) {
            Some(asset) => match &asset.video {
                Some(video) => format!(
                    "{} | {} x {} | [{}]",
                    asset.path.display(),
                    video.width,
                    video.height,
                    id
                ),
                None => format!(
                    "{} | missing video metadata | [{}]",
                    asset.path.display(),
                    id
                ),
            },
            None => format!("Missing source [{}]", id),
        }
    }
    pub(super) fn configured_export_enabled(&self, path: &str, settings: &ExportSettings) -> bool {
        !path.trim().is_empty()
            && !path.contains('\0')
            && PathBuf::from(path).is_absolute()
            && self.total() > 0
            && self.tools_available
            && !self.studio.exporting
            && !self.studio.saving
            && settings.validate().is_ok()
            && self
                .export_ui
                .available(settings.video_codec, settings.backend)
    }
    pub(super) fn configured_export_modal(
        &mut self,
        ui: &mut egui::Ui,
        path: &mut String,
        settings: &mut ExportSettings,
        resolution: &mut Option<ExportResolution>,
        candidates: &[AssetId],
        stamp: (u64, u64),
    ) -> ExportDialogAction {
        ui.heading("Export video");
        let mut action = ExportDialogAction::Keep;
        // Reserve a fixed footer: diagnostics and warning text can grow arbitrarily.
        // Keep hit targets stationary while the centered modal measures its scroll content.
        let body_height = (ui.ctx().content_rect().height() - 136.0).clamp(100.0, 660.0);
        egui::ScrollArea::vertical()
.id_salt("configured-export-body")
.auto_shrink([false, false])
.min_scrolled_height(body_height)
.max_height(body_height)
.show(ui, |ui| {
        section(ui,"Full path");
        ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY));
        ui.small("Absolute path; spaces need no quotes. Existing files are never overwritten.");
        section(ui,"KEEP SOURCE RESOLUTION (default)");
let selected = match resolution.as_ref() {
Some(ExportResolution::Project) => "Project resolution (explicit override)".to_owned(),
Some(ExportResolution::Source(id)) => self.export_source_label(id),
None => "Choose a named source...".to_owned(),
};
ui.add_enabled_ui(stamp == self.studio.gesture_stamp(), |ui| {
egui::ComboBox::from_id_salt("export-resolution")
.width(ui.available_width()).truncate().selected_text(selected).show_ui(ui, |ui| {
for id in candidates {
ui.selectable_value(resolution, Some(ExportResolution::Source(id.clone())), self.export_source_label(id));
}
ui.selectable_value(resolution, Some(ExportResolution::Project), "Project resolution (explicit override)");
});
});
match self.export_resolution_profile(resolution, candidates, stamp) {
Ok(p) => { ui.colored_label(TEAL,format!("Output: {} x {} | {}/{} fps (current project FPS)", p.width, p.height, p.frame_rate.num, p.frame_rate.den)); }
Err(reason) => { ui.colored_label(AMBER, reason); }
}
        section(ui,"FORMAT & ENCODER");
        ui.horizontal_wrapped(|ui| {
            for (label, container, codec) in [
                ("H.264 / MP4", ExportContainer::Mp4, VideoCodec::H264),
                ("HEVC / MP4", ExportContainer::Mp4, VideoCodec::Hevc),
                ("VP9 / WebM (CPU)", ExportContainer::WebM, VideoCodec::Vp9),
                (
                    "Rendered master (CPU)",
                    ExportContainer::Matroska,
                    VideoCodec::Ffv1,
                ),
            ] {
                if ui
                    .selectable_label(
                        settings.container == container && settings.video_codec == codec,
                        label,
                    )
                    .clicked()
                {
                    settings.container = container;
                    settings.video_codec = codec;
                    if codec == VideoCodec::Ffv1 {
                        settings.backend = EncodingBackend::Cpu;
                        settings.quality = ExportQuality::Lossless;
                    } else {
                        if codec == VideoCodec::Vp9 {
                            settings.backend = EncodingBackend::Cpu;
                        }
                        if settings.quality == ExportQuality::Lossless {
                            settings.quality = ExportQuality::High;
                        }
                    }
                }
            }
        });
        ui.small(format!("Container determines muxing, not the filename suffix (recommended .{}). Your path is never rewritten.",settings.file_extension()));
        ui.horizontal_wrapped(|ui| {
            ui.label("Encoding:");
            for (backend, label) in [
                (EncodingBackend::Cpu, "CPU"),
                (EncodingBackend::Nvenc, "NVIDIA NVENC"),
                (EncodingBackend::Qsv, "Intel QSV"),
                (EncodingBackend::Amf, "AMD AMF"),
            ] {
                let supported = backend == EncodingBackend::Cpu
                    || matches!(settings.video_codec, VideoCodec::H264 | VideoCodec::Hevc);
                let available =
                    supported && self.export_ui.available(settings.video_codec, backend);
                if ui
                    .add_enabled(
                        available,
                        egui::Button::new(label).selected(settings.backend == backend),
                    )
                    .on_hover_text(if backend == EncodingBackend::Cpu {
                        "Software encoding"
                    } else {
                        self.export_ui.detail(settings.video_codec, backend)
                    })
                    .clicked()
                {
                    settings.backend = backend;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if self.export_ui.checking {
                ui.spinner();
                ui.label("Checking runtime encoder initialization...");
            }
            if ui.small_button("Refresh encoders").clicked() {
                self.export_ui.refresh();
            }
        });
        if let Some(error) = &self.export_ui.error {
            ui.colored_label(AMBER, error);
        }
        if settings.backend != EncodingBackend::Cpu
            && !self
                .export_ui
                .available(settings.video_codec, settings.backend)
        {
            ui.colored_label(AMBER,"Selected hardware encoder is not usable. Choose explicitly; there is no automatic CPU fallback.");
            ui.colored_label(
                AMBER,
                self.export_ui
                    .detail(settings.video_codec, settings.backend),
            );
        }
        egui::CollapsingHeader::new("Encoder diagnostics").show(ui,|ui| {
ui.small("Compiled encoder names alone do not prove a working driver/device. GPU accelerates encoding only.");
for (codec,backend,available,detail) in &self.export_ui.checked {
ui.small(format!("{codec:?} / {backend:?}: {} — {detail}",if *available {"initialized"} else {"unavailable"}));
}
});
        section(ui,"QUALITY & AUDIO");
        if settings.video_codec == VideoCodec::Ffv1 {
            ui.label("Lossless rendered master: Matroska / FFV1 / CPU, PCM audio.");
            ui.small("Preserves the rendered compositor output, not the original source. Not source-identical; no HDR/10-bit or original metadata preservation promise.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("Quality:");
                for (q, label) in [
                    (ExportQuality::Standard, "Standard"),
                    (ExportQuality::High, "High"),
                    (ExportQuality::VisuallyLossless, "Visually lossless"),
                ] {
                    ui.selectable_value(&mut settings.quality, q, label);
                }
                let custom = matches!(settings.quality, ExportQuality::Quantizer(_));
                if ui.selectable_label(custom, "Custom quantizer").clicked() {
                    settings.quality =
                        ExportQuality::Quantizer(settings.quality_value().unwrap_or(18));
                }
            });
            if let ExportQuality::Quantizer(value) = &mut settings.quality {
                ui.add(egui::Slider::new(value, 0..=51).text("Quantizer (lower = better)"));
            }
            ui.small(match settings.backend {
EncodingBackend::Cpu => "CPU uses CRF. Visually lossless is a quality target, not mathematical losslessness.",
EncodingBackend::Nvenc => "NVENC uses constant QP (High: QP 18). QP and CPU CRF values are not cross-encoder equivalents.",
EncodingBackend::Qsv => "QSV uses ICQ. ICQ and CRF/QP values are not cross-encoder equivalents.",
EncodingBackend::Amf => "AMF uses QP. QP and CRF/ICQ values are not cross-encoder equivalents.",
});
            ui.add(
                egui::Slider::new(&mut settings.audio_bitrate_kbps, 32..=512).text("Audio kb/s"),
            );
        }
        section(ui,"PROJECT REFERENCE");
        let p = &self.studio.project.profile;
        ui.label(format!(
            "Current project: {} × {} · {}/{} fps · stereo 48 kHz",
            p.width, p.height, p.frame_rate.num, p.frame_rate.den
        ));
        ui.small("Quality cannot restore detail lost to scaling/frame conversion or guarantee exact original-source quality. Mixed sources use the chosen export geometry and current project FPS.");
        if self
            .studio
            .project
            .assets
            .values()
            .filter_map(|a| a.video.as_ref())
            .any(|v| v.width != p.width || v.height != p.height || v.frame_rate != p.frame_rate)
        {
            ui.colored_label(
                AMBER,
                "Source/profile mismatch: output may resize or frame-convert sources.",
            );
        }
        if ui.link("Review project profile...").clicked() {
            action = ExportDialogAction::Profile;
        }
        if let Err(error) = settings.validate() {
            ui.colored_label(AMBER, error.to_string());
        }
        if !PathBuf::from(path.as_str()).is_absolute() || path.trim().is_empty() {
            ui.colored_label(AMBER, "An absolute path is required.");
        }
        if !self.tools_available {
            ui.colored_label(AMBER, "FFmpeg/ffprobe unavailable.");
        }
            });
        ui.separator();
        let enabled = self.configured_export_enabled(path, settings)
            && self
                .export_resolution_profile(resolution, candidates, stamp)
                .is_ok();
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                action = ExportDialogAction::Close;
            }
            if ui.add_enabled(enabled, primary("Export video")).clicked() {
                // Revalidate at activation; never substitute Project.
                if self
                    .export_resolution_profile(resolution, candidates, stamp)
                    .is_err()
                {
                    return;
                }
                let Some(chosen) = resolution.clone() else {
                    return;
                };
                self.export_ui.last_settings = settings.clone();
                self.studio.export_with_resolution(
                    PathBuf::from(path.as_str()),
                    settings.clone(),
                    chosen,
                );
                self.show_jobs = true;
                action = ExportDialogAction::Close;
            }
        });
        action
    }
    pub(super) fn source_profile_controls(&mut self, ui: &mut egui::Ui) -> bool {
        section(ui, "Match source reference");
        ui.small("Choose an identified reference. Other sources may resize/frame-convert; one profile cannot match mixed media. Source metadata does not promise VFR, orientation/SAR or HDR preservation.");
        let timeline = self
            .studio
            .extra_selection()
            .is_none()
            .then(|| self.studio.selected_clip().map(|c| c.asset_id.clone()))
            .flatten();
        let bin = self.selected_asset.clone();
        let distinct = timeline.is_some() && bin.is_some() && timeline != bin;
        let references: Vec<_> = if distinct {
            vec![
                ("timeline clip", timeline.unwrap()),
                ("media bin", bin.unwrap()),
            ]
        } else if let Some(id) = timeline {
            vec![("timeline clip", id)]
        } else if let Some(id) = bin {
            vec![("media bin", id)]
        } else {
            ui.colored_label(
                AMBER,
                "Select a source in the media bin or a timeline media clip first.",
            );
            return false;
        };
        for (origin, id) in references {
            let asset = self.studio.project.assets.get(&id);
            let name = asset
                .map(|a| a.path.display().to_string())
                .unwrap_or_else(|| "missing source".into());
            ui.label(format!("Reference: {origin}: {name} [{id}]"));
            let proposed = asset
                .ok_or_else(|| "Selected source no longer exists.".to_owned())
                .and_then(|asset| {
                    profile_from_source(asset, &self.studio.project.profile)
                        .map_err(|e| e.to_string())
                });
            let named_label = format!("Match {origin}: {name}");
            match proposed {
                Err(reason) => {
                    ui.colored_label(AMBER, reason);
                    ui.add_enabled(false, egui::Button::new(named_label));
                }
                Ok(mut proposed) => {
                    ui.label(format!(
                        "Proposed: {} x {} | {}/{} fps",
                        proposed.width,
                        proposed.height,
                        proposed.frame_rate.num,
                        proposed.frame_rate.den
                    ));
                    let can_fps = profile_can_change_frame_rate(&self.studio.project);
                    let geometry_only =
                        !can_fps && proposed.frame_rate != self.studio.project.profile.frame_rate;
                    if geometry_only {
                        ui.colored_label(AMBER, "Timing data locks FPS. Matching geometry preserves the current project time grid.");
                    }
                    let label = if distinct {
                        named_label.as_str()
                    } else if geometry_only {
                        "Match geometry only"
                    } else {
                        "Match selected source"
                    };
                    if ui
                        .add_enabled(!self.studio.saving, egui::Button::new(label))
                        .clicked()
                    {
                        if !can_fps {
                            proposed.frame_rate = self.studio.project.profile.frame_rate;
                        }
                        self.studio.set_profile(proposed);
                        return true;
                    }
                }
            }
        }
        false
    }
}
