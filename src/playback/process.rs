//! Direct, streaming process boundary. Instances live only on playback workers.
use std::{
    ffi::OsString,
    io::{self, Read},
    path::Path,
    process::{Child, ChildStdout, Command, ExitStatus, Stdio},
    thread::{self, JoinHandle},
};

const STDERR_LIMIT: usize = 16 * 1024;

pub fn drain_stderr(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut kept = Vec::with_capacity(STDERR_LIMIT);
    let mut buffer = [0u8; 8192];
    loop {
        let count = match pipe.read(&mut buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if count == 0 {
            return Ok(kept);
        }
        let n = count.min(STDERR_LIMIT - kept.len());
        kept.extend_from_slice(&buffer[..n]);
    }
}

pub struct Decoder {
    child: Child,
    stderr: Option<JoinHandle<io::Result<Vec<u8>>>>,
}

/// Never uses a shell. Windows batch files are explicitly excluded.
pub fn spawn(executable: &Path, args: &[OsString]) -> Result<(Decoder, ChildStdout), String> {
    if executable
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
    {
        return Err("batch executables are not supported for playback".into());
    }
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW, not a shell
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("playback spawn {}: {e}", executable.display()))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("playback decoder stdout missing".into());
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("playback decoder stderr missing".into());
    };
    let reader = match thread::Builder::new()
        .name("playback-stderr".into())
        .spawn(move || drain_stderr(stderr))
    {
        Ok(reader) => reader,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("playback stderr reader spawn: {e}"));
        }
    };
    Ok((
        Decoder {
            child,
            stderr: Some(reader),
        },
        stdout,
    ))
}

impl Decoder {
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>, String> {
        self.child
            .try_wait()
            .map_err(|e| format!("playback decoder wait: {e}"))
    }
    pub fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    pub fn finish(mut self) -> Result<(), String> {
        let status = self
            .child
            .wait()
            .map_err(|e| format!("playback decoder wait: {e}"))?;
        let stderr = self
            .stderr
            .take()
            .unwrap()
            .join()
            .map_err(|_| "playback stderr reader panicked".to_string())?
            .map_err(|e| format!("playback stderr: {e}"))?;
        if !status.success() {
            return Err(format!(
                "playback decoder {status}: {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        Ok(())
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.terminate();
        if let Some(reader) = self.stderr.take() {
            let _ = reader.join();
        }
    }
}
