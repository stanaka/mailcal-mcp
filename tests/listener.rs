#[path = "common/listener.rs"]
pub mod listener;

use listener::LoopbackListener;
use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(3);

fn connect(listener: &LoopbackListener) -> io::Result<TcpStream> {
    let addr = listener.ready_addr();
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);
    let stream = TcpStream::connect_timeout(&addr, WAIT)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    Ok(stream)
}

#[test]
fn concurrent_listeners_accept_only_their_own_clients() -> io::Result<()> {
    let first = LoopbackListener::bind()?;
    let second = LoopbackListener::bind()?;
    assert_ne!(first.ready_addr(), second.ready_addr());
    std::thread::scope(|scope| {
        for (listener, marker) in [(first, 1), (second, 2)] {
            scope.spawn(move || {
                let mut client = connect(&listener).unwrap();
                client.write_all(&[marker]).unwrap();
                let mut peer = listener.accept(WAIT).unwrap();
                assert_eq!(peer.peer_addr().unwrap(), client.local_addr().unwrap());
                assert!(peer.read_timeout().unwrap().is_some());
                assert!(peer.write_timeout().unwrap().is_some());
                let mut byte = [0];
                peer.read_exact(&mut byte).unwrap();
                assert_eq!(byte, [marker]);
            });
        }
    });
    Ok(())
}

#[test]
fn empty_queue_times_out_and_listener_remains_ready() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    let timeout = Duration::from_millis(20);
    let start = Instant::now();
    let error = listener.accept(timeout).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(start.elapsed() >= timeout);
    assert!(start.elapsed() < WAIT);
    let _client = connect(&listener)?;
    listener.accept(WAIT)?;
    Ok(())
}

#[test]
fn failed_exchange_releases_peer_and_listener() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    let mut client = connect(&listener)?;
    let addr = listener.ready_addr();
    fn exchange(listener: LoopbackListener) -> io::Result<()> {
        let mut peer = listener.accept(Duration::from_millis(50))?;
        peer.read_exact(&mut [0])
    }
    let error = exchange(listener).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut
    ));
    assert_eq!(client.read(&mut [0])?, 0);
    let error = TcpStream::connect_timeout(&addr, WAIT).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
    Ok(())
}
