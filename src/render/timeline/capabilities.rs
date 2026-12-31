//! Asynchronous, bounded initialization checks for explicitly selected hardware encoders.
use super::{EncodingBackend, ExportQuality, ExportSettings, VideoCodec};
use crate::{
    media::{CancelToken, JobSpec, Toolchain},
    render::RenderError,
};
use std::{
    collections::HashSet,
    io::{self, Read},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

const CHILD_DEADLINE: Duration = Duration::from_secs(3);
// 128x128 is below NVENC's minimum for the shared p5/hq settings on some GPUs.
const PROBE_GEOMETRY: &str = "320x240";
const STDOUT_LIMIT: usize = 64 * 1024;
const STDERR_LIMIT: usize = 16 * 1024;
const PAIRS: [(VideoCodec, EncodingBackend); 6] = [
    (VideoCodec::H264, EncodingBackend::Nvenc),
    (VideoCodec::Hevc, EncodingBackend::Nvenc),
    (VideoCodec::H264, EncodingBackend::Qsv),
    (VideoCodec::H264, EncodingBackend::Amf),
    (VideoCodec::Hevc, EncodingBackend::Qsv),
    (VideoCodec::Hevc, EncodingBackend::Amf),
];

/// A successful tiny initialization is not a guarantee for every export profile
/// or future driver/session state. The selected export remains authoritative.
#[derive(Clone, Debug)]
pub enum EncoderProbeEvent {
    Checked {
        codec: VideoCodec,
        backend: EncodingBackend,
        available: bool,
        detail: String,
    },
    Finished,
}

/// Dropping a handle requests cancellation without blocking its caller. The
/// worker kills and reaps its active direct child before terminating.
pub struct EncoderProbeHandle {
    pub cancel: CancelToken,
    pub events: Receiver<EncoderProbeEvent>,
}
impl Drop for EncoderProbeHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Starts one dedicated worker, independent of Studio's media I/O queue. No
/// executable is discovered, installed, or launched on the calling thread.
/// Each direct native FFmpeg child has a three-second execution deadline.
/// This is not a process-tree sandbox: a replacement executable that leaves
/// descendants holding its pipes can prevent reader joins from completing.
pub fn start_encoder_probe(tools: Toolchain) -> Result<EncoderProbeHandle, RenderError> {
    start_with_runner(tools, SystemProbeRunner)
}

fn start_with_runner(
    tools: Toolchain,
    runner: impl ProbeRunner,
) -> Result<EncoderProbeHandle, RenderError> {
    let cancel = CancelToken::default();
    let worker_cancel = cancel.clone();
    let (sender, events) = mpsc::channel();
    thread::Builder::new()
        .name("encoder-capabilities".into())
        .spawn(move || {
            probe(&tools, &runner, &worker_cancel, &sender);
            let _ = sender.send(EncoderProbeEvent::Finished);
        })?;
    Ok(EncoderProbeHandle { cancel, events })
}

fn settings(codec: VideoCodec, backend: EncodingBackend) -> ExportSettings {
    ExportSettings {
        video_codec: codec,
        backend,
        quality: ExportQuality::High,
        ..Default::default()
    }
}
fn encoder_name(codec: VideoCodec, backend: EncodingBackend) -> &'static str {
    settings(codec, backend).encoder_name()
}

// A cold executable scan or a busy driver can outlast one attempt. Only
// retry the same native job, once, after the direct child has been reaped.
fn check_job(
    runner: &impl ProbeRunner,
    job: &JobSpec,
    cancel: &CancelToken,
) -> Result<ProbeOutput, ProbeFailure> {
    let result = runner.run(job, cancel, CHILD_DEADLINE);
    let transient = match &result {
        Err(ProbeFailure::TimedOut(_)) => true,
        Ok(output) if !output.success => {
            let message = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
            [
                "busy",
                "temporarily unavailable",
                "out of memory",
                "cannot allocate memory",
                "timed out",
            ]
            .iter()
            .any(|reason| message.contains(reason))
        }
        _ => false,
    };
    if !transient || cancel.is_cancelled() {
        return result;
    }
    thread::sleep(Duration::from_millis(80));
    if cancel.is_cancelled() {
        return Err(ProbeFailure::Cancelled);
    }
    runner.run(job, cancel, CHILD_DEADLINE)
}

