use super::{ExportContainer, ExportSettings, TimelineRenderPlan, graph};
use crate::{
    media::{CancelToken, JobSpec, Toolchain},
    render::{ExportEvent, ExportHandle, RenderError},
};
use std::path::{Path, PathBuf};

pub(super) fn start(
    plan: TimelineRenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    settings: ExportSettings,
    cancel: CancelToken,
) -> Result<ExportHandle, RenderError> {
    settings.validate()?;
    if tools
        .ffmpeg
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        return Err(RenderError::Invalid(
            "batch executables are not supported".into(),
        ));
    }
    let inputs = plan.inputs.clone();
    let total = plan.total_frames;
    let rate = plan.project.profile.frame_rate;
    let encoder = settings.encoder_name();
    let (sender, events) = std::sync::mpsc::channel();
    let worker_cancel = cancel.clone();
    std::thread::Builder::new()
        .name("timeline-resource-export".into())
        .spawn(move || {
            // The prepared builder is consumed before the child starts. Retain a
            // separate plan until the publisher's terminal event (child reaped),
            // including caption/font/graph resources. The relay only annotates
            // failures: it never retries another encoder or changes publication.
            let retained = plan.clone();
            let result = crate::render::export::start_prepared_export(
                inputs,
                total,
                rate,
                destination,
                worker_cancel,
                move |stage| job(&plan, &tools, stage, &settings),
            );
            match result {
                Ok(handle) => {
                    while let Ok(event) = handle.events.recv() {
                        let terminal = !matches!(event, ExportEvent::Progress(_));
                        let event = match event {
                            ExportEvent::Failed(detail) => {
                                ExportEvent::Failed(format!("encoder {encoder}: {detail}"))
                            }
                            event => event,
                        };
                        if sender.send(event).is_err() {
                            handle.cancel.cancel();
                        }
                        if terminal {
                            break;
                        }
                    }
                }
                Err(error) => {
                    let _ = sender.send(ExportEvent::Failed(format!("encoder {encoder}: {error}")));
                }
            }
            drop(retained);
        })?;
    Ok(ExportHandle { cancel, events })
}
fn job(
    plan: &TimelineRenderPlan,
    tools: &Toolchain,
    stage: &Path,
    settings: &ExportSettings,
) -> Result<JobSpec, RenderError> {
    let mut args = graph::base_args(plan);
    let (option, graph) = if let Some(files) = &plan.graph_files {
        ("-/filter_complex", files[0].as_os_str().to_owned())
    } else {
        ("-filter_complex", plan.filtergraph().into())
    };
    args.extend([
        option.into(),
        graph,
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        "[aout]".into(),
    ]);
    args.extend(settings.video_args()?);
    let (audio, mux) = match settings.container {
        ExportContainer::Mp4 => ("aac", "mp4"),
        ExportContainer::WebM => ("libopus", "webm"),
        ExportContainer::Matroska => ("pcm_f32le", "matroska"),
    };
    args.extend(["-c:a".into(), audio.into()]);
    if settings.container != ExportContainer::Matroska {
        args.extend([
            "-b:a".into(),
            format!("{}k", settings.audio_bitrate_kbps).into(),
        ]);
    }
    args.extend([
        "-ar".into(),
        "48000".into(),
        "-ac".into(),
        "2".into(),
        "-frames:v".into(),
        plan.total_frames.to_string().into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
        "-f".into(),
        mux.into(),
    ]);
    if settings.container == ExportContainer::Mp4 {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    args.push("-y".into());
    args.push(stage.as_os_str().to_owned());
    Ok(JobSpec {
        executable: tools.ffmpeg.clone(),
        args,
    })
}
