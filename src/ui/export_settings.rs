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
    studio::JobRecord,
    timeline::{AssetId, Profile, profile_can_change_frame_rate, profile_from_source},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};

pub(super) const ENCODING_HINT: &str = "NVENC uses GPU decoding and scaling for compatible cuts. Effects, compositing and audio can still use CPU.";

pub(super) const SOURCE_LOSSLESS_HINT: &str = "At native size and FPS, integer speeds 1×–16× preserve the selected source frames. Use continuous cuts from compatible 8-bit MP4 without resizing, visual effects or captions. Unchanged full-length stereo 48 kHz AAC can be copied. Speed changes and other audio edits re-encode audio as AAC at the selected bitrate.";

pub(super) fn encoder_label(settings: &ExportSettings) -> String {
    let backend = match settings.backend {
        EncodingBackend::Cpu => "CPU",
        EncodingBackend::Nvenc => "NVIDIA NVENC (GPU)",
        EncodingBackend::Qsv => "Intel QSV",
        EncodingBackend::Amf => "AMD AMF",
    };
    match settings.encoder_name() {
        "" => format!("{backend} · unsupported codec"),
        name => format!("{backend} · {name}"),
    }
}

pub(super) struct ExportUi {
    job_encoders: HashMap<u64, String>,
    tools: Option<Toolchain>,
    probe: Option<EncoderProbeHandle>,
    checked: Vec<(VideoCodec, EncodingBackend, bool, String)>,
    finished: Option<Instant>,
    error: Option<String>,
    pub last_settings: ExportSettings,
}
impl ExportUi {
    pub fn new(tools: Option<Toolchain>) -> Self {
        let mut ui = Self {
            job_encoders: HashMap::new(),
            tools,
            probe: None,
            checked: vec![],
            finished: None,
            error: None,
            last_settings: ExportSettings::default(),
        };
        // The toolchain belongs to this app session. Start the bounded checks
        // off the UI thread while the user opens and edits the project.
        ui.start_checks();
        ui
    }
    // JobRecord exposes a message, not typed settings. Capture the encoder only
    // when Studio issues a new job ID, even at the bounded history limit.
    fn record_job(&mut self, previous: Option<u64>, jobs: &[JobRecord], encoder: String) {
        if let Some(job) = jobs.last()
            && Some(job.id) != previous
        {
            self.job_encoders.retain(|id, _| *id >= jobs[0].id);
            self.job_encoders.insert(job.id, encoder);
        }
    }
    pub(super) fn job_encoder(&self, id: u64) -> Option<&str> {
        self.job_encoders.get(&id).map(String::as_str)
    }
    pub fn open(&mut self) {
        // Don't cancel an in-flight check on reopening, or keep an all-failed
        // startup result forever after a driver or session was temporarily busy.
        if self.probe.is_none() && self.tools.is_some() && self.needs_check() {
            self.start_checks();
        }
    }
    fn needs_check(&self) -> bool {
        let Some(finished) = self.finished else {
            return true;
        };
        let nvidia = |available| {
            self.checked
                .iter()
                .any(|(_, b, ok, _)| *b == EncodingBackend::Nvenc && *ok == available)
        };
        finished.elapsed() >= Duration::from_secs(15)
            && (!self.checked.iter().any(|(_, _, ok, _)| *ok)
                || (nvidia(true) && nvidia(false))
                || !self.available(self.last_settings.video_codec, self.last_settings.backend))
    }
    fn start_checks(&mut self) {
        self.finished = None;
        self.error = None;
        let Some(tools) = self.tools.clone() else {
            self.error =
                Some("FFmpeg tools unavailable; runtime hardware checks cannot run.".into());
            return;
        };
        match start_encoder_probe(tools) {
            Ok(probe) => self.probe = Some(probe),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Some(probe) = &self.probe {
            match probe.events.try_recv() {
                Ok(EncoderProbeEvent::Checked {
                    codec,
                    backend,
                    available,
                    detail,
                }) => {
                    self.checked
                        .retain(|(c, b, _, _)| *c != codec || *b != backend);
                    self.checked.push((codec, backend, available, detail));
                }
                Ok(EncoderProbeEvent::Finished) => {
                    self.probe = None;
                    self.finished = Some(Instant::now());
                }
                Err(TryRecvError::Disconnected) => {
                    self.probe = None;
                    self.error =
                        Some("Encoder checks interrupted. Refresh encoders to retry.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(30));
                    break;
                }
            }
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
            .unwrap_or(if self.probe.is_some() {
                "Checking runtime initialization..."
            } else {
                "Not checked / unavailable"
            })
    }
    #[cfg(test)]
    pub fn set_test_events(&mut self, events: std::sync::mpsc::Receiver<EncoderProbeEvent>) {
        self.probe = Some(EncoderProbeHandle {
            cancel: Default::default(),
            events,
        });
        self.error = None;
        self.finished = None;
        self.checked.clear();
    }
}
pub(super) enum ExportDialogAction {
    Keep,
    Close,
    Profile,
}
impl DesktopApp {
    pub(super) fn submit_video_export(
        &mut self,
        path: PathBuf,
        settings: ExportSettings,
        resolution: ExportResolution,
    ) {
        let previous = self.studio.jobs.last().map(|job| job.id);
        let encoder = encoder_label(&settings);
        // Release any outstanding test session before dispatch. Keep completed
        // pairs available while remaining checks resume on the next open.
        self.export_ui.probe = None;
        self.studio
            .export_with_resolution(path, settings, resolution);
        self.export_ui
            .record_job(previous, &self.studio.jobs, encoder);
        self.show_jobs = true;
    }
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
                        if settings.quality == ExportQuality::Lossless && !settings.source_lossless() {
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
                    if settings.quality == ExportQuality::Lossless && settings.video_codec != VideoCodec::Ffv1 && !settings.source_lossless() {
                        settings.quality = ExportQuality::High;
                    }
                }
            }
        });
        ui.strong(format!("Selected video encoder: {}", encoder_label(settings)));
        ui.small(ENCODING_HINT);
        ui.horizontal_wrapped(|ui| {
            let checking = self.export_ui.probe.is_some();
            if checking {
                ui.spinner();
                ui.label("Checking runtime encoder initialization...");
            }
            if ui.add_enabled(!checking, egui::Button::new("Refresh encoders").small()).clicked() {
                self.export_ui.checked.clear();
                self.export_ui.start_checks();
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
            ui.colored_label(AMBER,"Selected hardware encoder not verified for this codec. There is no automatic CPU fallback.");
            ui.colored_label(
                AMBER,
                self.export_ui
                    .detail(settings.video_codec, settings.backend),
            );
        }
        egui::CollapsingHeader::new("Encoder diagnostics").show(ui,|ui| {
ui.small("These checks test encoder startup. GPU decoding depends on the source and timeline.");
ui.small("Results are kept for this session. Refresh after a driver or device change.");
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
                if settings.backend == EncodingBackend::Nvenc && settings.video_codec == VideoCodec::H264 {
                    ui.selectable_value(&mut settings.quality, ExportQuality::Lossless, "Source lossless");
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
            if settings.source_lossless() {
                ui.colored_label(AMBER, "Lossless H.264 video · large files · limited player support");
                ui.small(SOURCE_LOSSLESS_HINT);
            } else {
            ui.small(match settings.backend {
EncodingBackend::Cpu => "CPU uses CRF. Visually lossless is a quality target, not mathematical losslessness.",
EncodingBackend::Nvenc => "NVENC uses constant QP (High: QP 18). QP and CPU CRF values are not cross-encoder equivalents.",
EncodingBackend::Qsv => "QSV uses ICQ. ICQ and CRF/QP values are not cross-encoder equivalents.",
EncodingBackend::Amf => "AMF uses QP. QP and CRF/ICQ values are not cross-encoder equivalents.",
});
            }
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
        ui.small("Monitor proxies are preview only. Export reads the original files and uses the output size shown above and the project FPS.");
        if let Ok(output) = self.export_resolution_profile(resolution, candidates, stamp)
            && self.studio.project.tracks.iter()
                .filter(|track| !track.hidden && track.kind == crate::timeline::TrackKind::Video)
                .flat_map(|track| &track.clips)
                .filter_map(|clip| self.studio.project.assets.get(&clip.asset_id)?.video.as_ref())
            .any(|v| v.width != output.width || v.height != output.height || v.frame_rate != output.frame_rate)
        {
            ui.colored_label(
                AMBER,
                "A timeline source differs from the output size or FPS. Source lossless requires a match.",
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
                self.submit_video_export(PathBuf::from(path.as_str()), settings.clone(), chosen);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_probes_end_and_negative_results_can_expire() {
        let mut ui = ExportUi::new(None);
        let (tx, rx) = std::sync::mpsc::channel();
        ui.set_test_events(rx);
        drop(tx);
        ui.poll(&egui::Context::default());
        assert!(ui.probe.is_none() && ui.error.is_some() && ui.needs_check());
        ui.checked.push((
            VideoCodec::H264,
            EncodingBackend::Nvenc,
            false,
            "busy".into(),
        ));
        ui.finished = Some(Instant::now());
        assert!(!ui.needs_check());
        ui.finished = Some(Instant::now() - Duration::from_secs(16));
        assert!(ui.needs_check());
        ui.checked[0].2 = true;
        assert!(!ui.needs_check());
        assert!(!ui.available(VideoCodec::Hevc, EncodingBackend::Nvenc));
        ui.checked.push((
            VideoCodec::Hevc,
            EncodingBackend::Nvenc,
            false,
            "driver busy".into(),
        ));
        assert!(
            ui.needs_check(),
            "recover if just one of the two NVIDIA checks failed"
        );
        ui.checked.pop();
        ui.last_settings.video_codec = VideoCodec::Hevc;
        ui.last_settings.backend = EncodingBackend::Nvenc;
        assert!(ui.needs_check());
    }

    #[test]
    fn rejected_export_cannot_relabel_previous_job_and_old_jobs_are_pruned() {
        let mut ui = ExportUi::new(None);
        let mut jobs = [JobRecord {
            id: 12,
            destination: "out.mp4".into(),
            state: crate::studio::JobState::Failed,
            progress: 0.0,
            message: "could not initialize".into(),
        }];
        ui.record_job(None, &jobs, "NVENC".into());
        ui.record_job(Some(12), &jobs, "CPU".into());
        assert_eq!(ui.job_encoder(12), Some("NVENC"));
        jobs[0].id = 15;
        ui.record_job(Some(12), &jobs, "CPU".into());
        assert_eq!(ui.job_encoder(12), None);
        assert_eq!(ui.job_encoder(15), Some("CPU"));
    }

    #[test]
    fn encoder_labels_match_the_video_encoder_passed_to_ffmpeg() {
        for (codec, backend, label) in [
            (VideoCodec::H264, EncodingBackend::Cpu, "CPU · libx264"),
            (VideoCodec::Hevc, EncodingBackend::Cpu, "CPU · libx265"),
            (
                VideoCodec::H264,
                EncodingBackend::Nvenc,
                "NVIDIA NVENC (GPU) · h264_nvenc",
            ),
            (
                VideoCodec::Hevc,
                EncodingBackend::Nvenc,
                "NVIDIA NVENC (GPU) · hevc_nvenc",
            ),
            (
                VideoCodec::H264,
                EncodingBackend::Qsv,
                "Intel QSV · h264_qsv",
            ),
            (VideoCodec::Hevc, EncodingBackend::Amf, "AMD AMF · hevc_amf"),
        ] {
            let settings = ExportSettings {
                video_codec: codec,
                backend,
                ..Default::default()
            };
            assert_eq!(encoder_label(&settings), label);
            let args = settings.video_args().unwrap();
            assert!(
                args.windows(2)
                    .any(|pair| pair[0] == "-c:v" && label.ends_with(pair[1].to_str().unwrap()))
            );
        }
    }
}
