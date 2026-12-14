use super::AnalysisError;
use crate::media::{CancelToken, JobSpec, MediaError, STDERR_LIMIT};
use std::{
    io::{self, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
pub(super) struct StreamLimits {
    pub stdout_bytes: u64,
    pub deadline: Duration,
}
struct Reap(Child);
impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Limited {
    reader: Box<dyn Read + Send>,
    left: u64,
}
impl Read for Limited {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        let cap = b
            .len()
            .min(self.left.saturating_add(1).min(usize::MAX as u64) as usize);
        let n = self.reader.read(&mut b[..cap])?;
        if n as u64 > self.left {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "analysis stdout limit",
            ));
        }
        self.left -= n as u64;
        Ok(n)
    }
}
fn drain(mut reader: impl Read) -> io::Result<Vec<u8>> {
    let mut b = [0; 8192];
    let mut out = Vec::new();
    loop {
        let n = reader.read(&mut b)?;
        if n == 0 {
            return Ok(out);
        }
        let n = n.min(STDERR_LIMIT.saturating_sub(out.len()));
        out.extend_from_slice(&b[..n]);
    }
}
/// Trusted direct tools only: descendants inheriting pipes are not a sandbox boundary.
pub(super) fn run_reducer<T: Send + 'static>(
    job: &JobSpec,
    cancel: &CancelToken,
    limits: StreamLimits,
    reduce: impl FnOnce(Box<dyn Read + Send>, CancelToken) -> Result<T, AnalysisError> + Send + 'static,
) -> Result<T, AnalysisError> {
    if cancel.is_cancelled() {
        return Err(AnalysisError::Cancelled);
    }
    if job
        .executable
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("bat") || x.eq_ignore_ascii_case("cmd"))
    {
        return Err(AnalysisError::Invalid(
            "batch executables are forbidden".into(),
        ));
    }
    let mut cmd = Command::new(&job.executable);
    cmd.args(&job.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let started = Instant::now();
    let mut child = Reap(cmd.spawn().map_err(|source| MediaError::Spawn {
        executable: job.executable.clone(),
        source,
    })?);
    let stdout = child.0.stdout.take().unwrap();
    let stderr = child.0.stderr.take().unwrap();
    let err = thread::Builder::new()
        .name("waveform-stderr".into())
        .spawn(move || drain(stderr))?;
    let local = cancel.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let out = match thread::Builder::new()
        .name("waveform-stdout".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                reduce(
                    Box::new(Limited {
                        reader: Box::new(stdout),
                        left: limits.stdout_bytes,
                    }),
                    local,
                )
            }))
            .unwrap_or_else(|_| Err(AnalysisError::Invalid("PCM reducer panicked".into())));
            let _ = tx.send(result);
        }) {
        Ok(h) => h,
        Err(e) => {
            let _ = child.0.kill();
            let _ = child.0.wait();
            let _ = err.join();
            return Err(e.into());
        }
    };
    let mut result = None;
    let mut status = None;
    let failure = loop {
        if cancel.is_cancelled() {
            break Some(AnalysisError::Cancelled);
        }
        if started.elapsed() >= limits.deadline {
            break Some(AnalysisError::TimedOut);
        }
        if result.is_none() {
            match rx.try_recv() {
                Ok(Err(e)) => break Some(e),
                Ok(Ok(v)) => result = Some(v),
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Some(AnalysisError::Invalid("PCM reader disconnected".into()));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if status.is_none() {
            match child.0.try_wait() {
                Ok(s) => status = s,
                Err(e) => break Some(e.into()),
            }
        }
        if status.is_some() && result.is_some() {
            break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    if failure.is_some() {
        let _ = child.0.kill();
    }
    let _ = child.0.wait();
    let _ = out.join();
    let stderr = err
        .join()
        .map_err(|_| AnalysisError::Invalid("stderr reader panicked".into()));
    if let Some(e) = failure {
        return Err(match e {
            AnalysisError::Io(ref x) if x.kind() == io::ErrorKind::FileTooLarge => {
                AnalysisError::Limit("stdout byte limit")
            }
            x => x,
        });
    }
    let stderr = stderr??;
    let status = status.unwrap();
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
        }
        .into());
    }
    Ok(result.unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job(name: &str) -> JobSpec {
        JobSpec {
            executable: std::env::current_exe().unwrap(),
            args: ["--ignored", "--exact", name, "--nocapture"]
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
    fn consume(mut r: Box<dyn Read + Send>, _: CancelToken) -> Result<u64, AnalysisError> {
        let mut n = 0;
        let mut b = [0; 8192];
        loop {
            let k = r.read(&mut b)?;
            if k == 0 {
                return Ok(n);
            }
            n += k as u64;
        }
    }
    #[test]
    fn drains_both_pipes_and_bounds_failure_stderr() {
        let err = run_reducer(
            &job("analysis::process::tests::native_child_failure"),
            &CancelToken::default(),
            StreamLimits {
                stdout_bytes: 1_000_000,
                deadline: Duration::from_secs(5),
            },
            consume,
        )
        .unwrap_err();
        match err {
            AnalysisError::Media(MediaError::ProcessFailed { stderr, status, .. }) => {
                assert_eq!(status.code(), Some(7));
                assert!(stderr.len() <= STDERR_LIMIT);
                assert!(stderr.starts_with("diagnostic:"));
            }
            x => panic!("{x:?}"),
        }
    }
    #[test]
    fn limit_kills_pipe_blocked_child() {
        let start = Instant::now();
        let e = run_reducer(
            &job("analysis::process::tests::native_child_flood"),
            &CancelToken::default(),
            StreamLimits {
                stdout_bytes: 10000,
                deadline: Duration::from_secs(5),
            },
            consume,
        )
        .unwrap_err();
        assert!(matches!(e, AnalysisError::Limit(_)));
        assert!(start.elapsed() < Duration::from_secs(3));
    }
    #[test]
    fn deadline_and_cancellation_kill_hung_child() {
        let start = Instant::now();
        let e = run_reducer(
            &job("analysis::process::tests::native_child_sleep"),
            &CancelToken::default(),
            StreamLimits {
                stdout_bytes: 1000,
                deadline: Duration::from_millis(80),
            },
            consume,
        )
        .unwrap_err();
        assert!(matches!(e, AnalysisError::TimedOut));
        assert!(start.elapsed() < Duration::from_secs(3));
        let c = CancelToken::default();
        let copy = c.clone();
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            copy.cancel();
        });
        let e = run_reducer(
            &job("analysis::process::tests::native_child_sleep"),
            &c,
            StreamLimits {
                stdout_bytes: 1000,
                deadline: Duration::from_secs(5),
            },
            consume,
        )
        .unwrap_err();
        t.join().unwrap();
        assert!(matches!(e, AnalysisError::Cancelled));
    }
    #[test]
    fn precancel_and_batch_never_spawn() {
        let c = CancelToken::default();
        c.cancel();
        let j = JobSpec {
            executable: "not-real.cmd".into(),
            args: vec![],
        };
        assert!(matches!(
            run_reducer(
                &j,
                &c,
                StreamLimits {
                    stdout_bytes: 1,
                    deadline: Duration::from_secs(1)
                },
                consume
            ),
            Err(AnalysisError::Cancelled)
        ));
        assert!(matches!(
            run_reducer(
                &j,
                &CancelToken::default(),
                StreamLimits {
                    stdout_bytes: 1,
                    deadline: Duration::from_secs(1)
                },
                consume
            ),
            Err(AnalysisError::Invalid(_))
        ));
    }
    #[test]
    #[ignore]
    fn native_child_failure() {
        use std::io::Write;
        std::io::stderr().write_all(b"diagnostic:").unwrap();
        std::io::stderr().write_all(&vec![0xff; 200000]).unwrap();
        std::io::stdout().write_all(&vec![b'y'; 200000]).unwrap();
        std::process::exit(7);
    }
    #[test]
    #[ignore]
    fn native_child_flood() {
        use std::io::Write;
        loop {
            if std::io::stdout().write_all(&[0; 8192]).is_err() {
                return;
            }
        }
    }
    #[test]
    #[ignore]
    fn native_child_sleep() {
        thread::sleep(Duration::from_secs(30));
    }
}
