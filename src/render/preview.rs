use super::{CancelToken, RenderError, RenderPlan, Toolchain};
use crate::{
    domain::Frame,
    media::{JobSpec, run},
};
use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Debug)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn preview(
    plan: &RenderPlan,
    tools: &Toolchain,
    frame: Frame,
    cancel: &CancelToken,
) -> Result<PreviewFrame, RenderError> {
    if frame.0 < 0 || frame.0 >= plan.frame_count() {
        return Err(RenderError::Invalid(format!(
            "preview frame {} is outside [0,{})",
            frame.0,
            plan.frame_count()
        )));
    }
    if cancel.is_cancelled() {
        return Err(RenderError::Cancelled);
    }
    let mut args: Vec<OsString> = ["-v", "error", "-nostdin", "-filter_complex_threads", "1"]
        .map(Into::into)
        .to_vec();
    args.extend(plan.input_args());
    args.extend([
        OsString::from("-filter_complex"),
        super::filtergraph::preview_graph(plan, frame.0).into(),
        OsString::from("-map"),
        "[vout]".into(),
        OsString::from("-frames:v"),
        "1".into(),
        OsString::from("-f"),
        "rawvideo".into(),
        OsString::from("-pix_fmt"),
        "rgba".into(),
        PathBuf::from("pipe:1").into_os_string(),
    ]);
    let output = run(
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args,
        },
        cancel,
    )?;
    let expected = 1280usize * 720 * 4;
    if output.stdout.len() != expected {
        return Err(RenderError::Invalid(format!(
            "FFmpeg returned {} bytes for RGBA frame; expected {expected}",
            output.stdout.len()
        )));
    }
    Ok(PreviewFrame {
        width: 1280,
        height: 720,
        rgba: output.stdout,
    })
}
