//! Nonblocking export with private staging and atomic, no-replace publication.
use super::{RenderError, RenderPlan};
use crate::media::{CancelToken, JobSpec, STDERR_LIMIT, Toolchain};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub enum ExportEvent {
    Progress(f32),
    Completed(PathBuf),
    Cancelled,
    Failed(String),
}

pub struct ExportHandle {
    pub cancel: CancelToken,
    pub events: Receiver<ExportEvent>,
}
impl Drop for ExportHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Starts immediately; validation, filesystem operations, encoding and cleanup run
/// off the caller thread. Dropping the handle requests cancellation, never joins.
pub fn start_export(
    plan: RenderPlan,
    tools: Toolchain,
    destination: PathBuf,
) -> Result<ExportHandle, RenderError> {
    start_export_with_cancel(plan, tools, destination, CancelToken::default())
}

/// Carries preparation cancellation through encoder startup and publication.
pub(crate) fn start_export_with_cancel(
    plan: RenderPlan,
    tools: Toolchain,
    destination: PathBuf,
    cancel: CancelToken,
) -> Result<ExportHandle, RenderError> {
    let worker_cancel = cancel.clone();
    let (sender, events) = mpsc::channel();
    thread::Builder::new()
        .name("mp4-export".into())
        .spawn(move || {
            let event = match export_worker(plan, tools, &destination, &worker_cancel, &sender) {
                Ok(()) => ExportEvent::Completed(destination),
                Err(RenderError::Cancelled) => ExportEvent::Cancelled,
                Err(error) => ExportEvent::Failed(error.to_string()),
            };
            let _ = sender.send(event);
        })?;
    Ok(ExportHandle { cancel, events })
}

/// Parses actual FFmpeg progress records. Time units are microseconds (including
/// FFmpeg's historical `out_time_ms` spelling); the project grid is fixed 30fps.
pub fn parse_progress(line: &str, total_frames: i64) -> Option<f32> {
    parse_progress_at_rate(line, total_frames, crate::domain::Rate { num: 30, den: 1 })
}

pub(crate) fn parse_progress_at_rate(
    line: &str,
    total_frames: i64,
    rate: crate::domain::Rate,
) -> Option<f32> {
    if total_frames <= 0 || rate.num == 0 || rate.den == 0 {
        return None;
    }
    let (key, value) = line.trim().split_once('=')?;
    let value: u64 = value.trim().parse().ok()?;
    let frames = match key {
        "frame" => value as f64,
        "out_time_us" | "out_time_ms" => {
            value as f64 * f64::from(rate.num) / f64::from(rate.den) / 1_000_000.0
        }
        _ => return None,
    };
    Some((frames / total_frames as f64).clamp(0.0, 1.0) as f32)
}

fn check_cancel(cancel: &CancelToken) -> Result<(), RenderError> {
    if cancel.is_cancelled() {
        Err(RenderError::Cancelled)
    } else {
        Ok(())
    }
}

/// The only file to which FFmpeg may write. Its name is reserved with create_new
/// in the canonical destination directory; `-y` is never used on user paths.
struct Stage(PathBuf);
impl Stage {
    fn reserve(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for _ in 0..128 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                ".shotcut-export-{}-{nonce}-{id}.stage",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    drop(file);
                    return Ok(Self(path));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "unable to reserve private export stage",
        ))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

