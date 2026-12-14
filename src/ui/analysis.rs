//! Read-only source-audio envelopes and scopes of the accepted displayed image.
//! Source resolution/decoding and scope reduction belong to bounded backend workers.
use crate::{
    analysis::{
        Peak, Submit, Waveform, WaveformHandle, WaveformReply, WaveformTicket,
        scopes::{FrameStamp, RgbaSample, ScopeData, ScopeFailure, ScopeHandle, ScopeSubmit},
    },
    media::Toolchain,
    studio::Studio,
    timeline::{Asset, AssetId},
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
const BACKGROUND: Color32 = Color32::from_rgb(9, 12, 16);
const MINMAX: Color32 = Color32::from_rgb(71, 185, 170);
const RMS: Color32 = Color32::from_rgb(226, 181, 99);
const CHANNELS: [Color32; 4] = [
    Color32::LIGHT_GRAY,
    Color32::from_rgb(255, 95, 95),
    Color32::from_rgb(100, 235, 125),
    Color32::from_rgb(105, 155, 255),
];
const DENSITY_WIDTH: usize = 128;
const DENSITY_HEIGHT: usize = 256;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum AnalysisTab {
    #[default]
    SourceWaveform,
    Histogram,
    LumaWaveform,
    RgbParade,
}
impl AnalysisTab {
    fn label(self) -> &'static str {
        match self {
            Self::SourceWaveform => "Source waveform",
            Self::Histogram => "Histogram",
            Self::LumaWaveform => "Luma waveform",
            Self::RgbParade => "RGB parade",
        }
    }
    fn is_scope(self) -> bool {
        self != Self::SourceWaveform
    }
}
#[derive(Debug, Default)]
enum AnalysisStatus {
    #[default]
    Idle,
    Pending,
    Ready,
    Cancelled,
    Busy,
    NoAudio,
    NoTools,
    Error(String),
}
#[derive(Clone, Eq, PartialEq)]
struct SourceChoice {
    id: AssetId,
    asset: Asset,
}
struct DesiredWaveform {
    ticket: WaveformTicket,
    source: SourceChoice,
    base: PathBuf,
}
#[derive(Default)]
struct ScopeCadence {
    submitted: Option<(u64, u64)>,
    last_submit: Option<Duration>,
}
impl ScopeCadence {
    fn due(
        &self,
        visible: bool,
        scope_tab: bool,
        playing: bool,
        current: Option<(u64, u64)>,
        now: Duration,
    ) -> bool {
        let Some(current) = current else {
            return false;
        };
        visible
            && scope_tab
            && self.submitted != Some(current)
            && (!playing
                || self
                    .last_submit
                    .is_none_or(|last| now.saturating_sub(last) >= Duration::from_millis(100)))
    }
    fn record(&mut self, stamp: (u64, u64), now: Duration) {
        self.submitted = Some(stamp);
        self.last_submit = Some(now);
    }
}
/// Analysis is transient presentation state: never put it in Project or history.
pub(super) struct AnalysisUi {
    pub(super) visible: bool,
    tools: Option<Toolchain>,
    tab: AnalysisTab,
    epoch: Option<u64>,
    base: PathBuf,
    sources: Vec<SourceChoice>,
    selected_source: Option<AssetId>,
    next_request: u64,
    desired_waveform: Option<DesiredWaveform>,
    wave_worker: Option<WaveformHandle>,
    waveform: Option<Arc<Waveform>>,
    wave_status: AnalysisStatus,
    scope_worker: Option<ScopeHandle>,
    current_image: Option<FrameStamp>,
    // Requested measurement identity is distinct from the advancing playback image.
    desired_sample: Option<FrameStamp>,
    desired_geometry: Option<((u32, u32), (u32, u32))>,
    scope_data: Option<ScopeData>,
    scope_status: AnalysisStatus,
    sample_geometry: Option<((u32, u32), (u32, u32))>,
    scope_texture: Option<egui::TextureHandle>,
    texture_key: Option<(FrameStamp, AnalysisTab)>,
    cadence: ScopeCadence,
    scope_cancelled: bool,
    clock: Instant,
}
impl AnalysisUi {
    pub(super) fn new(tools: Option<Toolchain>) -> Self {
        Self {
            visible: false,
            tools,
            tab: AnalysisTab::default(),
            epoch: None,
            base: PathBuf::new(),
            sources: vec![],
            selected_source: None,
            next_request: 0,
            desired_waveform: None,
            wave_worker: None,
            waveform: None,
            wave_status: AnalysisStatus::Idle,
            scope_worker: None,
            current_image: None,
            desired_sample: None,
            desired_geometry: None,
            scope_data: None,
            scope_status: AnalysisStatus::Idle,
            sample_geometry: None,
            scope_texture: None,
            texture_key: None,
            cadence: ScopeCadence::default(),
            scope_cancelled: false,
            clock: Instant::now(),
        }
    }
    /// Called after Studio::poll. Only accepted preview_revision identifies the image.
    pub(super) fn sync(&mut self, studio: &Studio) {
        self.sync_at(studio, self.clock.elapsed());
    }
    fn sync_at(&mut self, studio: &Studio, now: Duration) {
        if !self.visible {
            self.suspend();
            return;
        }
        let epoch = studio.analysis_epoch();
        if self.epoch != Some(epoch) || self.base != studio.base_dir {
            self.suspend();
            self.epoch = Some(epoch);
            self.base.clone_from(&studio.base_dir);
            self.sources.clear();
            self.selected_source = None;
            self.current_image = None;
        }
        // Only small asset descriptors are copied, never Project or decoded frames.
        let unchanged = self.sources.len() == studio.project.assets.len()
            && self
                .sources
                .iter()
                .all(|source| studio.project.assets.get(&source.id) == Some(&source.asset));
        if !unchanged {
            let previous = self.selected_choice().cloned();
            self.sources = studio
                .project
                .assets
                .iter()
                .map(|(id, asset)| SourceChoice {
                    id: id.clone(),
                    asset: asset.clone(),
                })
                .collect();
            if !self
                .selected_source
                .as_ref()
                .is_some_and(|id| studio.project.assets.contains_key(id))
            {
                self.selected_source = studio
                    .selected_clip()
                    .map(|clip| clip.asset_id.clone())
                    .filter(|id| studio.project.assets.contains_key(id))
                    .or_else(|| {
                        self.sources
                            .iter()
                            .find(|s| s.asset.audio.is_some())
                            .or(self.sources.first())
                            .map(|s| s.id.clone())
                    });
            }
            if previous.as_ref() != self.selected_choice() {
                self.reset_waveform();
            }
        }
        // Consume the desired measurement before a newer accepted preview can
        // replace its request. Playback retains that sampled image's provenance.
        if self.tab.is_scope()
            && let Some(reply) = self.scope_worker.as_ref().and_then(ScopeHandle::poll)
        {
            self.accept_scope(reply);
        }
        let current = studio.preview.as_ref().map(|_| FrameStamp {
            epoch,
            image_revision: studio.preview_revision,
        });
        self.current_image = current;
        if current.is_none() {
            self.stop_scopes();
        } else if !studio.playing {
            // Paused presentation is exact: never show a different sampled image.
            if self
                .scope_data
                .as_ref()
                .is_some_and(|data| Some(data.stamp) != current)
            {
                self.clear_scope_display();
            }
            if self.desired_sample.is_some() && self.desired_sample != current {
                if let Some(worker) = &self.scope_worker {
                    worker.invalidate(epoch);
                }
                self.desired_sample = None;
                self.desired_geometry = None;
                self.scope_status = AnalysisStatus::Idle;
            }
        }
        if let Some(reply) = self.wave_worker.as_ref().and_then(WaveformHandle::poll) {
            self.accept_waveform(reply);
        }
        if self.tab == AnalysisTab::SourceWaveform
            && matches!(self.wave_status, AnalysisStatus::Idle)
        {
            self.request_waveform();
        }
        if !self.tab.is_scope() {
            return;
        }
        if self.scope_cancelled
            || !self.cadence.due(
                self.visible,
                self.tab.is_scope(),
                studio.playing,
                current.map(|s| (s.epoch, s.image_revision)),
                now,
            )
        {
            return;
        }
        let (Some(stamp), Some(frame)) = (current, studio.preview.as_ref()) else {
            return;
        };
        self.cadence
            .record((stamp.epoch, stamp.image_revision), now);
        self.desired_sample = Some(stamp);
        // Constructor validates layout first and copies at most 256*144 RGBA pixels.
        let sample = match RgbaSample::from_frame(frame) {
            Ok(sample) => sample,
            Err(error) => {
                self.scope_status = AnalysisStatus::Error(error.to_string());
                return;
            }
        };
        self.desired_geometry = Some((sample.original_dimensions(), sample.sampled_dimensions()));
        if self.scope_worker.is_none() {
            match ScopeHandle::start() {
                Ok(worker) => {
                    worker.invalidate(epoch);
                    self.scope_worker = Some(worker);
                }
                Err(error) => {
                    self.scope_status = AnalysisStatus::Error(error.to_string());
                    return;
                }
            }
        }
        self.scope_status = match self
            .scope_worker
            .as_ref()
            .expect("started above")
            .request(stamp, sample)
        {
            ScopeSubmit::Queued | ScopeSubmit::Replaced => AnalysisStatus::Pending,
            ScopeSubmit::Stale => AnalysisStatus::Error(
                "Scope worker rejected the accepted-image stamp. Refresh to retry.".into(),
            ),
            ScopeSubmit::Closed => {
                AnalysisStatus::Error("Scope worker closed. Refresh to retry.".into())
            }
        };
    }
    fn selected_choice(&self) -> Option<&SourceChoice> {
        let id = self.selected_source.as_ref()?;
        self.sources.iter().find(|source| &source.id == id)
    }
    fn reset_waveform(&mut self) {
        if let Some(desired) = self.desired_waveform.take()
            && let Some(worker) = &self.wave_worker
        {
            worker.cancel(desired.ticket);
        }
        self.waveform = None;
        self.wave_status = AnalysisStatus::Idle;
    }
    fn clear_scope_display(&mut self) {
        self.scope_data = None;
        self.sample_geometry = None;
        self.scope_texture = None;
        self.texture_key = None;
    }
    fn stop_scopes(&mut self) {
        self.scope_worker = None; // backend Drop cancels/notifies, never joins.
        self.desired_sample = None;
        self.desired_geometry = None;
        self.clear_scope_display();
        self.cadence = ScopeCadence::default();
        self.scope_status = AnalysisStatus::Idle;
    }
    fn suspend(&mut self) {
        self.reset_waveform();
        self.wave_worker = None; // extraction kill/reap continues off the UI thread.
        self.stop_scopes();
        self.scope_cancelled = false;
    }
    fn cancel_waveform(&mut self) {
        self.reset_waveform();
        self.wave_status = AnalysisStatus::Cancelled;
    }
    fn cancel_scopes(&mut self) {
        self.stop_scopes();
        self.scope_cancelled = true;
        self.scope_status = AnalysisStatus::Cancelled;
    }
    fn refresh_scopes(&mut self) {
        self.stop_scopes();
        self.scope_cancelled = false;
    }
    fn request_waveform(&mut self) {
        let Some(source) = self.selected_choice().cloned() else {
            return;
        };
        if source.asset.audio.is_none() {
            self.wave_status = AnalysisStatus::NoAudio;
            return;
        }
        let Some(tools) = self.tools.clone() else {
            self.wave_status = AnalysisStatus::NoTools;
            return;
        };
        let Some(epoch) = self.epoch else {
            return;
        };
        if self.wave_worker.is_none() {
            match WaveformHandle::start(tools) {
                Ok(worker) => {
                    worker.invalidate(epoch);
                    self.wave_worker = Some(worker);
                }
                Err(error) => {
                    self.wave_status = AnalysisStatus::Error(error.to_string());
                    return;
                }
            }
        }
        self.next_request = self.next_request.wrapping_add(1);
        let ticket = WaveformTicket {
            epoch,
            request: self.next_request,
        };
        let outcome = self.wave_worker.as_ref().expect("started above").request(
            ticket,
            source.asset.clone(),
            self.base.clone(),
        );
        self.wave_status = match outcome {
            Submit::Queued | Submit::Replaced => {
                self.desired_waveform = Some(DesiredWaveform {
                    ticket,
                    source,
                    base: self.base.clone(),
                });
                AnalysisStatus::Pending
            }
            Submit::Busy => AnalysisStatus::Busy,
            Submit::Closed => {
                AnalysisStatus::Error("Waveform worker closed. Refresh to retry.".into())
            }
        };
    }
    fn accepts_waveform(&self, ticket: WaveformTicket) -> bool {
        self.visible
            && self.epoch == Some(ticket.epoch)
            && self.desired_waveform.as_ref().is_some_and(|desired| {
                desired.ticket == ticket
                    && desired.base == self.base
                    && self.selected_choice() == Some(&desired.source)
            })
    }
    fn accept_waveform(&mut self, reply: WaveformReply) {
        if !self.accepts_waveform(reply.ticket) {
            return;
        }
        self.wave_status = match reply.result {
            Ok(waveform) => {
                self.waveform = Some(waveform);
                AnalysisStatus::Ready
            }
            Err(error) => AnalysisStatus::Error(error.to_string()),
        };
    }
    fn accept_scope(&mut self, reply: Result<ScopeData, ScopeFailure>) {
        let stamp = match &reply {
            Ok(data) => data.stamp,
            Err(failure) => failure.stamp,
        };
        if !self.visible
            || !self.tab.is_scope()
            || self.scope_cancelled
            || self.desired_sample != Some(stamp)
            || self.epoch != Some(stamp.epoch)
        {
            return;
        }
        self.scope_status = match reply {
            Ok(data) => {
                self.scope_data = Some(data);
                self.sample_geometry = self.desired_geometry;
                self.scope_texture = None;
                self.texture_key = None;
                AnalysisStatus::Ready
            }
            Err(failure) => {
                self.clear_scope_display();
                AnalysisStatus::Error(failure.error.to_string())
            }
        };
    }
    pub(super) fn show(&mut self, ctx: &egui::Context) {
        if !self.visible {
            self.suspend();
            return;
        }
        let mut open = self.visible;
        egui::Window::new("Analysis")
            .id(egui::Id::new("source-and-image-analysis"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(760.0, 580.0))
            .min_size(egui::vec2(440.0, 340.0))
            .show(ctx, |ui| {
                let old_tab = self.tab;
                ui.horizontal_wrapped(|ui| {
                    for tab in [
                        AnalysisTab::SourceWaveform,
                        AnalysisTab::Histogram,
                        AnalysisTab::LumaWaveform,
                        AnalysisTab::RgbParade,
                    ] {
                        ui.selectable_value(&mut self.tab, tab, tab.label());
                    }
                });
                if old_tab != self.tab {
                    self.scope_texture = None;
                    self.texture_key = None;
                    if !self.tab.is_scope() {
                        self.stop_scopes();
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("analysis-scroll")
                    .show(ui, |ui| {
                        if self.tab == AnalysisTab::SourceWaveform {
                            self.source_ui(ui);
                        } else {
                            self.scopes_ui(ui, ctx);
                        }
                    });
            });
        self.visible = open;
        if !open {
            self.suspend();
        } else if matches!(self.wave_status, AnalysisStatus::Pending)
            || matches!(self.scope_status, AnalysisStatus::Pending)
        {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
    fn source_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Source / pre-effects • 48-kHz stereo downmix (not timeline mix)");
        let selected_label = self
            .selected_choice()
            .map(|s| format!("{} [{}]", s.asset.path.display(), s.id))
            .unwrap_or_else(|| "Select a project asset".into());
        let previous = self.selected_source.clone();
        egui::ComboBox::from_id_salt("analysis-source")
            .width((ui.available_width() - 16.0).max(100.0))
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for source in &self.sources {
                    ui.selectable_value(
                        &mut self.selected_source,
                        Some(source.id.clone()),
                        format!(
                            "{} [{}]{}",
                            source.asset.path.display(),
                            source.id,
                            if source.asset.audio.is_none() {
                                " — no audio"
                            } else {
                                ""
                            }
                        ),
                    );
                }
            });
        if previous != self.selected_source {
            self.reset_waveform();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.selected_source.is_some(),
                    egui::Button::new("Refresh source"),
                )
                .on_hover_text(
                    "Re-resolve and decode source. Metadata freshness is not a content hash.",
                )
                .clicked()
            {
                self.reset_waveform();
            }
            if ui
                .add_enabled(
                    matches!(self.wave_status, AnalysisStatus::Pending),
                    egui::Button::new("Cancel extraction"),
                )
                .clicked()
            {
                self.cancel_waveform();
            }
        });
        if let Some(waveform) = &self.waveform {
            ui.small(format!(
                "{} decoded sample-frames • {} sample-frames/bucket • {} buckets",
                waveform.decoded_frames,
                waveform.frames_per_bucket,
                waveform.bins.len()
            ));
            ui.small(format!("Audio origin: {:+.3} s relative to source video; plot 0 = first decoded audio sample", waveform.source_origin_samples as f64 / f64::from(waveform.sample_rate.max(1))));
            ui.small(
                "Teal: min/max • Amber: RMS magnitude • Linear amplitude ±1 (drawing clipped only)",
            );
            if waveform.nonfinite_samples > 0 {
                ui.colored_label(
                    RMS,
                    format!(
                        "{} nonfinite samples sanitized to zero",
                        waveform.nonfinite_samples
                    ),
                );
            }
            if waveform.bins.is_empty() {
                ui.label("Source decoded no audio sample-frames.");
            } else {
                paint_waveform(ui, waveform);
            }
        } else if self.sources.is_empty() {
            ui.label("No project assets. Import a source to inspect its audio.");
        } else {
            status_ui(
                ui,
                &self.wave_status,
                "Waiting to request the selected source.",
            );
        }
        ui.small("Source analysis never applies clip trim/speed, fades, volume, effects, or mixing. Refresh after an external source replacement; same-size/same-mtime changes are not automatically detected.");
    }
    fn scopes_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label("Sampled displayed RGBA • SDR code values 0–255 • alpha ignored");
        ui.small("Luma: Rec.709 display-domain approximation; not original YUV, linear-light luminance, HDR, legal range, or IRE.");
        ui.small("Retained sampled accepted image during playback (up to 10 Hz); paused measurements match the accepted image exactly. No requested-playhead timecode is inferred.");
        ui.horizontal(|ui| {
            if ui
                .button(if self.scope_cancelled {
                    "Resume analysis"
                } else {
                    "Refresh image"
                })
                .clicked()
            {
                self.refresh_scopes();
            }
            if ui
                .add_enabled(
                    !self.scope_cancelled && self.current_image.is_some(),
                    egui::Button::new("Cancel analysis"),
                )
                .clicked()
            {
                self.cancel_scopes();
            }
        });
        if let Some(stamp) = self.current_image {
            ui.small(format!(
                "Current accepted preview revision {} • document epoch {}",
                stamp.image_revision, stamp.epoch
            ));
        }
        if let Some((original, sample)) = self.sample_geometry {
            ui.small(format!(
                "{}×{} display → {}×{} sampled grid",
                original.0, original.1, sample.0, sample.1
            ));
        }
        if let Some(data) = &self.scope_data {
            ui.small(format!(
                "{} measured pixels • sampled accepted image revision {} / epoch {} • per-plot maximum log-count brightness",
                data.sampled_pixels, data.stamp.image_revision, data.stamp.epoch
            ));
            if self.tab == AnalysisTab::Histogram {
                paint_histogram(ui, data);
            } else {
                let key = (data.stamp, self.tab);
                if self.texture_key != Some(key) {
                    self.scope_texture = density_image(data, self.tab).map(|image| {
                        ctx.load_texture("analysis-density", image, egui::TextureOptions::NEAREST)
                    });
                    self.texture_key = Some(key);
                }
                if let Some(texture) = &self.scope_texture {
                    paint_density(ui, texture, self.tab);
                } else {
                    ui.colored_label(RMS, "Invalid scope density layout; refresh to retry.");
                }
            }
        } else if self.current_image.is_none() {
            ui.label(if self.tools.is_none() { "No decoded image. FFmpeg tools are unavailable; scopes need an accepted displayed frame." } else { "No decoded image. Add media and wait for an accepted displayed frame." });
        } else {
            status_ui(
                ui,
                &self.scope_status,
                "Waiting for the next bounded image sample.",
            );
        }
    }
}
fn status_ui(ui: &mut egui::Ui, status: &AnalysisStatus, idle: &str) {
    match status {
        AnalysisStatus::Idle => {
            ui.label(idle);
        }
        AnalysisStatus::Pending => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Analysis pending — no measurement is displayed until it completes.");
            });
        }
        AnalysisStatus::Ready => {
            ui.label("Analysis complete.");
        }
        AnalysisStatus::Cancelled => {
            ui.label("Analysis cancelled. Refresh / Resume to request it again.");
        }
        AnalysisStatus::Busy => {
            ui.colored_label(RMS, "Analysis worker is busy. Refresh to retry.");
        }
        AnalysisStatus::NoAudio => {
            ui.label(
                "This source has no audio stream. No synthetic silence waveform is generated.",
            );
        }
        AnalysisStatus::NoTools => {
            ui.colored_label(
                RMS,
                "FFmpeg tools unavailable. Source audio extraction is disabled.",
            );
        }
        AnalysisStatus::Error(error) => {
            ui.colored_label(RMS, format!("Analysis error: {error}"));
        }
    }
}
fn plot_rect(ui: &mut egui::Ui, height: f32) -> Rect {
    let (outer, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(100.0), height),
        egui::Sense::hover(),
    );
    let plot = Rect::from_min_max(
        outer.min + egui::vec2(38.0, 16.0),
        outer.max - egui::vec2(8.0, 25.0),
    );
    ui.painter().rect_filled(plot, 0.0, BACKGROUND);
    plot
}
fn label(ui: &egui::Ui, pos: Pos2, align: egui::Align2, text: impl ToString, color: Color32) {
    ui.painter()
        .text(pos, align, text, egui::FontId::monospace(11.0), color);
}
fn code_axis(ui: &egui::Ui, rect: Rect, vertical: bool) {
    for value in [0, 64, 128, 192, 255] {
        let fraction = value as f32 / 255.0;
        if vertical {
            let y = egui::lerp(rect.bottom()..=rect.top(), fraction);
            ui.painter().hline(
                rect.x_range(),
                y,
                Stroke::new(0.5_f32, Color32::from_gray(45)),
            );
            label(
                ui,
                egui::pos2(rect.left() - 5.0, y),
                egui::Align2::RIGHT_CENTER,
                value,
                Color32::GRAY,
            );
        } else {
            let x = egui::lerp(rect.left()..=rect.right(), fraction);
            ui.painter().vline(
                x,
                rect.y_range(),
                Stroke::new(0.5_f32, Color32::from_gray(45)),
            );
            label(
                ui,
                egui::pos2(x, rect.bottom() + 5.0),
                egui::Align2::CENTER_TOP,
                value,
                Color32::GRAY,
            );
        }
    }
}
// All buckets overlapping a displayed column participate: never decimate peak points.
fn envelope_column(waveform: &Waveform, start: usize, end: usize, channel: usize) -> Peak {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut squares = 0.0_f64;
    let mut count = 0_u64;
    for index in start..end {
        let peak = waveform.bins[index][channel];
        min = min.min(peak.min);
        max = max.max(peak.max);
        let offset = index as u64 * u64::from(waveform.frames_per_bucket);
        let samples = waveform
            .decoded_frames
            .saturating_sub(offset)
            .min(u64::from(waveform.frames_per_bucket));
        squares += f64::from(peak.rms).powi(2) * samples as f64;
        count += samples;
    }
    Peak {
        min,
        max,
        rms: if count == 0 {
            0.0
        } else {
            (squares / count as f64).sqrt() as f32
        },
    }
}
fn paint_waveform(ui: &mut egui::Ui, waveform: &Waveform) {
    let rect = plot_rect(ui, 315.0);
    let columns = (rect.width().ceil().clamp(1.0, 2048.0) as usize).min(waveform.bins.len());
    for channel in 0..2 {
        let top = rect.top() + rect.height() * channel as f32 / 2.0;
        let lane = Rect::from_min_max(
            egui::pos2(rect.left(), top + 6.0),
            egui::pos2(rect.right(), top + rect.height() / 2.0 - 6.0),
        );
        let y = |amplitude: f32| lane.center().y - amplitude.clamp(-1.0, 1.0) * lane.height() / 2.0;
        ui.painter().hline(
            lane.x_range(),
            lane.center().y,
            Stroke::new(1.0_f32, Color32::from_gray(65)),
        );
        label(
            ui,
            egui::pos2(rect.left() - 5.0, lane.center().y),
            egui::Align2::RIGHT_CENTER,
            if channel == 0 { "L 0" } else { "R 0" },
            Color32::GRAY,
        );
        for amplitude in [-1.0, 1.0] {
            label(
                ui,
                egui::pos2(rect.left() - 5.0, y(amplitude)),
                egui::Align2::RIGHT_CENTER,
                format!("{amplitude:+.0}"),
                Color32::GRAY,
            );
        }
        for column in 0..columns {
            let start = column * waveform.bins.len() / columns;
            let end = ((column + 1) * waveform.bins.len() / columns).max(start + 1);
            let peak = envelope_column(waveform, start, end, channel);
            let x = rect.left() + (column as f32 + 0.5) * rect.width() / columns as f32;
            ui.painter().line_segment(
                [egui::pos2(x, y(peak.min)), egui::pos2(x, y(peak.max))],
                Stroke::new((rect.width() / columns as f32).max(1.0), MINMAX),
            );
            ui.painter().line_segment(
                [egui::pos2(x, y(-peak.rms)), egui::pos2(x, y(peak.rms))],
                Stroke::new(1.0_f32, RMS),
            );
        }
    }
    label(
        ui,
        egui::pos2(rect.left(), rect.bottom() + 5.0),
        egui::Align2::LEFT_TOP,
        "0 s",
        Color32::GRAY,
    );
    label(
        ui,
        egui::pos2(rect.right(), rect.bottom() + 5.0),
        egui::Align2::RIGHT_TOP,
        format!(
            "{:.3} s",
            waveform.decoded_frames as f64 / f64::from(waveform.sample_rate.max(1))
        ),
        Color32::GRAY,
    );
}
fn paint_histogram(ui: &mut egui::Ui, data: &ScopeData) {
    let rect = plot_rect(ui, 305.0);
    code_axis(ui, rect, false);
    let maximum = data
        .histogram_yrgb
        .iter()
        .flatten()
        .copied()
        .max()
        .unwrap_or(0);
    let scale = if maximum == 0 {
        1.0
    } else {
        f64::from(maximum).ln_1p()
    };
    for (channel, color) in CHANNELS.iter().enumerate() {
        let points = data.histogram_yrgb[channel]
            .iter()
            .enumerate()
            .map(|(value, count)| {
                egui::pos2(
                    egui::lerp(rect.left()..=rect.right(), value as f32 / 255.0),
                    rect.bottom() - rect.height() * (f64::from(*count).ln_1p() / scale) as f32,
                )
            })
            .collect();
        ui.painter()
            .add(egui::Shape::line(points, Stroke::new(1.2_f32, *color)));
    }
    label(
        ui,
        rect.left_top() - egui::vec2(5.0, 0.0),
        egui::Align2::RIGHT_TOP,
        maximum,
        Color32::GRAY,
    );
    ui.horizontal(|ui| {
        for (name, color) in ["Y", "R", "G", "B"].iter().zip(CHANNELS) {
            ui.colored_label(color, *name);
        }
        ui.small("X: code value • Y: log(1 + count), shared scale");
    });
}
fn density_image(data: &ScopeData, tab: AnalysisTab) -> Option<egui::ColorImage> {
    if data.density_yrgb.len() != 4 * DENSITY_WIDTH * DENSITY_HEIGHT {
        return None;
    }
    let channels: &[usize] = match tab {
        AnalysisTab::LumaWaveform => &[0],
        AnalysisTab::RgbParade => &[1, 2, 3],
        _ => return None,
    };
    let width = DENSITY_WIDTH * channels.len();
    let maximum = channels
        .iter()
        .flat_map(|channel| {
            &data.density_yrgb[channel * DENSITY_WIDTH * DENSITY_HEIGHT
                ..(channel + 1) * DENSITY_WIDTH * DENSITY_HEIGHT]
        })
        .copied()
        .max()
        .unwrap_or(0);
    let scale = if maximum == 0 {
        1.0
    } else {
        f64::from(maximum).ln_1p()
    };
    let mut pixels = vec![BACKGROUND; width * DENSITY_HEIGHT];
    for (panel, channel) in channels.iter().copied().enumerate() {
        for value in 0..DENSITY_HEIGHT {
            for x in 0..DENSITY_WIDTH {
                let count = data.density_yrgb
                    [channel * DENSITY_WIDTH * DENSITY_HEIGHT + value * DENSITY_WIDTH + x];
                if count == 0 {
                    continue;
                }
                let intensity = (255.0 * f64::from(count).ln_1p() / scale)
                    .round()
                    .clamp(1.0, 255.0) as u8;
                let color = match channel {
                    0 => Color32::from_gray(intensity),
                    1 => Color32::from_rgb(intensity, 0, 0),
                    2 => Color32::from_rgb(0, intensity, 0),
                    _ => Color32::from_rgb(0, 0, intensity),
                };
                pixels[(255 - value) * width + panel * DENSITY_WIDTH + x] = color;
            }
        }
    }
    Some(egui::ColorImage::new([width, DENSITY_HEIGHT], pixels))
}
fn paint_density(ui: &mut egui::Ui, texture: &egui::TextureHandle, tab: AnalysisTab) {
    let rect = plot_rect(ui, 315.0);
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    code_axis(ui, rect, true);
    let panels = if tab == AnalysisTab::RgbParade { 3 } else { 1 };
    for panel in 0..panels {
        let left = rect.left() + panel as f32 * rect.width() / panels as f32;
        let right = left + rect.width() / panels as f32;
        if panels == 3 {
            ui.painter()
                .vline(left, rect.y_range(), Stroke::new(1.0_f32, Color32::GRAY));
            label(
                ui,
                egui::pos2((left + right) * 0.5, rect.top() - 2.0),
                egui::Align2::CENTER_BOTTOM,
                ["R", "G", "B"][panel],
                CHANNELS[panel + 1],
            );
        }
        label(
            ui,
            egui::pos2(left, rect.bottom() + 5.0),
            egui::Align2::LEFT_TOP,
            "left",
            Color32::GRAY,
        );
        label(
            ui,
            egui::pos2(right, rect.bottom() + 5.0),
            egui::Align2::RIGHT_TOP,
            "right",
            Color32::GRAY,
        );
    }
    ui.small("X: original displayed-image horizontal position • Y: code value 0–255 • brightness: log(1 + measured count)");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        analysis::scopes::{ScopeError, scopes},
        media::CancelToken,
        render::PreviewFrame,
    };

    fn measured(stamp: FrameStamp) -> ScopeData {
        let frame = PreviewFrame {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
        };
        scopes(
            stamp,
            &RgbaSample::from_frame(&frame).unwrap(),
            &CancelToken::default(),
        )
        .unwrap()
    }

    #[test]
    fn measured_scope_presentation_preserves_real_counts_and_density() {
        let stamp = FrameStamp {
            epoch: 4,
            image_revision: 9,
        };
        let mut ui = AnalysisUi::new(None);
        ui.visible = true;
        ui.tab = AnalysisTab::Histogram;
        ui.current_image = Some(stamp);
        ui.epoch = Some(stamp.epoch);
        ui.desired_sample = Some(stamp);
        ui.accept_scope(Ok(measured(stamp)));
        let data = ui.scope_data.as_ref().unwrap();
        assert_eq!(data.sampled_pixels, 2);
        assert_eq!(data.histogram_yrgb[0][54], 1);
        assert_eq!(data.histogram_yrgb[0][182], 1);
        assert_eq!(data.histogram_yrgb[1][255], 1);
        assert_eq!(data.histogram_yrgb[2][255], 1);
        assert_eq!(data.histogram_yrgb[3][0], 2);
        let luma = density_image(data, AnalysisTab::LumaWaveform).unwrap();
        assert_eq!(luma.size, [128, 256]);
        assert_ne!(luma.pixels[(255 - 54) * 128], BACKGROUND);
        assert_ne!(luma.pixels[(255 - 182) * 128 + 127], BACKGROUND);
        let parade = density_image(data, AnalysisTab::RgbParade).unwrap();
        assert_eq!(parade.size, [384, 256]);
        // Raw measurements stay exact; per-plot maximum-count cells reach 255.
        for channel in 0..4 {
            assert_eq!(data.histogram_yrgb[channel].iter().sum::<u32>(), 2);
            assert_eq!(
                data.density_yrgb[channel * 128 * 256..(channel + 1) * 128 * 256]
                    .iter()
                    .sum::<u32>(),
                2
            );
        }
        assert_eq!(data.density_yrgb[54 * 128], 1);
        assert_eq!(data.density_yrgb[182 * 128 + 127], 1);
        assert_eq!(data.density_yrgb[128 * 256 + 255 * 128], 1);
        assert_eq!(data.density_yrgb[2 * 128 * 256 + 255 * 128 + 127], 1);
        assert_eq!(data.density_yrgb[3 * 128 * 256], 1);
        assert_eq!(parade.pixels[0], Color32::from_rgb(255, 0, 0));
        assert_eq!(parade.pixels[128 + 127], Color32::from_rgb(0, 255, 0));
        assert_eq!(parade.pixels[255 * 384 + 256], Color32::from_rgb(0, 0, 255));
        assert_eq!(parade.pixels[1], BACKGROUND);
    }

    #[test]
    fn late_scope_success_and_error_cannot_replace_current_image() {
        let old = FrameStamp {
            epoch: 4,
            image_revision: 9,
        };
        let current = FrameStamp {
            epoch: 5,
            image_revision: 9,
        };
        let mut ui = AnalysisUi::new(None);
        ui.visible = true;
        ui.tab = AnalysisTab::Histogram;
        ui.current_image = Some(current);
        ui.epoch = Some(current.epoch);
        ui.desired_sample = Some(current);
        ui.accept_scope(Ok(measured(old)));
        assert!(ui.scope_data.is_none());
        ui.accept_scope(Ok(measured(current)));
        let obsolete_request = FrameStamp {
            epoch: current.epoch,
            image_revision: current.image_revision - 1,
        };
        ui.accept_scope(Ok(measured(obsolete_request)));
        ui.accept_scope(Err(ScopeFailure {
            stamp: obsolete_request,
            error: ScopeError::Cancelled,
        }));
        ui.accept_scope(Err(ScopeFailure {
            stamp: old,
            error: ScopeError::Cancelled,
        }));
        assert_eq!(ui.scope_data.as_ref().unwrap().stamp, current);
        assert!(matches!(ui.scope_status, AnalysisStatus::Ready));
        ui.scope_data = None;
        ui.visible = false;
        ui.accept_scope(Ok(measured(current)));
        assert!(ui.scope_data.is_none());
    }

    #[test]
    fn playback_sync_consumes_real_worker_results_while_preview_advances_each_poll() {
        let mut studio = Studio::new(None, "no-file-io-here".into());
        studio.playing = true;
        studio.playhead = 900_000; // Deliberately unrelated to accepted-image identity.
        studio.preview = Some(PreviewFrame {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
        });
        let mut ui = AnalysisUi::new(None);
        ui.visible = true;
        ui.tab = AnalysisTab::Histogram;
        let mut submissions = vec![];
        let mut presentations = 0;
        for tick in 0..50_u64 {
            studio.preview_revision = tick + 1; // Studio poll installs a newer accepted image first.
            let before = ui.cadence.submitted;
            ui.sync_at(&studio, Duration::from_millis(tick * 20));
            if ui.cadence.submitted != before {
                submissions.push(tick * 20);
            }
            if let Some(data) = &ui.scope_data {
                presentations += 1;
                assert_eq!(data.stamp.epoch, studio.analysis_epoch());
                assert!(data.stamp.image_revision <= studio.preview_revision);
                assert_ne!(data.stamp.image_revision, studio.playhead as u64);
                assert_eq!(data.histogram_yrgb[0][54], 1);
                assert_eq!(data.histogram_yrgb[0][182], 1);
                assert_eq!(data.sampled_pixels, 2);
            }
            std::thread::sleep(Duration::from_millis(10)); // Real bounded worker settles between UI polls.
        }
        assert!(
            presentations >= 40,
            "playback discarded completed samples: {presentations} useful polls"
        );
        assert_eq!(submissions.len(), 10);
        assert!(submissions.windows(2).all(|pair| pair[1] - pair[0] >= 100));

        studio.playing = false;
        studio.preview_revision = 501;
        ui.sync_at(&studio, Duration::from_millis(981)); // Final paused sample bypasses throttle.
        assert_eq!(ui.cadence.submitted, Some((studio.analysis_epoch(), 501)));
        assert!(
            ui.scope_data.is_none(),
            "paused image must not show an older measurement"
        );
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(2));
            ui.sync_at(&studio, Duration::from_millis(982));
            if ui.scope_data.is_some() {
                break;
            }
        }
        assert_eq!(ui.scope_data.as_ref().unwrap().stamp.image_revision, 501);
        ui.visible = false;
        ui.sync_at(&studio, Duration::from_millis(983));
        assert!(ui.scope_worker.is_none());
        assert!(ui.scope_data.is_none());
        assert!(ui.cadence.submitted.is_none());
        ui.visible = true;
        studio.preview_revision = 502;
        ui.sync_at(&studio, Duration::from_millis(984));
        assert_eq!(ui.cadence.submitted, Some((studio.analysis_epoch(), 502)));
        let previous_epoch = studio.analysis_epoch();
        studio.new_project();
        assert_ne!(studio.analysis_epoch(), previous_epoch);
        ui.sync_at(&studio, Duration::from_millis(985));
        assert!(ui.scope_data.is_none());
        assert!(ui.scope_worker.is_none());
        assert!(ui.cadence.submitted.is_none());
    }

    #[test]
    fn per_plot_density_maximum_is_full_brightness_and_empty_stays_background() {
        let stamp = FrameStamp {
            epoch: 0,
            image_revision: 1,
        };
        let data = measured(stamp);
        for tab in [AnalysisTab::LumaWaveform, AnalysisTab::RgbParade] {
            let image = density_image(&data, tab).unwrap();
            assert_eq!(
                image
                    .pixels
                    .iter()
                    .map(|p| p.r().max(p.g()).max(p.b()))
                    .max(),
                Some(255)
            );
        }
        let empty = ScopeData {
            stamp,
            sampled_pixels: 0,
            histogram_yrgb: [[0; 256]; 4],
            density_yrgb: vec![0; 4 * 128 * 256],
        };
        for tab in [AnalysisTab::LumaWaveform, AnalysisTab::RgbParade] {
            assert!(
                density_image(&empty, tab)
                    .unwrap()
                    .pixels
                    .iter()
                    .all(|pixel| *pixel == BACKGROUND)
            );
        }
    }

    #[test]
    fn hidden_sync_does_not_sample_or_start_workers_or_touch_studio() {
        let mut studio = Studio::new(None, "no-file-io-here".into());
        studio.preview = Some(PreviewFrame {
            width: 0,
            height: 0,
            rgba: vec![],
        });
        let project = studio.project.clone();
        let status = studio.status.clone();
        let mut ui = AnalysisUi::new(None);
        ui.sync(&studio);
        assert!(ui.wave_worker.is_none());
        assert!(ui.scope_worker.is_none());
        assert!(ui.cadence.submitted.is_none());
        assert_eq!(studio.project, project);
        assert_eq!(studio.status, status);
        assert!(!studio.dirty);
        assert!(!studio.can_undo());
    }

    #[test]
    fn all_four_tabs_render_measured_data_headlessly_at_supported_sizes() {
        let stamp = FrameStamp {
            epoch: 4,
            image_revision: 9,
        };
        let ctx = egui::Context::default();
        for size in [egui::vec2(1280.0, 900.0), egui::vec2(1000.0, 760.0)] {
            for tab in [
                AnalysisTab::SourceWaveform,
                AnalysisTab::Histogram,
                AnalysisTab::LumaWaveform,
                AnalysisTab::RgbParade,
            ] {
                let mut ui = AnalysisUi::new(None);
                ui.visible = true;
                ui.tab = tab;
                ui.current_image = Some(stamp);
                ui.scope_data = Some(measured(stamp));
                ui.scope_status = AnalysisStatus::Ready;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| ui.show(ctx),
                );
                assert!(!output.shapes.is_empty());
                assert!(ui.wave_worker.is_none());
            }
        }
    }

    #[test]
    fn cadence_never_schedules_hidden_or_source_only_or_missing_image() {
        let cadence = ScopeCadence::default();
        assert!(!cadence.due(false, true, true, Some((1, 2)), Duration::ZERO));
        assert!(!cadence.due(true, false, false, Some((1, 2)), Duration::ZERO));
        assert!(!cadence.due(true, true, false, None, Duration::ZERO));
    }

    #[test]
    fn cadence_caps_playback_at_ten_hz_but_always_takes_final_paused_image() {
        let mut cadence = ScopeCadence::default();
        assert!(cadence.due(true, true, true, Some((7, 1)), Duration::ZERO));
        cadence.record((7, 1), Duration::ZERO);
        assert!(!cadence.due(true, true, true, Some((7, 2)), Duration::from_millis(99)));
        assert!(cadence.due(true, true, true, Some((7, 3)), Duration::from_millis(100)));
        assert!(cadence.due(true, true, false, Some((7, 2)), Duration::from_millis(1)));
        assert!(!cadence.due(true, true, false, Some((7, 1)), Duration::from_secs(1)));
    }

    #[test]
    fn cadence_compares_epoch_as_well_as_accepted_image_revision() {
        let mut cadence = ScopeCadence::default();
        cadence.record((7, 9), Duration::ZERO);
        assert!(cadence.due(true, true, false, Some((8, 9)), Duration::ZERO));
    }
}