fn probe(
    tools: &Toolchain,
    runner: &impl ProbeRunner,
    cancel: &CancelToken,
    sender: &Sender<EncoderProbeEvent>,
) {
    if cancel.is_cancelled() {
        return;
    }
    let listing = check_job(
        runner,
        &JobSpec {
            executable: tools.ffmpeg.clone(),
            args: ["-hide_banner", "-nostdin", "-encoders"]
                .into_iter()
                .map(Into::into)
                .collect(),
        },
        cancel,
    );
    let names = match listing {
        Ok(output) if output.success => Ok(listed_encoders(&output.stdout)),
        Ok(output) => Err(format!(
            "encoder listing failed: {}",
            diagnostic(&output.stderr)
        )),
        Err(ProbeFailure::Cancelled) => return,
        Err(error) => Err(format!("encoder listing failed: {}", error.detail())),
    };
    for (codec, backend) in PAIRS {
        if cancel.is_cancelled() {
            return;
        }
        let name = encoder_name(codec, backend);
        let (available, detail) = match &names {
            Err(reason) => (false, format!("{name}: {reason}")),
            Ok(names) if !names.contains(name) => {
                (false, format!("{name}: not listed by selected FFmpeg"))
            }
            Ok(_) => {
                let result = runtime_job(tools, codec, backend)
                    .map_err(|e| ProbeFailure::Other(e.to_string()))
                    .and_then(|job| check_job(runner, &job, cancel));
                match result {
                    Ok(output) if output.success => (
                        true,
                        format!(
                            "{name}: initialized at {PROBE_GEOMETRY}/30, High 18; other profiles may fail"
                        ),
                    ),
                    Ok(output) => (
                        false,
                        format!(
                            "{name}: initialization failed: {}",
                            diagnostic(&output.stderr)
                        ),
                    ),
                    Err(ProbeFailure::Cancelled) => return,
                    Err(error) => (false, format!("{name}: {}", error.detail())),
                }
            }
        };
        if cancel.is_cancelled()
            || sender
                .send(EncoderProbeEvent::Checked {
                    codec,
                    backend,
                    available,
                    detail,
                })
                .is_err()
        {
            return;
        }
    }
}

fn runtime_job(
    tools: &Toolchain,
    codec: VideoCodec,
    backend: EncodingBackend,
) -> Result<JobSpec, RenderError> {
    let input = format!("color=c=black:s={PROBE_GEOMETRY}:r=30");
    let mut args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        input.as_str(),
        "-frames:v",
        "1",
        "-an",
    ]
    .into_iter()
    .map(Into::into)
    .collect::<Vec<_>>();
    // Keep the actual quality/rate-control/pixel-format contract identical to
    // export. No hand-maintained substitute flags and no software retry.
    args.extend(settings(codec, backend).video_args()?);
    args.extend(["-f".into(), "null".into(), "-".into()]);
    Ok(JobSpec {
        executable: tools.ffmpeg.clone(),
        args,
    })
}

fn listed_encoders(listing: &[u8]) -> HashSet<String> {
    String::from_utf8_lossy(listing)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let name = fields.next()?;
            (flags.len() == 6
                && flags.starts_with('V')
                && flags.bytes().all(|b| b == b'.' || b.is_ascii_uppercase())
                && name != "=")
                .then(|| name.to_owned())
        })
        .collect()
}

fn diagnostic(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        "no diagnostic from selected FFmpeg".into()
    } else {
        compact.chars().take(360).collect()
    }
}