// Also reaps on exceptional exits (e.g. failure to start a pipe-drain thread).
struct ReapedChild(Child);
impl Drop for ReapedChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn export_worker(
    mut plan: RenderPlan,
    tools: Toolchain,
    destination: &Path,
    cancel: &CancelToken,
    events: &Sender<ExportEvent>,
) -> Result<(), RenderError> {
    check_cancel(cancel)?;
    crate::domain::validate(&plan.project)?;
    if plan.total_frames <= 0
        || plan.project.duration()?.0 != plan.total_frames
        || plan.inputs.len() != plan.project.track.clips.len()
    {
        return Err(RenderError::Invalid(
            "inconsistent or empty render plan".into(),
        ));
    }
    if tools
        .ffmpeg
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
    {
        return Err(RenderError::Invalid(
            "batch executables are not supported".into(),
        ));
    }
    let name = destination
        .file_name()
        .ok_or_else(|| RenderError::Invalid("destination must name a file".into()))?;
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent)?;
    let target = parent.join(name);
    match fs::symlink_metadata(&target) {
        Ok(_) => {
            return Err(RenderError::Invalid(
                "destination already exists; export never overwrites".into(),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    // Canonical paths cannot be confused with FFmpeg options or protocols; no path
    // is interpolated into a shell command or the shared filtergraph.
    for input in &mut plan.inputs {
        *input = fs::canonicalize(&*input)?;
        if !input.is_file() {
            return Err(RenderError::Invalid("input must be a local file".into()));
        }
        if input == &target {
            return Err(RenderError::Invalid(
                "destination is an input source".into(),
            ));
        }
    }
    check_cancel(cancel)?;
    let stage = Stage::reserve(&parent)?;
    let job = export_job(&plan, &tools, &stage.0);
    run_streaming(&job, plan.total_frames, cancel, events)?;
    check_cancel(cancel)?;
    publish_stage(&stage, &target, cancel)?;
    Ok(())
}

fn publish_stage(stage: &Stage, target: &Path, cancel: &CancelToken) -> Result<(), RenderError> {
    check_cancel(cancel)?;
    let mut file = OpenOptions::new().read(true).write(true).open(&stage.0)?;
    if file.metadata()?.len() == 0 {
        return Err(RenderError::Invalid(
            "FFmpeg produced an empty MP4 stage".into(),
        ));
    }
    file.flush()?;
    file.sync_all()?;
    drop(file);
    // Hard-link publication is atomic and fails rather than replacing a target created
    // after the initial destination check. Unsupported filesystems are explicit errors.
    check_cancel(cancel)?;
    fs::hard_link(&stage.0, target).map_err(|e| {
        RenderError::Invalid(format!(
            "atomic no-replace hard-link publication failed (no rename fallback): {e}"
        ))
    })?;
    fs::remove_file(&stage.0)?;
    Ok(())
}

fn export_job(plan: &RenderPlan, tools: &Toolchain, stage: &Path) -> JobSpec {
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-filter_complex_threads",
        "1",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.extend(plan.input_args());
    args.extend([
        OsString::from("-filter_complex"),
        OsString::from(plan.filtergraph()),
    ]);
    args.extend(
        [
            "-map",
            "[vout]",
            "-map",
            "[aout]",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-frames:v",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(plan.total_frames.to_string().into());
    args.extend(
        ["-progress", "pipe:1", "-nostats", "-f", "mp4", "-y"]
            .into_iter()
            .map(OsString::from),
    );
    args.push(stage.as_os_str().to_owned());
    JobSpec {
        executable: tools.ffmpeg.clone(),
        args,
    }
}

fn drain_stderr(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let n = pipe.read(&mut buffer)?;
        if n == 0 {
            return Ok(kept);
        }
        let count = n.min(STDERR_LIMIT.saturating_sub(kept.len()));
        kept.extend_from_slice(&buffer[..count]);
    }
}

#[cfg(test)]
fn drain_progress(
    pipe: impl Read,
    total: i64,
    cancel: CancelToken,
    events: Sender<ExportEvent>,
) -> io::Result<()> {
    drain_progress_at_rate(
        pipe,
        total,
        crate::domain::Rate { num: 30, den: 1 },
        cancel,
        events,
    )
    .map(|_| ())
}

fn drain_progress_at_rate(
    mut pipe: impl Read,
    total: i64,
    rate: crate::domain::Rate,
    cancel: CancelToken,
    events: Sender<ExportEvent>,
) -> io::Result<Option<u64>> {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::with_capacity(256);
    let mut oversized = false;
    let mut last = -1.0f32;
    let mut frames = None;
    let mut final_count = None;
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            return Ok(final_count);
        }
        for byte in &buffer[..count] {
            if *byte == b'\n' {
                let record = String::from_utf8_lossy(&line);
                if !oversized {
                    if let Some(value) = record.trim().strip_prefix("frame=") {
                        frames = value.trim().parse().ok();
                    } else if record.trim() == "progress=end" {
                        final_count = frames;
                    }
                }
                if !oversized
                    && let Some(progress) = parse_progress_at_rate(&record, total, rate)
                    && progress > last
                    && !cancel.is_cancelled()
                {
                    last = progress;
                    if events.send(ExportEvent::Progress(progress)).is_err() {
                        cancel.cancel();
                    }
                }
                line.clear();
                oversized = false;
            } else if line.len() < 4096 {
                line.push(*byte);
            } else {
                oversized = true;
            }
        }
    }
}

fn run_streaming(
    job: &JobSpec,
    total: i64,
    cancel: &CancelToken,
    events: &Sender<ExportEvent>,
) -> Result<(), RenderError> {
    run_streaming_at_rate(
        job,
        total,
        crate::domain::Rate { num: 30, den: 1 },
        cancel,
        events,
    )
}

fn run_streaming_at_rate(
    job: &JobSpec,
    total: i64,
    rate: crate::domain::Rate,
    cancel: &CancelToken,
    events: &Sender<ExportEvent>,
) -> Result<(), RenderError> {
    check_cancel(cancel)?;
    let mut command = Command::new(&job.executable);
    command
        .args(&job.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000008); // CREATE_NO_WINDOW | DETACHED_PROCESS; retain streaming pipes.
    }
    let child = command.spawn()?;
    let mut child = ReapedChild(child);
    let stdout = child.0.stdout.take().expect("piped stdout");
    let stderr = child.0.stderr.take().expect("piped stderr");
    let reader_cancel = cancel.clone();
    let sender = events.clone();
    let out = thread::Builder::new()
        .name("export-progress".into())
        .spawn(move || drain_progress_at_rate(stdout, total, rate, reader_cancel, sender))?;
    let err = match thread::Builder::new()
        .name("export-stderr".into())
        .spawn(move || drain_stderr(stderr))
    {
        Ok(reader) => reader,
        Err(e) => {
            drop(child);
            let _ = out.join();
            return Err(e.into());
        }
    };
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.0.kill();
            let _ = child.0.wait();
            break Err(RenderError::Cancelled);
        }
        match child.0.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let _ = child.0.kill();
                let _ = child.0.wait();
                break Err(e.into());
            }
        }
    };
    // Never leave either pipe undrained; cancellation has killed and waited first.
    let stdout = out
        .join()
        .map_err(|_| io::Error::other("export progress reader panicked"));
    let stderr = err
        .join()
        .map_err(|_| io::Error::other("export stderr reader panicked"));
    let status = status?;
    check_cancel(cancel)?;
    let stderr = stderr??;
    if !status.success() {
        return Err(RenderError::Invalid(format!(
            "FFmpeg export failed ({status}): {}",
            String::from_utf8_lossy(&stderr)
        )));
    }
    // -frames:v caps the output but FFmpeg can exit successfully even if a
    // source ended early. Never publish a known-short video as complete.
    if let Some(frames) = stdout??
        && frames < total as u64
    {
        return Err(RenderError::Invalid(format!(
            "FFmpeg produced only {frames} of {total} video frames"
        )));
    }
    Ok(())
}

