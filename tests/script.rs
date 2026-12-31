#[path = "common/listener.rs"]
mod listener;
#[path = "common/script.rs"]
mod script;

use listener::LoopbackListener;
use script::{run, DeadlineStream, ScriptError, Step::Expect, Step::Send, MAX_BYTES, MAX_STEPS};
use std::io::{self, Cursor, Read, Write};
use std::net::SocketAddr;
use std::thread;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(3);

const MESSAGE: &[u8] = b"Subject: synthetic\r\n\r\nbody\r\n";
const SYNTHETIC_LIST_LIMIT: usize = 8192;
const LIST_REQUEST: &[u8] = b"a1 LIST \"\" \"*\"\r\n";
const UNTERMINATED_LIST: &[u8] = b"* LIST () \"/\" \"unterminated\r\n";
const CALDAV_AUTH: &str = "Fixture synthetic-caldav-marker";

fn disconnect_after_append(listener: &LoopbackListener) -> Result<(), ScriptError> {
    let mut peer = DeadlineStream::accept(listener, WAIT)?;
    let command = format!("a2 APPEND Drafts {{{}}}\r\n", MESSAGE.len());
    run(
        &mut peer,
        &[
            Send(b"* PREAUTH ready\r\n"),
            Expect(command.as_bytes()),
            Send(b"+ continue\r\n"),
            Expect(MESSAGE),
            Expect(b"\r\n"),
        ],
    )
    // Drop the stream without confirming whether the draft was stored.
}

#[test]
fn append_loses_connection_before_tagged_result() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| disconnect_after_append(&listener));
        let mut client = DeadlineStream::connect(&listener, WAIT)?;
        run(
            &mut client,
            &[
                Expect(b"* PREAUTH ready\r\n"),
                Send(b"a2 APPEND Drafts {28}\r\n"),
                Expect(b"+ continue\r\n"),
                Send(MESSAGE),
                Send(b"\r\n"),
            ],
        )
        .unwrap();
        let eof = client.read(&mut [0]);
        peer.join().unwrap().unwrap();
        assert_eq!(eof?, 0);
        Ok(())
    })
}

#[test]
fn synthetic_imap_exchange_runs_over_concurrent_peers() -> io::Result<()> {
    let listeners = [LoopbackListener::bind()?, LoopbackListener::bind()?];
    assert_ne!(listeners[0].ready_addr(), listeners[1].ready_addr());
    let greeting: &[u8] = b"* OK ready\r\n";
    let command: &[u8] = b"a1 LOGIN alice synthetic-secret\r\n";
    let reply: &[u8] = b"a1 OK done\r\n";
    thread::scope(|scope| {
        let peers: Vec<_> = listeners
            .iter()
            .map(|listener| {
                scope.spawn(move || -> Result<(), ScriptError> {
                    let mut peer = DeadlineStream::accept(listener, WAIT)?;
                    run(&mut peer, &[Send(greeting), Expect(command), Send(reply)])
                })
            })
            .collect();
        for listener in &listeners {
            let mut client = DeadlineStream::connect(listener, WAIT)?;
            run(
                &mut client,
                &[Expect(greeting), Send(command), Expect(reply)],
            )
            .unwrap();
        }
        for peer in peers {
            peer.join().unwrap().unwrap();
        }
        Ok(())
    })
}

#[test]
fn mismatches_and_missing_data_fail_closed_without_leaking() {
    let error = run(
        &mut Cursor::new(b"* NO secret-account-marker\r\n".to_vec()),
        &[Expect(b"* OK secret-account-marker\r\n")],
    )
    .unwrap_err();
    assert_eq!(error, ScriptError::Mismatch);
    assert_eq!(error.to_string(), "script mismatch");
    let io_error = ScriptError::from(io::Error::other("underlying-secret"));
    assert_eq!(io_error, ScriptError::Io);
    for text in [error.to_string(), io_error.to_string()] {
        assert!(!text.contains("secret") && !text.contains("* NO"));
        assert!(text.starts_with("script "));
    }
    assert_eq!(
        run(&mut Cursor::new(b"ab".to_vec()), &[Expect(b"abc")]),
        Err(ScriptError::Eof)
    );
}

