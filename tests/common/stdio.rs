use crate::line_transport::LineTransport;
use crate::mcp_client::{PingError, Session};
use crate::process::{capture, Reap};
use std::io::{self, BufReader};
use std::process::{ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// One newline-delimited session over borrowed child pipes.
pub type StdioSession<'a> =
    Session<LineTransport<BufReader<&'a mut ChildStdout>, &'a mut ChildStdin>>;

/// Exit status and bounded stderr from a finished peer. Stdout is protocol only.
pub struct Output {
    pub status: ExitStatus,
    pub stderr: Vec<u8>,
}

enum Done {
    Session(Result<(), PingError>),
    Stderr(io::Result<Vec<u8>>),
    Aborted,
}

// Wake the supervisor on unwind even if the other pipe is still open.
// The scoped thread propagates the panic after the child has been reaped.
struct Announce(mpsc::Sender<Done>);

impl Drop for Announce {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = self.0.send(Done::Aborted);
        }
    }
}

/// Run a trusted callback against a synthetic peer over stdin/stdout.
///
/// Stdout is reserved for framed MCP traffic. Stderr is captured concurrently
/// and bounded to `process::LIMIT` bytes. One deadline covers spawn, callback,
/// stderr capture and exit. Direct children must not pass pipes to descendants.
pub fn run<F>(command: &mut Command, timeout: Duration, callback: F) -> io::Result<Output>
where
    F: Send + for<'a> FnOnce(&mut StdioSession<'a>) -> Result<(), PingError>,
{
    let start = Instant::now();
    let remaining = || {
        timeout
            .checked_sub(start.elapsed())
            .filter(|budget| !budget.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "child timed out"))
    };
    thread::scope(|scope| {
        // Drop inside the scope so any return, timeout or panic kills and reaps
        // the child before joining a possibly blocked session or stderr reader.
        let mut child = Reap(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        );
        let mut stdin = child.0.stdin.take().expect("piped stdin");
        let mut stdout = child.0.stdout.take().expect("piped stdout");
        let stderr = child.0.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();
        let session_tx = tx.clone();
        scope.spawn(move || {
            let done = Announce(session_tx);
            let transport = LineTransport::new(BufReader::new(&mut stdout), &mut stdin);
            let result = callback(&mut Session::new(transport));
            drop(stdin);
            drop(stdout);
            let _ = done.0.send(Done::Session(result));
        });
        scope.spawn(move || {
            let done = Announce(tx);
            let result = capture(stderr, "stderr limit exceeded");
            let _ = done.0.send(Done::Stderr(result));
        });

        let mut stderr = Vec::new();
        for _ in 0..2 {
            let event = rx.recv_timeout(remaining()?).map_err(|e| match e {
                RecvTimeoutError::Timeout => io::Error::from(io::ErrorKind::TimedOut),
                RecvTimeoutError::Disconnected => io::Error::other("pipe worker failed"),
            })?;
            match event {
                Done::Session(result) => result.map_err(io::Error::other)?,
                Done::Stderr(result) => stderr = result?,
                Done::Aborted => return Err(io::Error::other("pipe worker panicked")),
            }
        }
        // Closing both pipes does not guarantee the process exited.
        loop {
            let budget = remaining()?;
            if let Some(status) = child.0.try_wait()? {
                return Ok(Output { status, stderr });
            }
            thread::sleep(budget.min(Duration::from_millis(5)));
        }
    })
}