pub(crate) struct PreparedExport {
    pub primary: JobSpec,
    /// Optional replacement arguments for a CUDA input failure. The selected
    /// executable, video encoder, quality, audio settings and stage stay fixed.
    pub software_decode: Option<Vec<OsString>>,
}

fn cuda_input_error(detail: &str) -> bool {
    const INPUT_ERRORS: &[&str] = &[
        "cuda_error_",
        "scale_cuda",
        "pad_cuda",
        "overlay_cuda",
        "parsed_hwupload_",
        "format cuda",
        "device type cuda",
        "nvdec",
        "cuvid",
        "hwaccel",
        "hardware frames",
        "device creation failed",
    ];
    // FFmpeg can report that NVENC never received a frame after a decoder
    // or filter failed. Ignore encoder diagnostics only on their own lines.
    detail.to_ascii_lowercase().lines().any(|line| {
        !line.contains("_nvenc @")
            && !line.contains("error while opening encoder")
            && INPUT_ERRORS.iter().any(|s| line.contains(s))
    })
}

/// Shared safe publisher for already-validated immutable render plans. The builder
/// receives only our private create_new-reserved stage, never a user destination.
pub(crate) fn start_prepared_export<F>(
    inputs: Vec<PathBuf>,
    total: i64,
    rate: crate::domain::Rate,
    destination: PathBuf,
    cancel: CancelToken,
    build: F,
) -> Result<ExportHandle, RenderError>
where
    F: FnOnce(&Path) -> Result<PreparedExport, RenderError> + Send + 'static,
{
    let worker_cancel = cancel.clone();
    let (sender, events) = mpsc::channel();
    thread::Builder::new()
        .name("timeline-export".into())
        .spawn(move || {
            let result =
                (|| {
                    check_cancel(&worker_cancel)?;
                    let name = destination.file_name().ok_or_else(|| {
                        RenderError::Invalid("destination must name a file".into())
                    })?;
                    let parent = destination
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or_else(|| Path::new("."))
                        .canonicalize()?;
                    let target = parent.join(name);
                    match fs::symlink_metadata(&target) {
                        Ok(_) => {
                            return Err(RenderError::Invalid(
                                "destination already exists; export never overwrites".into(),
                            ));
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                    for input in inputs {
                        let canonical = input.canonicalize()?;
                        if !canonical.is_file() || canonical == target {
                            return Err(RenderError::Invalid(
                                "destination is a source or input is not a local file".into(),
                            ));
                        }
                    }
                    check_cancel(&worker_cancel)?;
                    let stage = Stage::reserve(&parent)?;
                    let PreparedExport {
                        primary: mut job,
                        software_decode,
                    } = build(&stage.0)?;
                    if job.executable.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")
                    }) {
                        return Err(RenderError::Invalid(
                            "batch executables are not supported".into(),
                        ));
                    }
                    let result = run_streaming_at_rate(&job, total, rate, &worker_cancel, &sender);
                    match (result, software_decode) {
                        (Err(RenderError::Invalid(detail)), Some(args))
                            if cuda_input_error(&detail) =>
                        {
                            // The first child and both pipe readers have finished. A
                            // cancelled or failed publication never enters this path.
                            check_cancel(&worker_cancel)?;
                            OpenOptions::new()
                                .write(true)
                                .truncate(true)
                                .open(&stage.0)?;
                            job.args = args;
                            run_streaming_at_rate(&job, total, rate, &worker_cancel, &sender)?;
                        }
                        (result, _) => result?,
                    }
                    publish_stage(&stage, &target, &worker_cancel)
                })();
            let event = match result {
                Ok(()) => ExportEvent::Completed(destination),
                Err(RenderError::Cancelled) => ExportEvent::Cancelled,
                Err(e) => ExportEvent::Failed(e.to_string()),
            };
            let _ = sender.send(event);
        })?;
    Ok(ExportHandle { cancel, events })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{AssetId, Clip, Frame, MediaAsset, MediaInfo, Project, Rate, VideoInfo};

    #[test]
    fn retry_only_cuda_input_failures() {
        for detail in [
            "[h264 @ 0x10] Failed setup for format cuda: hwaccel initialisation returned error.",
            "[hevc @ 0x10] Failed loading nvcuvid.dll",
            "[AVFilterGraph @ 0x10] No such filter: 'pad_cuda'",
            "[AVFilterGraph @ 0x10] No such filter: 'overlay_cuda'",
            "[Parsed_scale_cuda_5 @ 0x10] Failed to configure output pad",
            "[Parsed_pad_cuda_0 @ 0x10] Failed to configure output pad\n\
             [vost#0:0/h264_nvenc @ 0x20] [enc:h264_nvenc @ 0x30] Could not open encoder before EOF",
            "Device creation failed: -12.",
        ] {
            assert!(cuda_input_error(detail), "{detail}");
        }
        for detail in [
            "[h264_nvenc @ 0x10] Cannot load nvcuda.dll",
            "[hevc_nvenc @ 0x10] CUDA_ERROR_OUT_OF_MEMORY",
            "[h264_nvenc @ 0x10] CUDA_ERROR_OUT_OF_MEMORY\nError while opening encoder",
            "Error opening input file D:/Videos/cuda-demo.mp4",
            "Error writing trailer: No space left on device",
        ] {
            assert!(!cuda_input_error(detail), "{detail}");
        }
    }

    #[test]
    fn supplied_cancel_token_is_shared_with_handle_and_worker() {
        let plan = RenderPlan {
            project: Project::default(),
            inputs: vec![],
            total_frames: 0,
            segments: vec![],
        };
        let tools = Toolchain {
            ffmpeg: "unused-ffmpeg".into(),
            ffprobe: "unused-ffprobe".into(),
        };
        let cancel = CancelToken::default();
        cancel.cancel();
        let handle = start_export_with_cancel(
            plan.clone(),
            tools.clone(),
            "unused.mp4".into(),
            cancel.clone(),
        )
        .unwrap();
        assert!(handle.cancel.is_cancelled());
        assert_eq!(
            handle.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            ExportEvent::Cancelled
        );
        let cancel = CancelToken::default();
        let handle =
            start_export_with_cancel(plan, tools, "unused.mp4".into(), cancel.clone()).unwrap();
        handle.cancel.cancel();
        assert!(cancel.is_cancelled());
    }
    #[test]
    fn publication_refuses_destination_race_and_preserves_existing_file() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
        let stage = Stage::reserve(&root).unwrap();
        fs::write(&stage.0, b"complete stage").unwrap();
        let target = root.join(format!("export-race-{}.mp4", std::process::id()));
        fs::write(&target, b"race winner").unwrap();
        let result = publish_stage(&stage, &target, &CancelToken::default());
        assert!(
            matches!(result, Err(RenderError::Invalid(message)) if message.contains("hard-link publication failed"))
        );
        assert_eq!(fs::read(&target).unwrap(), b"race winner");
        assert_eq!(fs::read(&stage.0).unwrap(), b"complete stage");
        let _ = fs::remove_file(target);
    }

    #[test]
    fn cancellation_at_publication_keeps_target_absent_and_stage_private() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
        let stage = Stage::reserve(&root).unwrap();
        fs::write(&stage.0, b"complete stage").unwrap();
        let target = root.join(format!("export-cancel-{}.mp4", std::process::id()));
        let cancel = CancelToken::default();
        cancel.cancel();
        assert!(matches!(
            publish_stage(&stage, &target, &cancel),
            Err(RenderError::Cancelled)
        ));
        assert!(!target.exists());
        assert_eq!(fs::read(&stage.0).unwrap(), b"complete stage");
    }

    #[test]
    fn job_uses_shared_graph_private_stage_and_low_resource_encoding() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
        let stage = Stage::reserve(&root).unwrap();
        let id = AssetId::new("export-unit").unwrap();
        let mut project = Project::default();
        project.assets.insert(
            id.clone(),
            MediaAsset {
                path: stage.0.file_name().unwrap().into(),
                info: MediaInfo {
                    duration: Frame(3),
                    video: VideoInfo {
                        stream_index: 0,
                        width: 32,
                        height: 32,
                        frame_rate: Rate::new(30, 1).unwrap(),
                        time_base: Rate::new(1, 30).unwrap(),
                        start_pts: 0,
                    },
                    audio: None,
                },
            },
        );
        project.track.clips.push(Clip {
            asset_id: id,
            in_frame: Frame(0),
            out_frame: Frame(3),
        });
        let plan = super::super::compile(&project, &root).unwrap();
        let tools = Toolchain {
            ffmpeg: "ffmpeg.exe".into(),
            ffprobe: "ffprobe.exe".into(),
        };
        let output = root.join("private & spaces.stage");
        let job = export_job(&plan, &tools, &output);
        let pair =
            |key: &str, value: &str| job.args.windows(2).any(|p| p[0] == key && p[1] == value);
        for (key, value) in [
            ("-filter_complex_threads", "1"),
            ("-threads", "2"),
            ("-c:v", "libx264"),
            ("-pix_fmt", "yuv420p"),
            ("-c:a", "aac"),
            ("-ar", "48000"),
            ("-ac", "2"),
            ("-frames:v", "3"),
            ("-progress", "pipe:1"),
            ("-f", "mp4"),
            ("-map", "[vout]"),
            ("-map", "[aout]"),
        ] {
            assert!(pair(key, value), "missing {key} {value}");
        }
        assert!(pair("-filter_complex", &plan.filtergraph()));
        assert_eq!(job.args.last().unwrap(), output.as_os_str());
        assert_eq!(job.args.iter().filter(|a| *a == "-y").count(), 1);
        assert_eq!(
            job.args
                .iter()
                .position(|a| a == "-i")
                .map(|i| &job.args[i + 1]),
            Some(&plan.inputs[0].as_os_str().to_owned())
        );
    }

    #[test]
    fn stderr_is_bounded_but_fully_drained() {
        let mut input = io::Cursor::new(vec![b'x'; STDERR_LIMIT * 3]);
        assert_eq!(drain_stderr(&mut input).unwrap().len(), STDERR_LIMIT);
        assert_eq!(input.position(), (STDERR_LIMIT * 3) as u64);
    }

    #[test]
    fn progress_reader_handles_oversized_lines_and_monotonic_events() {
        let mut bytes = vec![b'x'; 8192];
        bytes.extend_from_slice(b"\nframe=3\nframe=2\nframe=6\n");
        let (tx, rx) = mpsc::channel();
        drain_progress(io::Cursor::new(bytes), 12, CancelToken::default(), tx).unwrap();
        assert_eq!(
            rx.into_iter().collect::<Vec<_>>(),
            [ExportEvent::Progress(0.25), ExportEvent::Progress(0.5)]
        );
    }
}
