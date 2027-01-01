use crate::mcp_client::{Transport, MAX_RESPONSE_BYTES};
use std::io::{self, BufRead, ErrorKind, Read, Write};

/// Test-only newline-delimited transport over any buffered reader and writer.
///
/// Callers supply streams or pipes with their own read/write deadlines and
/// lifetime supervision. Any framing or I/O error permanently poisons it.
pub struct LineTransport<R: BufRead, W: Write> {
    reader: R,
    writer: W,
    failed: bool,
}

impl<R: BufRead, W: Write> LineTransport<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            failed: false,
        }
    }

    pub fn writer(&self) -> &W {
        &self.writer
    }

    fn write_frame(&mut self, payload: &[u8]) -> io::Result<()> {
        if self.failed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        // Only a complete exchange can re-enable the transport.
        self.failed = true;
        if payload.is_empty()
            || payload.len() > MAX_RESPONSE_BYTES
            || payload.iter().any(|&b| matches!(b, b'\r' | b'\n'))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.writer
            .write_all(payload)
            .and_then(|_| self.writer.write_all(b"\n"))
            .and_then(|_| self.writer.flush())
            .map_err(|e| io::Error::from(e.kind()))
    }

    fn read_frame(&mut self) -> io::Result<Vec<u8>> {
        let mut frame = Vec::new();
        // Limit read_until itself. Only a trailing CR can require one more byte.
        self.reader
            .by_ref()
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_until(b'\n', &mut frame)
            .map_err(|e| io::Error::from(e.kind()))?;
        if frame.len() == MAX_RESPONSE_BYTES + 1 && frame.last() == Some(&b'\r') {
            let mut end = [0];
            self.reader
                .read_exact(&mut end)
                .map_err(|e| io::Error::from(e.kind()))?;
            if &end != b"\n" {
                return Err(ErrorKind::InvalidData.into());
            }
            frame.pop();
        } else {
            if frame.pop() != Some(b'\n') {
                return Err(if frame.len() == MAX_RESPONSE_BYTES {
                    ErrorKind::InvalidData
                } else {
                    ErrorKind::UnexpectedEof
                }
                .into());
            }
            if frame.last() == Some(&b'\r') {
                frame.pop();
            }
        }
        if frame.is_empty() || frame.contains(&b'\r') {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(frame)
    }
}

impl<R: BufRead, W: Write> Transport for LineTransport<R, W> {
    fn request(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.write_frame(request)?;
        let frame = self.read_frame()?;
        self.failed = false;
        Ok(frame)
    }

    fn notify(&mut self, notification: &[u8]) -> io::Result<()> {
        self.write_frame(notification)?;
        self.failed = false;
        Ok(())
    }
}
