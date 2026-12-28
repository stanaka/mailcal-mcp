use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// Owns the listening socket. Each accepted stream has its own lifetime.
pub struct LoopbackListener {
    socket: TcpListener,
    addr: SocketAddr,
}

impl LoopbackListener {
    /// Success signals readiness. Keep the socket bound while publishing its address.
    pub fn bind() -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let addr = socket.local_addr()?;
        Ok(Self { socket, addr })
    }

    pub fn ready_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Bound the wait for a peer and each subsequent blocking read or write.
    pub fn accept(&self, timeout: Duration) -> io::Result<TcpStream> {
        let start = Instant::now();
        let mut backoff = Duration::from_micros(100);
        loop {
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            match self.socket.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    stream.set_read_timeout(Some(timeout))?;
                    stream.set_write_timeout(Some(timeout))?;
                    return Ok(stream);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    // std has no timed accept. Back off only while the queue is empty.
                    std::thread::sleep(backoff.min(remaining));
                    backoff = (backoff * 2).min(Duration::from_millis(5));
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
}