#[test]
fn limits_are_checked_before_io() {
    let mut stream = Cursor::new(Vec::new());
    let empty: &[u8] = b"";
    let limit = Err(ScriptError::Limit);
    assert_eq!(run(&mut stream, &vec![Send(empty); MAX_STEPS + 1]), limit);
    let large = vec![0u8; MAX_BYTES];
    assert_eq!(run(&mut stream, &[Send(b"x"), Expect(&large)]), limit);
    assert!(stream.get_ref().is_empty());
    assert_eq!(run(&mut stream, &[Expect(empty); MAX_STEPS]), Ok(()));
    let mut input = Cursor::new(large.clone());
    assert_eq!(run(&mut input, &[Expect(&large)]), Ok(()));
    assert_eq!(input.position(), MAX_BYTES as u64);
}

#[test]
fn expired_budget_stops_subsequent_operations() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    let mut client = DeadlineStream::connect(&listener, WAIT)?;
    let start = Instant::now();
    let mut peer = DeadlineStream::accept(&listener, Duration::from_millis(80))?;
    assert_eq!(
        run(&mut peer, &[Expect(b"request")]),
        Err(ScriptError::Timeout)
    );
    assert!(start.elapsed() < WAIT);
    client.write_all(b"request")?;
    assert_eq!(run(&mut peer, &[Send(b"reply")]), Err(ScriptError::Timeout));
    assert_eq!(
        run(&mut peer, &[Expect(b"request")]),
        Err(ScriptError::Timeout)
    );
    Ok(())
}

fn list_fixture(listener: &LoopbackListener, reply: &[u8]) -> Result<(), ScriptError> {
    let mut peer = DeadlineStream::accept(listener, WAIT)?;
    run(
        &mut peer,
        &[
            Send(b"* PREAUTH ready\r\n"),
            Expect(LIST_REQUEST),
            Send(reply),
        ],
    )
}

fn oversized_list_reply() -> Vec<u8> {
    let prefix = b"* LIST () \"/\" \"";
    let suffix = b"\"\r\n";
    let mut reply = prefix.to_vec();
    reply.resize(prefix.len() + SYNTHETIC_LIST_LIMIT, b'x');
    reply.extend_from_slice(suffix);
    assert_eq!(
        reply.len(),
        prefix.len() + SYNTHETIC_LIST_LIMIT + suffix.len()
    );
    assert!(reply.len() > SYNTHETIC_LIST_LIMIT && reply.len() < MAX_BYTES);
    reply
}

fn exchange_list_reply(reply: &[u8]) -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| list_fixture(&listener, reply));
        let mut client = DeadlineStream::connect(&listener, WAIT)?;
        run(
            &mut client,
            &[
                Expect(b"* PREAUTH ready\r\n"),
                Send(LIST_REQUEST),
                Expect(reply),
            ],
        )
        .unwrap();
        let eof = client.read(&mut [0]);
        peer.join().unwrap().unwrap();
        assert_eq!(eof?, 0);
        Ok(())
    })
}

#[test]
fn imap_list_malformed_and_oversized_replies_smoke() -> io::Result<()> {
    exchange_list_reply(UNTERMINATED_LIST)?;
    let oversized = oversized_list_reply();
    exchange_list_reply(&oversized)
}

fn caldav_discovery_request(addr: SocketAddr) -> Vec<u8> {
    format!(
        "PROPFIND /.well-known/caldav HTTP/1.1\r\nHost: {addr}\r\nAuthorization: {CALDAV_AUTH}\r\nContent-Length: 0\r\n\r\n"
    )
    .into_bytes()
}

fn caldav_dav_request(addr: SocketAddr, forward_authorization: bool) -> Vec<u8> {
    let authorization = if forward_authorization {
        format!("Authorization: {CALDAV_AUTH}\r\n")
    } else {
        String::new()
    };
    format!("PROPFIND /dav/ HTTP/1.1\r\nHost: {addr}\r\n{authorization}Content-Length: 0\r\n\r\n")
        .into_bytes()
}

