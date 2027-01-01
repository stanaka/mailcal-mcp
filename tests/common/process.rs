use crate::environment::Environment;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub const LIMIT: usize = 256 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(5);

pub fn binary(args: &[&str]) -> io::Result<Output> {
    let env = Environment::new()?;
    let mut command = env.command(Path::new(env!("CARGO_BIN_EXE_mailcal-mcp")));
    run(command.args(args), TIMEOUT)
}

pub(super) struct Reap(pub(super) Child);

impl Drop for Reap {
    fn drop(&mut self) {
        // Both calls are harmless if try_wait already collected the status.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn capture(pipe: impl Read, overflow: &'static str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidData, overflow));
    }
    Ok(bytes)
}

/// Only run direct children that do not pass their pipes to descendants.
pub fn run(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let start = Instant::now();
    let remaining = || {
        timeout
            .checked_sub(start.elapsed())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "child timed out"))
    };
    thread::scope(|scope| {
        // Drop inside the scope so failure kills the child before joining readers.
        let mut child = Reap(
            command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        );
        let stdout = child.0.stdout.take().unwrap();
        let stderr = child.0.stderr.take().unwrap();
        let (out, results) = mpsc::channel();
        let err = out.clone();
        scope.spawn(move || {
            let _ = out.send((0, capture(stdout, "stdout limit exceeded")));
        });
        scope.spawn(move || {
            let _ = err.send((1, capture(stderr, "stderr limit exceeded")));
        });

        let mut streams = [Vec::new(), Vec::new()];
        for _ in 0..2 {
            let (index, result) = results.recv_timeout(remaining()?).map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => {
                    io::Error::new(io::ErrorKind::TimedOut, "child timed out")
                }
                mpsc::RecvTimeoutError::Disconnected => io::Error::other("pipe reader failed"),
            })?;
            streams[index] = result?;
        }
        // EOF does not imply exit.
        let status = loop {
            let budget = remaining()?;
            if let Some(status) = child.0.try_wait()? {
                break status;
            }
            thread::sleep(budget.min(Duration::from_millis(5)));
        };
        let [stdout, stderr] = streams;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}
