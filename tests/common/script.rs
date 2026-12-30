use crate::listener::LoopbackListener;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub const MAX_STEPS: usize = 128;
pub const MAX_BYTES: usize = 1024 * 1024;

/// Sanitized failures. No payload or underlying error text is retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptError {
    Limit,
    Mismatch,
    Eof,
    Timeout,
    Io,
}

impl From<io::Error> for ScriptError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::UnexpectedEof => Self::Eof,
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Self::Timeout,
            _ => Self::Io,
        }
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "script limit exceeded",
            Self::Mismatch => "script mismatch",
            Self::Eof => "script missing data",
            Self::Timeout => "script timed out",
            Self::Io => "script io failure",
        })
    }
}

impl std::error::Error for ScriptError {}

/// Borrowed script steps. Deliberately not `Debug` so payloads cannot leak.
#[derive(Clone, Copy)]
pub enum Step<'a> {
    Expect(&'a [u8]),
    Send(&'a [u8]),
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "deadline elapsed"));
    }
    Ok(left)
}

fn budget(timeout: Duration) -> io::Result<(Instant, Duration)> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "timeout out of range"))?;
    Ok((deadline, remaining(deadline)?))
}

/// Owns one TCP stream under a single monotonic deadline. Drops close it.
pub struct DeadlineStream {
    stream: TcpStream,
    deadline: Instant,
}

impl DeadlineStream {
    fn new(stream: TcpStream, deadline: Instant) -> io::Result<Self> {
        let stream = Self { stream, deadline };
        stream.arm()?;
        Ok(stream)
    }

    /// Accept through `LoopbackListener`; time spent accepting counts.
    pub fn accept(listener: &LoopbackListener, timeout: Duration) -> io::Result<Self> {
        let (deadline, left) = budget(timeout)?;
        Self::new(listener.accept(left)?, deadline)
    }

    pub fn connect(listener: &LoopbackListener, timeout: Duration) -> io::Result<Self> {
        let (deadline, left) = budget(timeout)?;
        Self::new(
            TcpStream::connect_timeout(&listener.ready_addr(), left)?,
            deadline,
        )
    }

    fn arm(&self) -> io::Result<()> {
        let left = remaining(self.deadline)?;
        self.stream.set_read_timeout(Some(left))?;
        self.stream.set_write_timeout(Some(left))
    }
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.arm()?;
        self.stream.read(buf)
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.arm()?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.arm()?;
        self.stream.flush()
    }
}

/// Run borrowed steps over any `Read + Write`, including future TLS streams.
/// Check limits before I/O. Flush each send and report only fixed errors.
pub fn run<S: Read + Write>(stream: &mut S, steps: &[Step<'_>]) -> Result<(), ScriptError> {
    if steps.len() > MAX_STEPS {
        return Err(ScriptError::Limit);
    }
    let total = steps.iter().try_fold(0usize, |total, step| {
        let bytes = match step {
            Step::Expect(bytes) | Step::Send(bytes) => bytes.len(),
        };
        total.checked_add(bytes).ok_or(ScriptError::Limit)
    })?;
    if total > MAX_BYTES {
        return Err(ScriptError::Limit);
    }
    let mut scratch = [0u8; 1024];
    for step in steps {
        match *step {
            Step::Send(bytes) => {
                stream.write_all(bytes)?;
                stream.flush()?;
            }
            Step::Expect(mut rest) => {
                while !rest.is_empty() {
                    let want = rest.len().min(scratch.len());
                    stream.read_exact(&mut scratch[..want])?;
                    if scratch[..want] != rest[..want] {
                        return Err(ScriptError::Mismatch);
                    }
                    rest = &rest[want..];
                }
            }
        }
    }
    Ok(())
}
