//! Immutable shared multitrack rendering for preview, playback and safe export.
use crate::{
    media::{CancelToken, JobSpec, Toolchain},
    render::{ExportHandle, PreviewFrame, RenderError},
    timeline::{Frame, Project},
};
use std::{
    borrow::Cow,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};
pub mod capabilities;
mod coalesce;
mod effects;
pub(crate) use effects::scale_fits;
mod export;
mod graph;
mod resolution;
mod resources;
pub use resolution::{ExportResolution, export_source_candidates, project_for_export};
mod settings;
pub use settings::{EncodingBackend, ExportContainer, ExportQuality, ExportSettings, VideoCodec};
mod subtitles;
mod transitions;
mod window;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportPreset {
    H264Mp4,
    HevcMp4,
    Vp9Webm,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportOptions {
    pub preset: ExportPreset,
    pub crf: u8,
    pub audio_bitrate_kbps: u32,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            preset: ExportPreset::H264Mp4,
            crf: 20,
            audio_bitrate_kbps: 192,
        }
    }
}
#[derive(Clone, Debug)]
pub struct TimelineRenderPlan {
    project: Project,
    inputs: Vec<PathBuf>,
    graph: String,
    total_frames: i64,
    stills: Vec<bool>,
    resources: Option<Arc<resources::RenderResources>>,
    graph_files: Option<[PathBuf; 1]>,
    captions: Vec<subtitles::Caption>,
}
impl TimelineRenderPlan {
    /// Original validated edit. Input slots correspond to the render snapshot,
    /// which can contain fewer clips than this project.
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn total_frames(&self) -> i64 {
        self.total_frames
    }
    pub fn inputs(&self) -> &[PathBuf] {
        &self.inputs
    }
    pub fn input_args(&self) -> Vec<OsString> {
        let mut a = Vec::new();
        for slot in 0..self.inputs.len() {
            self.append_input(&mut a, slot, false);
        }
        a
    }
    fn append_input(&self, a: &mut Vec<OsString>, slot: usize, scrub: bool) {
        let path = &self.inputs[slot];
        let still = &self.stills[slot];
        if *still {
            a.extend([
                "-f".into(),
                "image2".into(),
                "-pattern_type".into(),
                "none".into(),
                "-loop".into(),
                "1".into(),
                "-framerate".into(),
                format!(
                    "{}/{}",
                    self.project.profile.frame_rate.num, self.project.profile.frame_rate.den
                )
                .into(),
            ]);
        }
        // Limit decoder frame buffering on short scrub pipes, not normal playback.
        if scrub {
            a.extend(["-threads:v".into(), "2".into()]);
        }
        a.push("-i".into());
        a.push(path.as_os_str().to_owned());
    }
    pub fn filtergraph(&self) -> String {
        self.graph.clone()
    }
    /// Keep this plan (or a clone) alive until the returned raw job is reaped.
    pub fn video_job(&self, tools: &Toolchain, start: Frame) -> Result<JobSpec, RenderError> {
        self.stream_job(tools, start, graph::Stream::Video)
    }
    /// Bounded video-only lookahead for a scrub worker. Hold this plan or a
    /// clone until the job exits, just as for `video_job`.
    pub(crate) fn scrub_job(&self, tools: &Toolchain, at: i64) -> Result<JobSpec, RenderError> {
        self.stream_job(tools, Frame(at), graph::Stream::Scrub)
    }
    pub(crate) fn supports_scrub_window(&self) -> bool {
        window::eligible(self)
    }
    /// Interactive single-layer scrub after packet times have been checked.
    pub(crate) fn grid_scrub_job(
        &self,
        tools: &Toolchain,
        at: i64,
    ) -> Result<JobSpec, RenderError> {
        self.stream_job(tools, Frame(at), graph::Stream::GridScrub)
    }
    /// Keep this plan (or a clone) alive until the returned raw job is reaped.
    pub fn audio_job(&self, tools: &Toolchain, start: Frame) -> Result<JobSpec, RenderError> {
        self.stream_job(tools, start, graph::Stream::Audio)
    }
    fn stream_job(
        &self,
        tools: &Toolchain,
        start: Frame,
        stream: graph::Stream,
    ) -> Result<JobSpec, RenderError> {
        let render = self.render_snapshot();
        graph::stream_job(&render, tools, start, stream)
    }
    // Keep project() faithful to the edit while giving the windowed video,
    // audio and export builders exactly the clips used to allocate input slots.
    fn render_snapshot(&self) -> Cow<'_, Self> {
        // This compiler allocates exactly one slot per retained clip. Only
        // compacted plans need to replay the fold against the frozen edit.
        let count: usize = self.project.tracks.iter().map(|t| t.clips.len()).sum();
        if count == self.inputs.len() {
            return Cow::Borrowed(self);
        }
        let mut render = self.clone();
        coalesce::compact(&mut render.project);
        Cow::Owned(render)
    }
}
pub fn compile(project: &Project, base: &Path) -> Result<TimelineRenderPlan, RenderError> {
    let Some(render) = coalesce::snapshot(project)? else {
        return graph::compile(project, base);
    };
    let mut plan = graph::compile(&render, base)?;
    plan.project = project.clone();
    Ok(plan)
}
pub fn preview(
    plan: &TimelineRenderPlan,
    tools: &Toolchain,
    frame: Frame,
    cancel: &CancelToken,
) -> Result<PreviewFrame, RenderError> {
    if cancel.is_cancelled() {
        return Err(RenderError::Cancelled);
    }
    let job = plan.stream_job(tools, frame, graph::Stream::Preview)?;
    let out = crate::media::run(&job, cancel).map_err(|e| {
        if cancel.is_cancelled() {
            RenderError::Cancelled
        } else {
            e.into()
        }
    })?;
    let p = &plan.project.profile;
    let expected = p.width as usize * p.height as usize * 4;
    if out.stdout.len() != expected {
        return Err(RenderError::Invalid(format!(
            "RGBA frame has {} bytes; expected {expected}",
            out.stdout.len()
        )));
    }
    Ok(PreviewFrame {
        width: p.width,
        height: p.height,
        rgba: out.stdout,
    })
}
pub fn start_export(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    options: ExportOptions,
) -> Result<ExportHandle, RenderError> {
    start_export_with_cancel(plan, tools, destination, options, CancelToken::default())
}
pub fn start_export_with_cancel(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    options: ExportOptions,
    cancel: CancelToken,
) -> Result<ExportHandle, RenderError> {
    start_export_with_settings_and_cancel(plan, tools, destination, options.into(), cancel)
}
/// Export with the selected encoder and muxer. CUDA input failures may retry
/// with software decoding while keeping the same video encoder.
pub fn start_export_with_settings(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    settings: ExportSettings,
) -> Result<ExportHandle, RenderError> {
    start_export_with_settings_and_cancel(
        plan,
        tools,
        destination,
        settings,
        CancelToken::default(),
    )
}
pub fn start_export_with_settings_and_cancel(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    settings: ExportSettings,
    cancel: CancelToken,
) -> Result<ExportHandle, RenderError> {
    export::start(plan, tools, destination, settings, cancel)
}
