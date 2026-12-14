use super::MediaError;
use std::{
    ffi::{OsStr, OsString},
    io::{self, Read},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub const STDERR_LIMIT: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct Toolchain {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Toolchain {
    /// Explicit environment overrides take precedence; invalid overrides are errors.
    /// Discovery does not mutate the environment or install any tools.
    pub fn discover() -> Result<Self, MediaError> {
        let executable = std::env::current_exe().ok();
        let local_app_data = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            None
        };
        Self::discover_with_locations(
            std::env::var_os("FFMPEG_PATH").as_deref(),
            std::env::var_os("FFPROBE_PATH").as_deref(),
            std::env::var_os("PATH").as_deref(),
            executable.as_deref(),
            local_app_data.as_deref(),
        )
    }
    /// Deterministic discovery with injected environment values (no global mutation).
    /// This legacy entry point intentionally searches only explicit paths and PATH.
    pub fn discover_with(
        ffmpeg: Option<&OsStr>,
        ffprobe: Option<&OsStr>,
        path: Option<&OsStr>,
    ) -> Result<Self, MediaError> {
        Self::discover_with_locations(ffmpeg, ffprobe, path, None, None)
    }
    /// Search explicit override, tools/ffmpeg/bin at executable ancestors, PATH,
    /// then existing Gyan WinGet installations below the injected LOCALAPPDATA.
    /// Both roots are optional so tests and embedders never depend on global state.
    pub fn discover_with_locations(
        ffmpeg: Option<&OsStr>,
        ffprobe: Option<&OsStr>,
        path: Option<&OsStr>,
        executable: Option<&std::path::Path>,
        local_app_data: Option<&std::path::Path>,
    ) -> Result<Self, MediaError> {
        // Check each explicit override before searching any fallback, including
        // when the other tool is absent. Report the invalid configured path.
        for value in [ffmpeg, ffprobe].into_iter().flatten() {
            let candidate = PathBuf::from(value);
            if !candidate.is_file() {
                return Err(MediaError::ToolUnavailable {
                    tool: candidate.display().to_string(),
                });
            }
        }
        Ok(Self {
            ffmpeg: super::discovery::find_tool(
                "ffmpeg",
                ffmpeg,
                path,
                executable,
                local_app_data,
            )?,
            ffprobe: super::discovery::find_tool(
                "ffprobe",
                ffprobe,
                path,
                executable,
                local_app_data,
            )?,
        })
    }
}
#[derive(Clone, Debug)]
pub struct JobSpec {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
}

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);
impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Debug)]
pub struct ProcessOutput {
    pub stdout: Vec<u8>,
    /// At most STDERR_LIMIT bytes; the pipe is always drained in full.
    pub stderr: Vec<u8>,
}

pub trait ProcessRunner {
    fn run(&self, job: &JobSpec, cancel: &CancelToken) -> Result<ProcessOutput, MediaError>;
}
pub struct SystemRunner;
impl ProcessRunner for SystemRunner {
    fn run(&self, job: &JobSpec, cancel: &CancelToken) -> Result<ProcessOutput, MediaError> {
        run(job, cancel)
    }
}

fn drain(mut pipe: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            return Ok(result);
        }
        let keep = count.min(limit.saturating_sub(result.len()));
        result.extend_from_slice(&buffer[..keep]);
    }
}

fn join_reader(handle: thread::JoinHandle<io::Result<Vec<u8>>>) -> io::Result<Vec<u8>> {
    handle
        .join()
        .map_err(|_| io::Error::other("process pipe reader panicked"))?
}

/// Runs a direct executable, never a shell. Cancellation kills and reaps this child.
/// Intended for FFmpeg/ffprobe (not programs spawning descendants inheriting pipes).
pub fn run(job: &JobSpec, cancel: &CancelToken) -> Result<ProcessOutput, MediaError> {
    if cancel.is_cancelled() {
        return Err(MediaError::Cancelled);
    }
    // Windows implicitly routes batch files through cmd.exe; forbid that boundary.
    if job
        .executable
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
    {
        return Err(MediaError::InvalidInput {
            path: job.executable.clone(),
            reason: "batch executables are not supported".into(),
        });
    }
    let mut command = Command::new(&job.executable);
    command
        .args(&job.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000008); // CREATE_NO_WINDOW | DETACHED_PROCESS, with redirected pipes.
    }
    let mut child = command.spawn().map_err(|source| MediaError::Spawn {
        executable: job.executable.clone(),
        source,
    })?;
    // Both pipes are taken before polling: neither pipe can block the other.
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let out_reader = thread::spawn(move || drain(stdout, usize::MAX));
    let err_reader = thread::spawn(move || drain(stderr, STDERR_LIMIT));
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = join_reader(out_reader);
            let _ = join_reader(err_reader);
            return Err(MediaError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_reader(out_reader);
                let _ = join_reader(err_reader);
                return Err(MediaError::Io(error));
            }
        }
    };
    let stdout = join_reader(out_reader);
    let stderr = join_reader(err_reader);
    let stderr = stderr?;
    if !status.success() {
        let mut diagnostic = String::from_utf8_lossy(&stderr).into_owned();
        let mut end = diagnostic.len().min(STDERR_LIMIT);
        while !diagnostic.is_char_boundary(end) {
            end -= 1;
        }
        diagnostic.truncate(end);
        return Err(MediaError::ProcessFailed {
            executable: job.executable.clone(),
            status,
            stderr: diagnostic,
        });
    }
    Ok(ProcessOutput {
        stdout: stdout?,
        stderr,
    })
}