#[derive(Debug)]
struct ProbeOutput {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    success: bool,
}
#[derive(Debug)]
enum ProbeFailure {
    Cancelled,
    TimedOut(Vec<u8>),
    Other(String),
}
impl ProbeFailure {
    fn detail(&self) -> String {
        match self {
            Self::Cancelled => "cancelled".into(),
            Self::TimedOut(stderr) => format!("timed out (3 second limit): {}", diagnostic(stderr)),
            Self::Other(reason) => reason.chars().take(480).collect(),
        }
    }
}
trait ProbeRunner: Send + 'static {
    fn run(
        &self,
        job: &JobSpec,
        cancel: &CancelToken,
        deadline: Duration,
    ) -> Result<ProbeOutput, ProbeFailure>;
}
struct SystemProbeRunner;
impl ProbeRunner for SystemProbeRunner {
    fn run(
        &self,
        job: &JobSpec,
        cancel: &CancelToken,
        deadline: Duration,
    ) -> Result<ProbeOutput, ProbeFailure> {
        run_child(job, cancel, deadline, |_| {}, |_| {})
    }
}

fn drain_bounded(mut pipe: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            return Ok(kept);
        }
        let keep = count.min(limit.saturating_sub(kept.len()));
        kept.extend_from_slice(&buffer[..keep]);
    }
}
fn join_reader(reader: thread::JoinHandle<io::Result<Vec<u8>>>) -> Result<Vec<u8>, ProbeFailure> {
    reader
        .join()
        .map_err(|_| ProbeFailure::Other("probe pipe reader panicked".into()))?
        .map_err(|e| ProbeFailure::Other(format!("probe pipe read failed: {e}")))
}

// All paths, including reader-thread admission errors and unwinding, reap the
// direct native FFmpeg child. Shell/batch wrappers are deliberately forbidden;
// arbitrary programs that spawn descendants inheriting pipes are not supported.
// Reader joins wait for EOF after reaping and are not separately deadline-bound.
struct OwnedChild {
    child: Child,
    reaped: bool,
}
impl OwnedChild {
    fn reap(&mut self, kill: bool) -> io::Result<ExitStatus> {
        if kill {
            let _ = self.child.kill();
        }
        let result = self.child.wait();
        self.reaped = result.is_ok();
        result
    }
}
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.reap(true);
        }
    }
}

