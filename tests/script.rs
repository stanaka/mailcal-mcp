#[path = "common/listener.rs"]
mod listener;
#[path = "common/script.rs"]
mod script;
#[path = "common/tls.rs"]
mod tls;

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
const TLS_GREETING: &[u8] = b"* OK ready\r\n";
const TLS_COMMAND: &[u8] = b"a1 NOOP\r\n";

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

fn next_byte(stream: &mut impl Read) -> Result<Option<u8>, ScriptError> {
    let mut byte = [0];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => return Ok(None),
            Ok(_) => return Ok(Some(byte[0])),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

fn read_command(stream: &mut impl Read, expected: &[u8]) -> Result<bool, ScriptError> {
    for (offset, &want) in expected.iter().enumerate() {
        match next_byte(stream)? {
            None if offset == 0 => return Ok(false),
            None => return Err(ScriptError::Eof),
            Some(got) if got != want => return Err(ScriptError::Mismatch),
            Some(_) => {}
        }
    }
    Ok(true)
}

fn noop_peer<S: Read + Write>(stream: &mut S) -> Result<usize, ScriptError> {
    run(stream, &[Send(b"* PREAUTH ready\r\n")])?;
    if !read_command(stream, b"a1 NOOP\r\n")? {
        return Err(ScriptError::Eof);
    }
    run(stream, &[Send(b"a1 NO try again\r\n")])?;
    if !read_command(stream, b"a2 NOOP\r\n")? {
        return Ok(0);
    }
    run(stream, &[Send(b"a2 OK done\r\n")])?;
    if next_byte(stream)?.is_some() {
        return Err(ScriptError::Mismatch);
    }
    Ok(1)
}

fn noop_smoke(steps: &[script::Step], expected: Result<usize, ScriptError>) -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| {
            let mut stream = DeadlineStream::accept(&listener, WAIT)?;
            noop_peer(&mut stream)
        });
        let mut client = DeadlineStream::connect(&listener, WAIT)?;
        let result = run(&mut client, steps);
        drop(client);
        assert_eq!((result, peer.join().unwrap()), (Ok(()), expected));
        Ok(())
    })
}

struct MemoryPeer(Cursor<Vec<u8>>);

impl Read for MemoryPeer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for MemoryPeer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn imap_noop_zero_and_one_retry_smoke() -> io::Result<()> {
    let steps = [
        Expect(b"* PREAUTH ready\r\n"),
        Send(b"a1 NOOP\r\n"),
        Expect(b"a1 NO try again\r\n"),
        Send(b"a2 NOOP\r\n"),
        Expect(b"a2 OK done\r\n"),
    ];
    noop_smoke(&steps[..3], Ok(0))?;
    noop_smoke(&steps, Ok(1))
}

#[test]
fn noop_rejects_short_command_before_client_closes() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| {
            let mut stream = DeadlineStream::accept(&listener, WAIT)?;
            noop_peer(&mut stream)
        });
        let mut client = DeadlineStream::connect(&listener, WAIT)?;
        run(
            &mut client,
            &[Expect(b"* PREAUTH ready\r\n"), Send(b"a1 ID\r\n")],
        )
        .unwrap();
        // Keep the socket open until the peer rejects the first differing byte.
        let result = peer.join().unwrap();
        drop(client);
        assert_eq!(result, Err(ScriptError::Mismatch));
        Ok(())
    })
}

