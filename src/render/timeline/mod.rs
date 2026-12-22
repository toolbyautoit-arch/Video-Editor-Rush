//! Immutable shared multitrack rendering for preview, playback and safe export.
use crate::{
    media::{CancelToken, JobSpec, Toolchain},
    render::{ExportHandle, PreviewFrame, RenderError},
    timeline::{Frame, Project},
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};
pub mod capabilities;
mod effects;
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
            self.append_input(&mut a, slot);
        }
        a
    }
    fn append_input(&self, a: &mut Vec<OsString>, slot: usize) {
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
        a.push("-i".into());
        a.push(path.as_os_str().to_owned());
    }
    pub fn filtergraph(&self) -> String {
        self.graph.clone()
    }
    /// Keep this plan (or a clone) alive until the returned raw job is reaped.
    pub fn video_job(&self, tools: &Toolchain, start: Frame) -> Result<JobSpec, RenderError> {
        graph::stream_job(self, tools, start, true, false)
    }
    /// Keep this plan (or a clone) alive until the returned raw job is reaped.
    pub fn audio_job(&self, tools: &Toolchain, start: Frame) -> Result<JobSpec, RenderError> {
        graph::stream_job(self, tools, start, false, false)
    }
}
pub fn compile(project: &Project, base: &Path) -> Result<TimelineRenderPlan, RenderError> {
    graph::compile(project, base)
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
    let job = graph::stream_job(plan, tools, frame, true, true)?;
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
/// Export the shared compositor with an explicitly selected encoder and muxer.
/// Hardware failures remain failures; no software retry is performed.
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