fn run_child(
    job: &JobSpec,
    cancel: &CancelToken,
    deadline: Duration,
    spawned: impl FnOnce(u32),
    reaped: impl FnOnce(u32),
) -> Result<ProbeOutput, ProbeFailure> {
    if cancel.is_cancelled() {
        return Err(ProbeFailure::Cancelled);
    }
    if job
        .executable
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        return Err(ProbeFailure::Other(
            "batch executables are not supported".into(),
        ));
    }
    let started = Instant::now();
    let mut command = Command::new(&job.executable);
    command
        .args(&job.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000008); // CREATE_NO_WINDOW | DETACHED_PROCESS.
    }
    let child = command
        .spawn()
        .map_err(|e| ProbeFailure::Other(format!("could not start selected FFmpeg: {e}")))?;
    let mut owned = OwnedChild {
        child,
        reaped: false,
    };
    let pid = owned.child.id();
    spawned(pid);
    let stdout = owned.child.stdout.take().expect("piped stdout");
    let stderr = owned.child.stderr.take().expect("piped stderr");
    let out_reader = thread::Builder::new()
        .name("encoder-probe-stdout".into())
        .spawn(move || drain_bounded(stdout, STDOUT_LIMIT))
        .map_err(|e| ProbeFailure::Other(format!("could not start probe reader: {e}")))?;
    let err_reader = match thread::Builder::new()
        .name("encoder-probe-stderr".into())
        .spawn(move || drain_bounded(stderr, STDERR_LIMIT))
    {
        Ok(reader) => reader,
        Err(error) => {
            let _ = owned.reap(true);
            let _ = join_reader(out_reader);
            return Err(ProbeFailure::Other(format!(
                "could not start probe reader: {error}"
            )));
        }
    };
    let mut failure = None;
    loop {
        if cancel.is_cancelled() {
            failure = Some(ProbeFailure::Cancelled);
            break;
        }
        match owned.child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() >= deadline => {
                failure = Some(ProbeFailure::TimedOut(Vec::new()));
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                failure = Some(ProbeFailure::Other(format!(
                    "could not poll probe: {error}"
                )));
                break;
            }
        }
    }
    let status = owned.reap(failure.is_some());
    if status.is_ok() {
        reaped(pid);
    }
    let stdout = join_reader(out_reader);
    let stderr = join_reader(err_reader);
    match failure {
        Some(ProbeFailure::TimedOut(_)) => {
            return Err(ProbeFailure::TimedOut(stderr.unwrap_or_default()));
        }
        Some(error) => return Err(error),
        None => {}
    }
    let status = status.map_err(|e| ProbeFailure::Other(format!("could not reap probe: {e}")))?;
    Ok(ProbeOutput {
        stdout: stdout?,
        stderr: stderr?,
        success: status.success(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    fn tools() -> Toolchain {
        Toolchain {
            ffmpeg: "selected ffmpeg.exe".into(),
            ffprobe: "unused ffprobe.exe".into(),
        }
    }
    fn output(stdout: &[u8], stderr: &[u8], success: bool) -> ProbeOutput {
        ProbeOutput {
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
            success,
        }
    }
    #[derive(Clone)]
    struct Scripted {
        jobs: Arc<Mutex<Vec<JobSpec>>>,
        outcomes: Arc<Mutex<VecDeque<Result<ProbeOutput, ProbeFailure>>>>,
    }
    impl Scripted {
        fn new(outcomes: Vec<Result<ProbeOutput, ProbeFailure>>) -> Self {
            Self {
                jobs: Arc::default(),
                outcomes: Arc::new(Mutex::new(outcomes.into())),
            }
        }
    }
    impl ProbeRunner for Scripted {
        fn run(
            &self,
            job: &JobSpec,
            _: &CancelToken,
            deadline: Duration,
        ) -> Result<ProbeOutput, ProbeFailure> {
            assert_eq!(deadline, Duration::from_secs(3));
            self.jobs.lock().unwrap().push(job.clone());
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected process")
        }
    }
    fn checked(handle: &EncoderProbeHandle) -> Vec<(VideoCodec, EncodingBackend, bool, String)> {
        let mut results = Vec::new();
        while let EncoderProbeEvent::Checked {
            codec,
            backend,
            available,
            detail,
        } = handle.events.recv_timeout(Duration::from_secs(5)).unwrap()
        {
            results.push((codec, backend, available, detail));
        }
        results
    }
    #[test]
    fn encoder_listing_uses_exact_video_name_tokens() {
        let names = listed_encoders(b"Encoders:\n V..... = Video\n V....D h264_nvenc NVIDIA\n V....D hevc_qsv Intel\n A..... h264_amf wrong type\n V....D h264_amf_extra not h264_amf\n h264_qsv not a row\n V....D libx264rgb description mentioning hevc_amf\n");
        assert!(names.contains("h264_nvenc"));
        assert!(names.contains("hevc_qsv"));
        for absent in ["h264_amf", "h264_qsv", "hevc_amf", "libx264", "="] {
            assert!(!names.contains(absent), "{absent}");
        }
    }
    #[test]
    fn missing_names_never_initialize_or_fall_back() {
        let runner = Scripted::new(vec![Ok(output(
            b" V....D h264_nvenc_extra wrong\n",
            b"",
            true,
        ))]);
        let handle = start_with_runner(tools(), runner.clone()).unwrap();
        let results = checked(&handle);
        assert_eq!(results.len(), 6);
        assert!(results.iter().all(|r| !r.2 && r.3.contains("not listed")));
        let jobs = runner.jobs.lock().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].executable, tools().ffmpeg);
    }
    #[test]
    fn listing_failure_is_not_treated_as_successful_empty_listing() {
        for outcome in [
            Ok(output(
                b" V....D h264_nvenc NVIDIA",
                b"listing denied",
                false,
            )),
            Err(ProbeFailure::TimedOut(Vec::new())),
            Err(ProbeFailure::Other("missing executable".into())),
        ] {
            let mut attempts = Vec::new();
            if matches!(outcome, Err(ProbeFailure::TimedOut(_))) {
                attempts.push(Err(ProbeFailure::TimedOut(Vec::new())));
            }
            attempts.push(outcome);
            let expected_count = attempts.len();
            let runner = Scripted::new(attempts);
            let results = checked(&start_with_runner(tools(), runner.clone()).unwrap());
            assert_eq!(results.len(), 6);
            assert!(
                results
                    .iter()
                    .all(|r| !r.2 && r.3.contains("listing") && !r.3.contains("not listed"))
            );
            assert_eq!(runner.jobs.lock().unwrap().len(), expected_count);
        }
    }
    #[test]
    fn cold_listing_and_temporarily_busy_runtime_retry_the_exact_job_once() {
        let runner = Scripted::new(vec![
            Err(ProbeFailure::TimedOut(Vec::new())),
            Ok(output(b" V....D h264_nvenc NVIDIA", b"", true)),
            Ok(output(
                b"",
                b"OpenEncodeSessionEx failed: out of memory (10)",
                false,
            )),
            Ok(output(b"", b"", true)),
        ]);
        let results = checked(&start_with_runner(tools(), runner.clone()).unwrap());
        assert!(results[0].2);
        assert!(results[1..].iter().all(|r| !r.2));
        let jobs = runner.jobs.lock().unwrap();
        assert_eq!(jobs.len(), 4);
        assert_eq!(jobs[0].args, jobs[1].args);
        assert_eq!(jobs[2].args, jobs[3].args);
        assert!(jobs[2].args.iter().any(|a| a == "h264_nvenc"));
    }
    #[test]
    fn persistent_session_failure_is_bounded_and_never_enables_gpu() {
        let runner = Scripted::new(vec![
            Ok(output(b" V....D h264_nvenc NVIDIA", b"", true)),
            Ok(output(b"", b"Device Busy", false)),
            Ok(output(b"", b"Device Busy", false)),
        ]);
        let results = checked(&start_with_runner(tools(), runner.clone()).unwrap());
        assert!(results.iter().all(|r| !r.2));
        assert!(results[0].3.contains("Device Busy"));
        assert_eq!(runner.jobs.lock().unwrap().len(), 3);
    }
    #[test]
    fn initialization_is_independent_per_codec_and_uses_shared_high_settings() {
        let mut listing = Vec::new();
        for (codec, backend) in PAIRS {
            listing.extend_from_slice(
                format!(" V....D {} encoder\n", encoder_name(codec, backend)).as_bytes(),
            );
        }
        let mut outcomes = vec![Ok(output(&listing, b"", true))];
        outcomes.extend((0..6).map(|i| {
            Ok(output(
                b"",
                if i == 1 {
                    b"driver initialization failed"
                } else {
                    b""
                },
                i != 1,
            ))
        }));
        let runner = Scripted::new(outcomes);
        let results = checked(&start_with_runner(tools(), runner.clone()).unwrap());
        assert_eq!(results.len(), 6);
        assert!(results[0].2);
        assert!(!results[1].2);
        assert!(
            results[1].3.contains("hevc_nvenc")
                && results[1].3.contains("driver initialization failed")
        );
        assert!(results[4].2 && results[5].2);
        let jobs = runner.jobs.lock().unwrap();
        assert_eq!(jobs.len(), 7);
        for (job, (codec, backend)) in jobs[1..].iter().zip(PAIRS) {
            assert_eq!(job.executable, tools().ffmpeg);
            let args: Vec<_> = job
                .args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert!(args.windows(2).any(|a| a == ["-frames:v", "1"]));
            assert!(
                args.windows(2)
                    .any(|args| args == ["-i", "color=c=black:s=320x240:r=30"])
            );
            assert_eq!(&args[args.len() - 3..], ["-f", "null", "-"]);
            assert!(args.iter().any(|a| a == "-an"));
            assert!(args.iter().any(|a| a == encoder_name(codec, backend)));
            assert!(args.iter().any(|a| a == "18"));
            assert!(!args.iter().any(|a| a.contains("libx264") || a == "-crf"));
        }
    }
    #[test]
    fn each_listed_pair_failure_stays_independent_without_fallback() {
        let listing = PAIRS
            .iter()
            .map(|&(codec, backend)| format!(" V....D {} encoder\n", encoder_name(codec, backend)))
            .collect::<String>();
        for failed in 0..PAIRS.len() {
            let mut outcomes = vec![Ok(output(listing.as_bytes(), b"", true))];
            outcomes.extend(
                (0..PAIRS.len())
                    .map(|index| Ok(output(b"", b"pair initialization denied", index != failed))),
            );
            let runner = Scripted::new(outcomes);
            let results = checked(&start_with_runner(tools(), runner.clone()).unwrap());
            assert_eq!(results.len(), PAIRS.len());
            for (index, result) in results.iter().enumerate() {
                assert_eq!((result.0, result.1), PAIRS[index]);
                assert_eq!(result.2, index != failed);
                if index == failed {
                    assert!(
                        result
                            .3
                            .contains("initialization failed: pair initialization denied")
                    );
                } else {
                    assert!(
                        result.3.contains("initialized at 320x240/30, High 18"),
                        "{}",
                        result.3
                    );
                }
            }
            let jobs = runner.jobs.lock().unwrap();
            assert_eq!(jobs.len(), 7, "listing plus exactly one attempt per pair");
            for (job, &(codec, backend)) in jobs[1..].iter().zip(&PAIRS) {
                let args: Vec<_> = job.args.iter().map(|arg| arg.to_string_lossy()).collect();
                assert!(
                    args.windows(2)
                        .any(|args| args == ["-i", "color=c=black:s=320x240:r=30"])
                );
                assert!(
                    args.windows(2)
                        .any(|args| args == ["-c:v", encoder_name(codec, backend)])
                );
                assert!(
                    !args
                        .iter()
                        .any(|arg| arg.contains("libx264") || arg.contains("libx265"))
                );
            }
        }
    }
    struct Gated {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        stopped: std::sync::mpsc::Sender<()>,
    }
    impl ProbeRunner for Gated {
        fn run(
            &self,
            _: &JobSpec,
            cancel: &CancelToken,
            _: Duration,
        ) -> Result<ProbeOutput, ProbeFailure> {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            assert!(cancel.is_cancelled());
            self.stopped.send(()).unwrap();
            Err(ProbeFailure::Cancelled)
        }
    }
    #[test]
    fn admission_returns_before_worker_gate_and_drop_cancels() {
        let (entered, ready) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (stopped, done) = mpsc::channel();
        let handle = start_with_runner(
            tools(),
            Gated {
                entered,
                release: Mutex::new(gate),
                stopped,
            },
        )
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let cancel = handle.cancel.clone();
        assert!(!cancel.is_cancelled());
        drop(handle);
        assert!(cancel.is_cancelled());
        release.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    #[test]
    fn cancellation_emits_finished_without_advertising_remaining_pairs() {
        let (entered, ready) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (stopped, done) = mpsc::channel();
        let handle = start_with_runner(
            tools(),
            Gated {
                entered,
                release: Mutex::new(gate),
                stopped,
            },
        )
        .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        handle.cancel.cancel();
        release.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(checked(&handle).is_empty());
    }
    #[test]
    fn batch_executables_are_rejected_without_invocation() {
        for executable in ["never-run.CmD", "never-run.BAT"] {
            let error = SystemProbeRunner
                .run(
                    &JobSpec {
                        executable: executable.into(),
                        args: vec![],
                    },
                    &CancelToken::default(),
                    Duration::from_secs(3),
                )
                .unwrap_err();
            assert!(matches!(error, ProbeFailure::Other(reason) if reason.contains("batch")));
        }
    }
    #[test]
    fn pipes_are_bounded_and_still_drained_to_eof() {
        struct Counted {
            left: usize,
            read: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl std::io::Read for Counted {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.left.min(buf.len());
                buf[..n].fill(b'x');
                self.left -= n;
                self.read.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                Ok(n)
            }
        }
        let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let bytes = drain_bounded(
            Counted {
                left: 1_000_000,
                read: read.clone(),
            },
            4096,
        )
        .unwrap();
        assert_eq!(bytes.len(), 4096);
        assert_eq!(read.load(std::sync::atomic::Ordering::Relaxed), 1_000_000);
    }

    // Native test-harness children exercise the actual process boundary, not GPU APIs.
    fn child_job(mode: &str) -> JobSpec {
        JobSpec {
            executable: std::env::current_exe().unwrap(),
            args: vec![
                "--exact".into(),
                "render::timeline::capabilities::tests::native_child".into(),
                "--ignored".into(),
                "--nocapture".into(),
                mode.into(),
            ],
        }
    }
    #[test]
    #[ignore = "subprocess helper only"]
    fn native_child() {
        use std::io::Write;
        let args: Vec<_> = std::env::args().collect();
        if args.iter().any(|a| a == "flood") {
            std::io::stdout().write_all(&vec![b'o'; 300_000]).unwrap();
            std::io::stderr().write_all(&vec![b'e'; 300_000]).unwrap();
        } else {
            std::io::stdout().write_all(b"ready\n").unwrap();
            std::io::stdout().flush().unwrap();
            std::thread::sleep(Duration::from_secs(30));
        }
    }
    #[test]
    fn real_child_flood_cannot_deadlock_and_both_pipes_are_bounded() {
        let result = SystemProbeRunner
            .run(
                &child_job("flood"),
                &CancelToken::default(),
                Duration::from_secs(3),
            )
            .unwrap();
        assert!(result.success);
        assert_eq!(result.stdout.len(), STDOUT_LIMIT);
        assert_eq!(result.stderr.len(), STDERR_LIMIT);
    }
    #[test]
    fn real_timeout_kills_and_reaps_child() {
        let (spawned, pid) = mpsc::channel();
        let (reaped, done) = mpsc::channel();
        let error = run_child(
            &child_job("sleep"),
            &CancelToken::default(),
            Duration::from_millis(100),
            |child| {
                spawned.send(child).unwrap();
            },
            |child| {
                reaped.send(child).unwrap();
            },
        )
        .unwrap_err();
        assert!(matches!(error, ProbeFailure::TimedOut(_)));
        assert_eq!(pid.recv().unwrap(), done.recv().unwrap());
    }
    #[test]
    fn real_cancel_kills_and_reaps_child() {
        let cancel = CancelToken::default();
        let token = cancel.clone();
        let (spawned, pid) = mpsc::channel();
        let (reaped, done) = mpsc::channel();
        let task = thread::spawn(move || {
            run_child(
                &child_job("sleep"),
                &token,
                Duration::from_secs(3),
                |child| {
                    spawned.send(child).unwrap();
                },
                |child| {
                    reaped.send(child).unwrap();
                },
            )
        });
        let id = pid.recv_timeout(Duration::from_secs(5)).unwrap();
        cancel.cancel();
        assert!(matches!(task.join().unwrap(), Err(ProbeFailure::Cancelled)));
        assert_eq!(id, done.recv().unwrap());
    }
}