#[test]
fn imap_noop_peer_rejects_malformed_wire() {
    let call = |input: &[u8]| {
        let mut peer = MemoryPeer(Cursor::new(input.to_vec()));
        noop_peer(&mut peer)
    };
    assert_eq!(call(b""), Err(ScriptError::Eof));
    assert_eq!(call(b"a1 NOO"), Err(ScriptError::Eof));
    assert_eq!(call(b"a1 NOOP\r\na2 NO"), Err(ScriptError::Eof));
    assert_eq!(call(b"1 NOOP\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 ID\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 NOOP\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 NOOP\r\na2 ID\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"b1 NOOP\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 STAT\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 NOOP\r\na3 NOOP\r\n"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 NOOP\r\na2 NOOP\r\nx"), Err(ScriptError::Mismatch));
    assert_eq!(call(b"a1 NOOP\r\n"), Ok(0));
    assert_eq!(call(b"a1 NOOP\r\na2 NOOP\r\n"), Ok(1));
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

const CALDAV_PRINCIPAL: &str = "/principals/fixture/";

fn caldav_principal_request(addr: SocketAddr, depth: u8) -> Vec<u8> {
    let body = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:propfind xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:prop><C:calendar-home-set/></D:prop></D:propfind>";
    format!(
        "PROPFIND {CALDAV_PRINCIPAL} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: {CALDAV_AUTH}\r\nDepth: {depth}\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn expected_caldav_principal_request(addr: SocketAddr) -> Vec<u8> {
    let body = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:propfind xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:prop><C:calendar-home-set/></D:prop></D:propfind>";
    format!(
        "PROPFIND /principals/fixture/ HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Fixture synthetic-caldav-marker\r\nDepth: 0\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn caldav_principal_response() -> Vec<u8> {
    let body = "<D:multistatus xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:response><D:href>/principals/fixture/</D:href><D:propstat><D:prop>\
<C:calendar-home-set><D:href>/calendars/fixture/</D:href></C:calendar-home-set>\
</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>";
    format!(
        "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn check_caldav_principal_response(stream: &mut impl Read) -> Result<(), ScriptError> {
    const LIMIT: usize = 4096;
    let body = "<D:multistatus xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:response><D:href>/principals/fixture/</D:href><D:propstat><D:prop>\
<C:calendar-home-set><D:href>/calendars/fixture/</D:href></C:calendar-home-set>\
</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>";
    let head = format!(
        "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut bytes = Vec::new();
    stream.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(ScriptError::Limit);
    }
    if bytes.strip_prefix(head.as_bytes()) != Some(body.as_bytes()) {
        return Err(ScriptError::Mismatch);
    }
    Ok(())
}

type EndpointResults = (Result<(), ScriptError>, Result<(), ScriptError>);

fn caldav_principal_discovery_fixture(depth: u8) -> Result<EndpointResults, ScriptError> {
    let listener = LoopbackListener::bind()?;
    let addr = listener.ready_addr();
    let request = caldav_principal_request(addr, depth);
    let expected = expected_caldav_principal_request(addr);
    let response = caldav_principal_response();
    thread::scope(|scope| {
        let peer = scope.spawn(|| -> Result<(), ScriptError> {
            let mut stream = DeadlineStream::accept(&listener, WAIT)?;
            run(&mut stream, &[Expect(&expected), Send(&response)])
        });
        let client = (|| -> Result<(), ScriptError> {
            let mut stream = DeadlineStream::connect(&listener, WAIT)?;
            run(&mut stream, &[Send(&request)])?;
            check_caldav_principal_response(&mut stream)
        })();
        let peer = peer.join().expect("CalDAV principal peer panicked");
        Ok((client, peer))
    })
}

#[test]
fn caldav_principal_discovery_success_smoke() -> Result<(), ScriptError> {
    assert_eq!(caldav_principal_discovery_fixture(0)?, (Ok(()), Ok(())));
    Ok(())
}

#[test]
fn caldav_principal_discovery_rejects_wrong_depth() -> Result<(), ScriptError> {
    assert_eq!(
        caldav_principal_discovery_fixture(1)?,
        (Err(ScriptError::Mismatch), Err(ScriptError::Mismatch))
    );
    Ok(())
}

#[test]
fn caldav_principal_response_rejects_malformed_and_oversized_inputs() {
    let valid = caldav_principal_response();
    let check = |bytes: &[u8]| check_caldav_principal_response(&mut Cursor::new(bytes));
    let response = std::str::from_utf8(&valid).unwrap();
    let wrong_length = response
        .replacen("Content-Length: 305", "Content-Length: 306", 1)
        .into_bytes();
    let wrong_href = response
        .replacen("/principals/fixture/", "/principals/unknown/", 1)
        .into_bytes();
    assert_eq!(wrong_length.len(), valid.len());
    assert_eq!(wrong_href.len(), valid.len());
    assert_eq!(check(&valid[..valid.len() - 1]), Err(ScriptError::Mismatch));
    let mut trailing = valid.clone();
    trailing.push(b'x');
    assert_eq!(check(&trailing), Err(ScriptError::Mismatch));
    assert_eq!(check(&wrong_length), Err(ScriptError::Mismatch));
    assert_eq!(check(&wrong_href), Err(ScriptError::Mismatch));
    let mut at_limit = valid.clone();
    at_limit.resize(4096, b'x');
    assert_eq!(check(&at_limit), Err(ScriptError::Mismatch));
    let mut over_limit = valid;
    over_limit.resize(4097, b'x');
    assert_eq!(check(&over_limit), Err(ScriptError::Limit));
}

#[test]
fn tls_scripted_loopback_exchange_succeeds() -> io::Result<()> {
    let listener = LoopbackListener::bind()?;
    let identity = tls::Identity::localhost()?;
    let server_config = identity.server_config()?;
    let client_config = tls::client_config(identity.cert())?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| -> io::Result<()> {
            let mut stream = tls::accept(&listener, server_config, WAIT)?;
            run(&mut stream, &[Send(TLS_GREETING), Expect(TLS_COMMAND)])
                .map_err(io::Error::other)?;
            stream.flush()
        });
        let mut client = tls::connect(&listener, client_config, "localhost", WAIT)?;
        run(&mut client, &[Expect(TLS_GREETING), Send(TLS_COMMAND)]).map_err(io::Error::other)?;
        client.flush()?;
        let peer = peer.join().expect("TLS peer panicked");
        drop(client);
        peer
    })
}

fn tls_client_failure(
    server: &tls::Identity,
    trusted: &tls::Identity,
    name: &str,
) -> io::Result<io::Error> {
    let listener = LoopbackListener::bind()?;
    let server_config = server.server_config()?;
    let client_config = tls::client_config(trusted.cert())?;
    thread::scope(|scope| {
        let peer = scope.spawn(|| tls::accept(&listener, server_config, WAIT));
        let result = tls::connect(&listener, client_config, name, WAIT);
        let _server = peer.join().expect("TLS peer panicked");
        match result {
            Ok(_) => Err(io::Error::other("TLS handshake unexpectedly succeeded")),
            Err(error) => Ok(error),
        }
    })
}

fn assert_invalid_certificate(
    error: &io::Error,
    expected: impl FnOnce(&rustls::CertificateError) -> bool,
) {
    let Some(rustls::Error::InvalidCertificate(cause)) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    else {
        panic!("expected rustls InvalidCertificate");
    };
    assert!(expected(cause), "unexpected certificate failure");
}

#[test]
fn tls_handshake_rejects_wrong_hostname() -> io::Result<()> {
    let identity = tls::Identity::localhost()?;
    let error = tls_client_failure(&identity, &identity, "wrong.invalid")?;
    assert_invalid_certificate(&error, |cause| {
        matches!(
            cause,
            rustls::CertificateError::NotValidForNameContext { expected, .. }
                if expected.to_str() == "wrong.invalid"
        )
    });
    Ok(())
}

#[test]
fn tls_handshake_rejects_unrelated_trusted_certificate() -> io::Result<()> {
    let server = tls::Identity::localhost()?;
    let unrelated = tls::Identity::localhost()?;
    let error = tls_client_failure(&server, &unrelated, "localhost")?;
    assert_invalid_certificate(&error, |cause| {
        matches!(
            cause,
            rustls::CertificateError::UnknownIssuer | rustls::CertificateError::BadSignature
        )
    });
    Ok(())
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
