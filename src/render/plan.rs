use crate::{
    domain::{Project, validate},
    render::{RenderError, absolute_file},
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct RenderPlan {
    pub project: Project,
    pub inputs: Vec<PathBuf>,
    pub total_frames: i64,
    pub(crate) segments: Vec<Segment>,
}

#[derive(Clone, Debug)]
pub(crate) struct Segment {
    pub in_frame: i64,
    pub out_frame: i64,
    pub in_sample: i64,
    pub out_sample: i64,
    pub audio_offset_samples: Option<i64>,
    pub video_stream_index: usize,
    pub audio_stream_index: Option<usize>,
}

pub fn compile(project: &Project, base_dir: &Path) -> Result<RenderPlan, RenderError> {
    validate(project)?;
    if project.track.clips.is_empty() {
        return Err(RenderError::Invalid("timeline is empty".into()));
    }
    let mut inputs = Vec::with_capacity(project.track.clips.len());
    let mut segments = Vec::with_capacity(project.track.clips.len());
    let mut total_frames = 0i64;
    for clip in &project.track.clips {
        let asset = project
            .assets
            .get(&clip.asset_id)
            .ok_or_else(|| RenderError::Invalid(format!("missing asset {}", clip.asset_id)))?;
        let stored = &asset.path;
        // Domain validation rejects traversal/absolute paths. Canonicalizing the resolved path
        // also prevents a symlink below base_dir from escaping the selected project directory.
        // Match persistence resolution: both stored separator conventions are portable.
        let relative = if let Some(text) = stored.to_str() {
            text.split(['/', '\\'])
                .filter(|part| !part.is_empty() && *part != ".")
                .collect::<PathBuf>()
        } else {
            stored.clone()
        };
        let resolved = absolute_file(base_dir.join(relative))?;
        let root = base_dir.canonicalize()?;
        if !resolved.starts_with(root) {
            return Err(RenderError::Invalid(format!(
                "input escapes project directory: {}",
                stored.display()
            )));
        }
        let video = &asset.info.video;
        if let Some(audio) = &asset.info.audio
            && audio.stream_index == video.stream_index
        {
            return Err(RenderError::Invalid(format!(
                "audio and video share stream index for {}",
                clip.asset_id
            )));
        }
        let video_offset = video.start_pts as f64 * f64::from(video.time_base.num)
            / f64::from(video.time_base.den);
        if !video_offset.is_finite() {
            return Err(RenderError::Invalid(format!(
                "unsupported video start offset for {}",
                clip.asset_id
            )));
        }
        let duration = clip.duration()?.0;
        let in_sample = clip
            .in_frame
            .0
            .checked_mul(1600)
            .ok_or(crate::domain::DomainError::FrameOverflow)?;
        let out_sample = clip
            .out_frame
            .0
            .checked_mul(1600)
            .ok_or(crate::domain::DomainError::FrameOverflow)?;
        let _duration_samples = duration
            .checked_mul(1600)
            .ok_or(crate::domain::DomainError::FrameOverflow)?;
        total_frames = total_frames
            .checked_add(duration)
            .ok_or(crate::domain::DomainError::FrameOverflow)?;
        inputs.push(resolved);
        let audio_offset_samples = if let Some(audio) = &asset.info.audio {
            let difference = audio.start_pts as f64 * f64::from(audio.time_base.num)
                / f64::from(audio.time_base.den)
                - video_offset;
            let samples = (difference * 48_000.0).round();
            if !samples.is_finite() || samples < i64::MIN as f64 || samples > i64::MAX as f64 {
                return Err(RenderError::Invalid(format!(
                    "unsupported audio start offset for {}",
                    clip.asset_id
                )));
            }
            Some(samples as i64)
        } else {
            None
        };
        segments.push(Segment {
            audio_offset_samples,
            in_sample,
            out_sample,
            in_frame: clip.in_frame.0,
            out_frame: clip.out_frame.0,
            video_stream_index: video.stream_index,
            audio_stream_index: asset.info.audio.as_ref().map(|a| a.stream_index),
        });
    }
    Ok(RenderPlan {
        project: project.clone(),
        inputs,
        total_frames,
        segments,
    })
}

impl RenderPlan {
    pub fn filtergraph(&self) -> String {
        super::filtergraph::filtergraph(self)
    }
    pub fn input_args(&self) -> Vec<OsString> {
        self.inputs
            .iter()
            .flat_map(|path| [OsString::from("-i"), path.as_os_str().to_os_string()])
            .collect()
    }
    pub(crate) fn frame_count(&self) -> i64 {
        self.total_frames
    }
}