fn caldav_redirect_response(location: SocketAddr) -> Vec<u8> {
    format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{location}/dav/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

fn received_marker(stream: impl Read, addr: SocketAddr) -> Result<bool, ScriptError> {
    let head = format!("PROPFIND /dav/ HTTP/1.1\r\nHost: {addr}\r\n");
    let plain = b"Content-Length: 0\r\n\r\n";
    let marked = b"Authorization: Fixture synthetic-caldav-marker\r\nContent-Length: 0\r\n\r\n";
    // Read one byte beyond the longest allowed form to reject trailing data.
    let mut bytes = Vec::new();
    stream
        .take((head.len() + marked.len() + 1) as u64)
        .read_to_end(&mut bytes)?;
    match bytes.strip_prefix(head.as_bytes()) {
        Some(rest) if rest == plain => Ok(false),
        Some(rest) if rest == marked => Ok(true),
        _ => Err(ScriptError::Mismatch),
    }
}

fn caldav_redirect_fixture(forward_authorization: bool) -> io::Result<()> {
    let listeners = [LoopbackListener::bind()?, LoopbackListener::bind()?];
    let first_addr = listeners[0].ready_addr();
    let second_addr = listeners[1].ready_addr();
    assert_ne!(first_addr, second_addr);
    let discovery = caldav_discovery_request(first_addr);
    let redirect = caldav_redirect_response(second_addr);
    let follow_up = caldav_dav_request(second_addr, forward_authorization);
    thread::scope(|scope| {
        let first = scope.spawn(|| -> Result<(), ScriptError> {
            let mut peer = DeadlineStream::accept(&listeners[0], WAIT)?;
            run(&mut peer, &[Expect(&discovery), Send(&redirect)])
        });
        let second = scope.spawn(|| -> Result<bool, ScriptError> {
            let peer = DeadlineStream::accept(&listeners[1], WAIT)?;
            received_marker(peer, second_addr)
        });
        let mut client = DeadlineStream::connect(&listeners[0], WAIT)?;
        run(&mut client, &[Send(&discovery), Expect(&redirect)]).unwrap();
        let mut redirected = DeadlineStream::connect(&listeners[1], WAIT)?;
        run(&mut redirected, &[Send(&follow_up)]).unwrap();
        drop(redirected);
        first.join().unwrap().unwrap();
        assert_eq!(second.join().unwrap().unwrap(), forward_authorization);
        Ok(())
    })
}

#[test]
fn caldav_rejects_trailing_bytes_and_incomplete_requests() -> io::Result<()> {
    let addr = LoopbackListener::bind()?.ready_addr();
    for marked in [false, true] {
        let mut request = caldav_dav_request(addr, marked);
        let incomplete = &request[..request.len() - 1];
        assert_eq!(
            received_marker(incomplete, addr),
            Err(ScriptError::Mismatch)
        );
        request.push(b'x');
        assert_eq!(
            received_marker(request.as_slice(), addr),
            Err(ScriptError::Mismatch)
        );
    }
    Ok(())
}

#[test]
fn caldav_redirect_without_fixture_authorization() -> io::Result<()> {
    caldav_redirect_fixture(false)
}

#[test]
fn caldav_redirect_forwarded_marker_is_detected() -> io::Result<()> {
    caldav_redirect_fixture(true)
}

#[test]
fn owner_closes_connection_after_failure() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    let mut client = DeadlineStream::connect(&listener, WAIT)?;
    client.write_all(b"wrong")?;
    let mismatch = Err(ScriptError::Mismatch);
    {
        let mut peer = DeadlineStream::accept(&listener, WAIT)?;
        assert_eq!(run(&mut peer, &[Expect(b"right")]), mismatch);
    }
    let mut byte = [0];
    assert_eq!(client.read(&mut byte)?, 0);
    Ok(())
}
