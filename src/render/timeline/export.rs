use super::{ExportContainer, ExportSettings, TimelineRenderPlan, graph};
use crate::{
    media::{CancelToken, JobSpec, Toolchain},
    render::{ExportEvent, ExportHandle, RenderError, export::PreparedExport},
};
use std::path::{Path, PathBuf};

mod direct;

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
                worker_cancel.clone(),
                move |stage| job(&plan, &tools, stage, &settings, &worker_cancel),
            );
            match result {
                Ok(handle) => {
                    let mut progress = -1.0;
                    while let Ok(event) = handle.events.recv() {
                        let terminal = !matches!(event, ExportEvent::Progress(_));
                        let event = match event {
                            // A decoder retry starts its own progress clock at zero.
                            ExportEvent::Progress(p) if p <= progress => continue,
                            ExportEvent::Progress(p) => {
                                progress = p;
                                ExportEvent::Progress(p)
                            }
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
    cancel: &CancelToken,
) -> Result<PreparedExport, RenderError> {
    let (direct, retry) = direct::prepare(plan, tools, settings, cancel)
        .map_or((None, None), |(primary, retry)| (Some(primary), retry));
    if settings.source_lossless() && direct.is_none() {
        if cancel.is_cancelled() {
            return Err(RenderError::Cancelled);
        }
        return Err(RenderError::Invalid(
            "Source lossless needs continuous cuts at integer speeds (1×–16×) from progressive 8-bit 4:2:0 MP4 video with the same size, pixel aspect and constant project FPS. Check source resolution and remove visual effects, overlaps, gaps or captions.".into(),
        ));
    }
    let primary = encode(plan, tools, stage, settings, direct)?;
    let software_decode = retry
        .map(|d| encode(plan, tools, stage, settings, Some(d)).map(|job| job.args))
        .transpose()?;
    Ok(PreparedExport {
        primary,
        software_decode,
    })
}

fn encode(
    plan: &TimelineRenderPlan,
    tools: &Toolchain,
    stage: &Path,
    settings: &ExportSettings,
    direct: Option<direct::Direct>,
) -> Result<JobSpec, RenderError> {
    let copy_audio = direct.as_ref().and_then(|d| d.copy_audio);
    let (mut args, option, graph, cuda) = match direct {
        Some(d) => {
            let (option, graph) = if let Some(resources) = &plan.resources {
                (
                    "-/filter_complex",
                    resources.write("export", &d.graph)?.into_os_string(),
                )
            } else {
                ("-filter_complex", d.graph.into())
            };
            (d.args, option, graph, d.cuda)
        }
        None => {
            let (option, graph) = if let Some(files) = &plan.graph_files {
                ("-/filter_complex", files[0].as_os_str().to_owned())
            } else {
                ("-filter_complex", plan.filtergraph().into())
            };
            (graph::base_args(plan), option, graph, false)
        }
    };
    args.extend([
        option.into(),
        graph,
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        copy_audio.map_or_else(|| "[aout]".into(), |index| format!("0:{index}").into()),
    ]);
    args.extend(settings.video_args_for_input(cuda)?);
    let (audio, mux) = match settings.container {
        ExportContainer::Mp4 => ("aac", "mp4"),
        ExportContainer::WebM => ("libopus", "webm"),
        ExportContainer::Matroska => ("pcm_f32le", "matroska"),
    };
    if settings.source_lossless() {
        args.extend(["-fps_mode:v".into(), "passthrough".into()]);
    }
    if copy_audio.is_some() {
        args.extend(["-c:a".into(), "copy".into()]);
    } else {
        args.extend(["-c:a".into(), audio.into()]);
        if settings.container != ExportContainer::Matroska {
            args.extend([
                "-b:a".into(),
                format!("{}k", settings.audio_bitrate_kbps).into(),
            ]);
        }
        args.extend(["-ar".into(), "48000".into(), "-ac".into(), "2".into()]);
    }
    args.extend([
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
