#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/http_transport.rs"]
mod http_transport;
#[path = "common/line_transport.rs"]
mod line_transport;
#[path = "common/mcp_client.rs"]
mod mcp_client;
#[path = "common/process.rs"]
pub mod process;
#[path = "common/stdio.rs"]
mod stdio;

use environment::Environment;
use line_transport::LineTransport;
use mcp_client::{PingClient, PingError, Session, Transport, MAX_RESPONSE_BYTES};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, BufRead, BufReader, Cursor, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    rc::Rc,
    sync::mpsc::sync_channel,
    thread,
    time::{Duration, Instant},
};

fn reply(id: u64) -> Vec<u8> {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#).into_bytes()
}

fn exchange(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let request: Value = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    assert_eq!(request["method"], "ping");
    Ok(reply(request["id"].as_u64().unwrap()))
}

fn expect_error(response: &[u8], error: PingError) {
    let mut client = PingClient::new();
    let actual = client.ping(|_| Ok(response.to_vec())).unwrap_err();
    assert_eq!(actual, error);
    assert!(!actual.to_string().contains("secret"));
    assert!(client.ping(exchange).unwrap().is_empty());
}

#[test]
fn sends_exact_ping_and_accepts_empty_and_metadata_results() {
    let mut client = PingClient::new();
    let result = client
        .ping(|bytes| {
            assert_eq!(bytes, br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
            Ok(reply(1))
        })
        .unwrap();
    assert!(result.is_empty());
    let result = client
        .ping(|bytes| {
            assert_eq!(bytes, br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
            Ok(br#"{"jsonrpc":"2.0","id":2,"result":{"server":"test"}}"#.to_vec())
        })
        .unwrap();
    assert_eq!(result.get("server"), Some(&json!("test")));
}

#[test]
fn repeated_and_concurrent_clients_keep_isolated_ids() {
    let mut client = PingClient::new();
    for _ in 0..2 {
        assert!(client.ping(exchange).unwrap().is_empty());
    }
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let mut client = PingClient::new();
                let mut ids = Vec::new();
                for _ in 0..2 {
                    client
                        .ping(|bytes| {
                            let request: Value = serde_json::from_slice(bytes).unwrap();
                            let id = request["id"].as_u64().unwrap();
                            ids.push(id);
                            Ok(reply(id))
                        })
                        .unwrap();
                }
                assert_eq!(ids, [1, 2]);
            });
        }
    });
}

#[test]
fn failures_consume_ids_and_do_not_leak_payloads() {
    let mut client = PingClient::new();
    let error = client
        .ping(|_| Err(io::Error::other("secret payload")))
        .unwrap_err();
    assert_eq!(error, PingError::Transport);
    assert_eq!(error.to_string(), "transport failed");

    let mut observed = 0;
    let error = client
        .ping(|bytes| {
            let request: Value = serde_json::from_slice(bytes).unwrap();
            observed = request["id"].as_u64().unwrap();
            Err(io::Error::other("second secret"))
        })
        .unwrap_err();
    assert_eq!(error, PingError::Transport);
    assert_eq!(observed, 2);
}

#[test]
fn rejects_invalid_envelopes_mismatches_and_trailing_json() {
    for response in [
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":-1,"message":"secret"}}"#,
        r#"{"jsonrpc":"2.0","id":1,"error":null}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{},"error":null}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":null}"#,
        r#"["2.0",1,{}]"#,
        r#"{"jsonrpc":"2.0","id":1,"id":1,"result":{}}"#,
        r#"{"jsonrpc":"1.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","jsonrpc":"2.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{},"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{}}{}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":[]}"#,
    ] {
        expect_error(response.as_bytes(), PingError::InvalidResponse);
    }
    for response in [
        r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":"1","result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1.0,"result":{}}"#,
    ] {
        expect_error(response.as_bytes(), PingError::IdMismatch);
    }
}

#[test]
fn checks_size_cap_before_parsing_and_id_exhaustion() {
    let mut exact = br#"{"jsonrpc":"2.0","id":1,"result":{"pad":""#.to_vec();
    let pad_len = MAX_RESPONSE_BYTES - exact.len() - 3;
    exact.resize(MAX_RESPONSE_BYTES - 3, b'a');
    exact.extend_from_slice(br#""}}"#);
    assert_eq!(exact.len(), MAX_RESPONSE_BYTES);

    let mut client = PingClient::new();
    let result = client.ping(|_| Ok(exact.clone())).unwrap();
    assert_eq!(result["pad"].as_str().unwrap().len(), pad_len);

    let mut oversized = Some(vec![b'x'; MAX_RESPONSE_BYTES + 1]);
    let mut client = PingClient::new();
    let error = client.ping(|_| Ok(oversized.take().unwrap())).unwrap_err();
    assert_eq!(error, PingError::Oversized);

    let mut client = PingClient::with_first_id(u64::MAX);
    let request = format!(r#"{{"jsonrpc":"2.0","id":{},"method":"ping"}}"#, u64::MAX);
    let result = client
        .ping(|bytes| {
            assert_eq!(bytes, request.as_bytes());
            Ok(reply(u64::MAX))
        })
        .unwrap();
    assert!(result.is_empty());
    let mut called = false;
    let error = client
        .ping(|_| {
            called = true;
            Ok(Vec::new())
        })
        .unwrap_err();
    assert_eq!(error, PingError::Exhausted);
    assert!(!called);

    let mut client = PingClient::with_first_id(u64::MAX);
    let error = client.ping(|_| Err(io::Error::other("fail"))).unwrap_err();
    assert_eq!(error, PingError::Transport);
    let error = client.ping(|_| Ok(reply(u64::MAX))).unwrap_err();
    assert_eq!(error, PingError::Exhausted);
}

const INIT_RESULT: &str = r#"{"protocolVersion":"2025-11-25","capabilities":{},"serverInfo":{"name":"synthetic","version":"1"},"instructions":"ignore me"}"#;
const INIT_NOTIFY: &[u8] = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

fn init_reply(id: u64, result: &str) -> Vec<u8> {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#).into_bytes()
}

fn init_request(id: u64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "jsonrpc": "2.0", "id": id, "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "mailcal-mcp-test", "version": env!("CARGO_PKG_VERSION")}
        }
    }))
    .unwrap()
}

fn ping_request(id: u64) -> Vec<u8> {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#).into_bytes()
}

#[derive(Debug, PartialEq)]
enum Call {
    Request(Vec<u8>),
    Notify(Vec<u8>),
}

struct Script {
    log: Vec<Call>,
    requests: VecDeque<Result<Vec<u8>, ()>>,
    notify_fail: bool,
}

impl Script {
    fn new(responses: impl IntoIterator<Item = Result<Vec<u8>, ()>>) -> Self {
        Self {
            log: Vec::new(),
            requests: responses.into_iter().collect(),
            notify_fail: false,
        }
    }

    fn fail_notify(mut self) -> Self {
        self.notify_fail = true;
        self
    }
}

impl Transport for Script {
    fn request(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.log.push(Call::Request(request.to_vec()));
        self.requests
            .pop_front()
            .unwrap_or(Err(()))
            .map_err(|_| io::Error::other("secret request"))
    }

    fn notify(&mut self, notification: &[u8]) -> io::Result<()> {
        self.log.push(Call::Notify(notification.to_vec()));
        if self.notify_fail {
            Err(io::Error::other("secret notify"))
        } else {
            Ok(())
        }
    }
}

fn assert_terminal(session: &mut Session<Script>) {
    let before = session.transport().log.len();
    assert_eq!(session.initialize().unwrap_err(), PingError::InvalidState);
    assert_eq!(session.ping().unwrap_err(), PingError::InvalidState);
    assert_eq!(session.transport().log.len(), before);
}

fn initialized_log(pings: &[u64]) -> Vec<Call> {
    let mut log = vec![
        Call::Request(init_request(1)),
        Call::Notify(INIT_NOTIFY.to_vec()),
    ];
    log.extend(pings.iter().map(|&id| Call::Request(ping_request(id))));
    log
}

#[test]
fn session_runs_exact_sequence_and_fresh_sessions_restart_ids() {
    let mut first = Session::new(Script::new([
        Ok(init_reply(1, INIT_RESULT)),
        Ok(reply(2)),
        Ok(reply(3)),
        Ok(reply(4)),
    ]));
    assert_eq!(first.ping().unwrap_err(), PingError::InvalidState);
    assert!(first.transport().log.is_empty());
    first.initialize().unwrap();
    let after_init = first.transport().log.len();
    assert_eq!(first.initialize().unwrap_err(), PingError::InvalidState);
    assert_eq!(first.transport().log.len(), after_init);
    assert!(first.ping().unwrap().is_empty());
    assert!(first.ping().unwrap().is_empty());

    let mut second = Session::new(Script::new([Ok(init_reply(1, INIT_RESULT)), Ok(reply(2))]));
    second.initialize().unwrap();
    second.ping().unwrap();
    let before_close = second.transport().log.len();
    second.close();
    second.close();
    assert_eq!(second.ping().unwrap_err(), PingError::InvalidState);
    assert_eq!(second.initialize().unwrap_err(), PingError::InvalidState);
    assert_eq!(second.transport().log.len(), before_close);

    // Closing one session does not affect another.
    assert!(first.ping().unwrap().is_empty());
    assert_eq!(first.transport().log, initialized_log(&[2, 3, 4]));
    assert_eq!(second.transport().log, initialized_log(&[2]));
}

#[test]
fn session_rejects_malformed_and_unsupported_initialize_results() {
    let cases = [
        (
            "protocolVersion",
            json!("2024-11-05"),
            PingError::Unsupported,
        ),
        (
            "protocolVersion",
            json!(20251125),
            PingError::InvalidResponse,
        ),
        ("capabilities", json!([]), PingError::InvalidResponse),
        ("capabilities", json!(null), PingError::InvalidResponse),
        ("serverInfo", json!([]), PingError::InvalidResponse),
        (
            "serverInfo",
            json!({"name":1,"version":"1"}),
            PingError::InvalidResponse,
        ),
        (
            "serverInfo",
            json!({"name":"s"}),
            PingError::InvalidResponse,
        ),
    ];
    for (field, replacement, expected) in cases {
        let mut value = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "serverInfo": {"name": "s", "version": "1"},
        });
        value[field] = replacement;
        let result = serde_json::to_string(&value).unwrap();
        let mut session = Session::new(Script::new([Ok(init_reply(1, &result))]));
        assert_eq!(session.initialize().unwrap_err(), expected);
        assert_eq!(session.transport().log, [Call::Request(init_request(1))]);
        assert_terminal(&mut session);
    }

    let mut wrong_id = Session::new(Script::new([Ok(init_reply(2, INIT_RESULT))]));
    assert_eq!(wrong_id.initialize(), Err(PingError::IdMismatch));
    assert_eq!(wrong_id.transport().log, [Call::Request(init_request(1))]);
    assert_terminal(&mut wrong_id);

    let malformed = br#"{"jsonrpc":"2.0","id":1,"error":{"message":"secret"}}"#;
    let mut session = Session::new(Script::new([Ok(malformed.to_vec())]));
    assert_eq!(
        session.initialize().unwrap_err(),
        PingError::InvalidResponse
    );
    assert_eq!(session.transport().log, [Call::Request(init_request(1))]);
    assert_terminal(&mut session);
}

#[test]
fn session_handshake_failures_are_terminal_and_payload_free() {
    let mut session = Session::new(Script::new([Err(())]));
    let error = session.initialize().unwrap_err();
    assert_eq!(error, PingError::Transport);
    assert!(!error.to_string().contains("secret"));
    assert_eq!(session.transport().log, [Call::Request(init_request(1))]);
    assert_terminal(&mut session);

    let mut session = Session::new(Script::new([Ok(init_reply(1, INIT_RESULT))]).fail_notify());
    let error = session.initialize().unwrap_err();
    assert_eq!(error, PingError::Transport);
    assert!(!error.to_string().contains("secret"));
    assert_eq!(
        session.transport().log,
        [
            Call::Request(init_request(1)),
            Call::Notify(INIT_NOTIFY.to_vec()),
        ]
    );
    let before = session.transport().log.len();
    session.close();
    assert_eq!(session.transport().log.len(), before);
    assert_terminal(&mut session);

    let mut oversized = br#"{"jsonrpc":"2.0","id":1,"result":{""#.to_vec();
    oversized.resize(MAX_RESPONSE_BYTES + 1, b'x');
    let mut session = Session::new(Script::new([Ok(oversized)]));
    assert_eq!(session.initialize().unwrap_err(), PingError::Oversized);
    assert_eq!(session.transport().log, [Call::Request(init_request(1))]);
    assert_terminal(&mut session);
}

#[test]
fn session_ping_consumes_ids_on_failure() {
    let invalid = br#"{"jsonrpc":"2.0","id":3,"result":[]}"#.to_vec();
    let mut session = Session::new(Script::new([
        Ok(init_reply(1, INIT_RESULT)),
        Err(()),
        Ok(invalid),
        Ok(reply(4)),
    ]));
    session.initialize().unwrap();
    let error = session.ping().unwrap_err();
    assert_eq!(error, PingError::Transport);
    assert!(!error.to_string().contains("secret"));
    assert_eq!(session.ping().unwrap_err(), PingError::InvalidResponse);
    assert!(session.ping().unwrap().is_empty());
    assert_eq!(session.transport().log, initialized_log(&[2, 3, 4]));
}

fn read_server_frame(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = Vec::new();
    let count = reader
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_until(b'\n', &mut line)
        .unwrap();
    assert!(count > 0);
    assert_eq!(line.pop(), Some(b'\n'));
    serde_json::from_slice(&line).unwrap()
}

fn write_server_frame(reader: &mut BufReader<UnixStream>, payload: &[u8]) {
    let stream = reader.get_mut();
    stream.write_all(payload).unwrap();
    stream.write_all(b"\n").unwrap();
    stream.flush().unwrap();
}

fn peer_handshake(reader: &mut BufReader<UnixStream>) {
    let init = read_server_frame(reader);
    assert_eq!(init["method"], "initialize");
    assert_eq!(init["id"], 1);
    write_server_frame(reader, &init_reply(1, INIT_RESULT));
    let notification = read_server_frame(reader);
    assert_eq!(notification["method"], "notifications/initialized");
    assert!(notification.get("id").is_none());
}

fn reply_peer_ping(reader: &mut BufReader<UnixStream>, id: u64) {
    let ping = read_server_frame(reader);
    assert_eq!(ping["method"], "ping");
    assert_eq!(ping["id"], id);
    write_server_frame(reader, &reply(id));
}

#[test]
fn line_transport_fragments_coalesces_and_preserves_frames() {
    let mut transport = LineTransport::new(
        BufReader::with_capacity(2, Cursor::new(b"first\r\nsecond\n".to_vec())),
        Vec::new(),
    );
    assert_eq!(transport.request(b"a").unwrap(), b"first");
    assert_eq!(transport.request(b"b").unwrap(), b"second");
    assert_eq!(transport.writer(), b"a\nb\n");
}

#[test]
fn line_transport_enforces_exact_and_over_limits_without_reuse() {
    let mut exact = vec![b'x'; MAX_RESPONSE_BYTES];
    exact.push(b'\n');
    let mut transport = LineTransport::new(BufReader::new(Cursor::new(exact)), Vec::new());
    assert_eq!(transport.request(b"q").unwrap().len(), MAX_RESPONSE_BYTES);

    let mut crlf = vec![b'x'; MAX_RESPONSE_BYTES];
    crlf.extend_from_slice(b"\r\nnext\n");
    let mut transport = LineTransport::new(Cursor::new(crlf), Vec::new());
    assert_eq!(transport.request(b"q").unwrap().len(), MAX_RESPONSE_BYTES);
    assert_eq!(transport.request(b"q").unwrap(), b"next");

    let mut input = Cursor::new(vec![b'x'; MAX_RESPONSE_BYTES * 2]);
    let mut transport = LineTransport::new(&mut input, Vec::new());
    assert!(transport.request(b"q").is_err());
    assert_eq!(input.position(), MAX_RESPONSE_BYTES as u64 + 1);

    let large = vec![b'x'; MAX_RESPONSE_BYTES];
    let mut transport =
        LineTransport::new(BufReader::new(Cursor::new(b"ok\n".to_vec())), Vec::new());
    assert_eq!(transport.request(&large).unwrap(), b"ok");
    assert_eq!(transport.writer().len(), MAX_RESPONSE_BYTES + 1);
    assert_eq!(transport.writer().last(), Some(&b'\n'));

    let mut oversized = vec![b'x'; MAX_RESPONSE_BYTES + 1];
    oversized.push(b'\n');
    let mut transport = LineTransport::new(BufReader::new(Cursor::new(oversized)), Vec::new());
    assert!(transport.request(b"q").is_err());
    assert_eq!(transport.writer(), b"q\n");
    assert!(transport.request(b"q").is_err());
    assert_eq!(transport.writer(), b"q\n");

    let oversized = vec![b'x'; MAX_RESPONSE_BYTES + 1];
    let mut transport =
        LineTransport::new(BufReader::new(Cursor::new(b"ok\n".to_vec())), Vec::new());
    assert!(transport.request(&oversized).is_err());
    assert!(transport.writer().is_empty());
    assert!(transport.notify(b"q").is_err());
}

#[test]
fn line_transport_rejects_bad_frames_with_fixed_errors_and_poisons() {
    for bad in [&b""[..], b"secret\n", b"secret\r", b"secret\rpart"] {
        let mut transport =
            LineTransport::new(BufReader::new(Cursor::new(b"ok\n".to_vec())), Vec::new());
        let error = transport.request(bad).unwrap_err();
        assert!(!error.to_string().contains("secret"));
        assert!(transport.writer().is_empty());
        assert!(transport.request(b"q").is_err());
    }
    for bad in [&b"\n"[..], b"\r\n", b"secret\rpart\n", b"secret"] {
        let mut transport =
            LineTransport::new(BufReader::new(Cursor::new(bad.to_vec())), Vec::new());
        let error = transport.request(b"q").unwrap_err();
        assert!(!error.to_string().contains("secret"));
        assert!(transport.notify(b"q").is_err());
    }
}

struct FailingWriter {
    writes: usize,
}

impl Write for FailingWriter {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        Err(io::Error::other("secret"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FlushFailingWriter {
    flushes: usize,
}

impl Write for FlushFailingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        Err(io::Error::other("secret flush"))
    }
}

#[test]
fn line_transport_poisons_after_io_failure_and_notify_never_reads() {
    let mut transport = LineTransport::new(
        BufReader::new(Cursor::new(b"ok\n".to_vec())),
        FailingWriter { writes: 0 },
    );
    let error = transport.request(b"q").unwrap_err();
    assert!(!error.to_string().contains("secret"));
    assert_eq!(transport.writer().writes, 1);
    assert!(transport.request(b"q").is_err());
    assert_eq!(transport.writer().writes, 1);

    let mut transport =
        LineTransport::new(BufReader::new(Cursor::new(b"reply\n".to_vec())), Vec::new());
    transport.notify(b"note").unwrap();
    assert_eq!(transport.request(b"q").unwrap(), b"reply");
    assert_eq!(transport.writer(), b"note\nq\n");
}

#[test]
fn line_transport_flushes_before_read_and_poisons_on_flush_failure() {
    let mut reader = Cursor::new(b"ok\n");
    let mut transport = LineTransport::new(&mut reader, FlushFailingWriter { flushes: 0 });
    let error = transport.request(b"q").unwrap_err();
    assert!(!error.to_string().contains("secret"));
    assert_eq!(transport.writer().flushes, 1);
    assert!(transport.request(b"q").is_err());
    assert_eq!(transport.writer().flushes, 1);
    assert_eq!(reader.position(), 0);
}

#[test]
fn session_initializes_notifies_and_pings_over_unix_stream_pair() {
    let (client_stream, server_stream) = UnixStream::pair().unwrap();
    let timeout = Some(Duration::from_secs(5));
    for stream in [&client_stream, &server_stream] {
        stream.set_read_timeout(timeout).unwrap();
        stream.set_write_timeout(timeout).unwrap();
    }
    let reader = BufReader::new(client_stream.try_clone().unwrap());
    thread::scope(|scope| {
        let server = scope.spawn(move || {
            let mut reader = BufReader::new(server_stream);
            peer_handshake(&mut reader);
            reply_peer_ping(&mut reader, 2);
        });
        let mut session = Session::new(LineTransport::new(reader, client_stream));
        session.initialize().unwrap();
        assert!(session.ping().unwrap().is_empty());
        session.close();
        server.join().unwrap();
    });
}

#[test]
fn session_eof_mid_ping_reply_poisons_without_replay() {
    let (client_stream, server_stream) = UnixStream::pair().unwrap();
    let timeout = Some(process::TIMEOUT);
    for stream in [&client_stream, &server_stream] {
        stream.set_read_timeout(timeout).unwrap();
        stream.set_write_timeout(timeout).unwrap();
    }
    let mut peer = BufReader::new(server_stream);
    write_server_frame(&mut peer, &init_reply(1, INIT_RESULT));
    peer.get_mut().write_all(&reply(2)).unwrap();
    peer.get_mut().flush().unwrap();
    peer.get_mut().shutdown(Shutdown::Write).unwrap();

    let reader = BufReader::new(client_stream.try_clone().unwrap());
    let mut session = Session::new(LineTransport::new(reader, client_stream));
    session.initialize().unwrap();
    assert_eq!(session.ping().unwrap_err(), PingError::Transport);
    assert_eq!(session.ping().unwrap_err(), PingError::Transport);
    drop(session);

    let mut wire = Vec::new();
    peer.by_ref()
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_to_end(&mut wire)
        .unwrap();
    assert!(wire.len() <= MAX_RESPONSE_BYTES);
    let mut expected = init_request(1);
    expected.push(b'\n');
    expected.extend_from_slice(INIT_NOTIFY);
    expected.push(b'\n');
    expected.extend_from_slice(&ping_request(2));
    expected.push(b'\n');
    assert_eq!(wire, expected);
}

#[test]
fn concurrent_unix_sessions_isolate_failure_and_restart_handshake_ids() {
    let timeout = Duration::from_secs(5);
    let pair = || {
        let (client, server) = UnixStream::pair().unwrap();
        for stream in [&client, &server] {
            stream.set_read_timeout(Some(timeout)).unwrap();
            stream.set_write_timeout(Some(timeout)).unwrap();
        }
        (client, server)
    };
    let (client_a, server_a) = pair();
    let (client_b, server_b) = pair();

    thread::scope(|scope| {
        let peer_a = scope.spawn(move || {
            let mut reader = BufReader::new(server_a);
            peer_handshake(&mut reader);
            reply_peer_ping(&mut reader, 2);
            reader
        });
        let peer_b = scope.spawn(move || {
            let mut reader = BufReader::new(server_b);
            peer_handshake(&mut reader);
            reply_peer_ping(&mut reader, 2);
            reply_peer_ping(&mut reader, 3);
        });
        let session_a = scope.spawn(move || {
            let reader = BufReader::new(client_a.try_clone().unwrap());
            let mut session = Session::new(LineTransport::new(reader, client_a));
            session.initialize().unwrap();
            assert!(session.ping().unwrap().is_empty());
            session
        });
        let session_b = scope.spawn(move || {
            let reader = BufReader::new(client_b.try_clone().unwrap());
            let mut session = Session::new(LineTransport::new(reader, client_b));
            session.initialize().unwrap();
            assert!(session.ping().unwrap().is_empty());
            session
        });

        let mut session_a = session_a.join().unwrap();
        let mut session_b = session_b.join().unwrap();
        drop(peer_a.join().unwrap());
        assert_eq!(session_a.ping().unwrap_err(), PingError::Transport);
        assert!(session_b.ping().unwrap().is_empty());
        peer_b.join().unwrap();
    });

    let (client, server) = pair();
    thread::scope(|scope| {
        let peer = scope.spawn(move || {
            let mut reader = BufReader::new(server);
            peer_handshake(&mut reader);
            reply_peer_ping(&mut reader, 2);
        });
        let reader = BufReader::new(client.try_clone().unwrap());
        let mut session = Session::new(LineTransport::new(reader, client));
        session.initialize().unwrap();
        assert!(session.ping().unwrap().is_empty());
        session.close();
        peer.join().unwrap();
    });
}

const PEER_INIT: &str = r#"IFS= read -r line || exit 11
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{},"serverInfo":{"name":"synthetic","version":"1"}}}'
printf '%s\n' "$1" >&2
IFS= read -r line || exit 12
IFS= read -r line || exit 13
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{}}'
while IFS= read -r line; do :; done
"#;

fn stdio_peer<F>(
    script: &str,
    arg: &str,
    timeout: Duration,
    callback: F,
) -> io::Result<stdio::Output>
where
    F: Send + for<'a> FnOnce(&mut stdio::StdioSession<'a>) -> Result<(), PingError>,
{
    let env = Environment::new()?;
    let mut command = env.command(Path::new("/bin/sh"));
    command.args(["-c", script, "peer", arg]);
    stdio::run(&mut command, timeout, callback)
}

#[test]
fn stdio_session_initializes_notifies_and_pings_with_stderr_and_eof() -> io::Result<()> {
    let output = stdio_peer(PEER_INIT, "server-ready", process::TIMEOUT, |session| {
        session.initialize()?;
        assert!(session.ping()?.is_empty());
        Ok(())
    })?;
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr == b"server-ready\n");
    Ok(())
}

#[test]
fn stdio_runs_are_isolated_across_repeats_and_threads() {
    thread::scope(|scope| {
        for worker in 0..4 {
            scope.spawn(move || {
                for round in 0..2 {
                    let marker = format!("{worker}-{round}");
                    let output = stdio_peer(PEER_INIT, &marker, process::TIMEOUT, |session| {
                        session.initialize()?;
                        assert!(session.ping()?.is_empty());
                        Ok(())
                    })
                    .unwrap();
                    assert_eq!(output.status.code(), Some(0));
                    assert!(output.stderr == format!("{marker}\n").into_bytes());
                }
            });
        }
    });
}

#[test]
fn stdio_deadline_covers_blocked_io_and_exit() {
    let partial = r#"printf '%s' '{"jsonrpc":"2.0"'
exec /bin/sleep 30
"#;
    let start = Instant::now();
    let error = stdio_peer(partial, "", Duration::from_millis(200), |session| {
        session.initialize()?;
        Ok(())
    })
    .err()
    .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < process::TIMEOUT);

    let start = Instant::now();
    let error = stdio_peer(
        "exec /bin/sleep 30 >&- 2>&-\n",
        "",
        Duration::from_millis(200),
        |_| Ok(()),
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < process::TIMEOUT);
}

#[test]
fn stdio_bounds_stderr_and_rejects_overflow() {
    let script = r#"printf '%0*d' "$1" 0 >&2
exec /bin/sleep 30
"#;
    let limit = (process::LIMIT + 1).to_string();
    let start = Instant::now();
    let error = stdio_peer(script, &limit, process::TIMEOUT, |_| Ok(()))
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(error.to_string(), "stderr limit exceeded");
    assert!(start.elapsed() < process::TIMEOUT);
}

#[test]
fn stdio_rejects_malformed_and_oversized_protocol_frames() {
    let malformed = r#"IFS= read -r line || exit 11
printf '%s\n' 'not-json'
exec /bin/sleep 30
"#;
    let oversized_script = r#"printf '%0*d' "$1" 0
exec /bin/sleep 30
"#;
    let oversized = (MAX_RESPONSE_BYTES + 1).to_string();
    for (script, arg, expected) in [
        (malformed, "", "invalid response envelope"),
        (oversized_script, oversized.as_str(), "transport failed"),
    ] {
        let start = Instant::now();
        let error = stdio_peer(script, arg, process::TIMEOUT, |session| {
            session.initialize()?;
            Ok(())
        })
        .err()
        .unwrap();
        assert_eq!(error.to_string(), expected);
        assert!(!error.to_string().contains("not-json"));
        assert!(start.elapsed() < process::TIMEOUT);
    }
}

#[test]
fn stdio_reports_spawn_and_protocol_child_failures() -> io::Result<()> {
    let env = Environment::new()?;
    let mut missing = env.command(&env.credentials().join("missing-peer"));
    let error = stdio::run(&mut missing, Duration::from_secs(1), |_| Ok(()))
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);

    let error = stdio_peer("exit 9\n", "", Duration::from_secs(1), |session| {
        session.initialize()?;
        Ok(())
    })
    .err()
    .unwrap();
    assert_eq!(error.to_string(), "transport failed");
    Ok(())
}

#[test]
fn stdio_returns_nonzero_status_after_stdin_eof() -> io::Result<()> {
    let script = r#"while IFS= read -r line; do :; done
printf '%s\n' "$1" >&2
exit 7
"#;
    let output = stdio_peer(script, "closed", Duration::from_secs(2), |_| Ok(()))?;
    assert_eq!(output.status.code(), Some(7));
    assert!(output.stderr == b"closed\n");
    Ok(())
}

#[test]
fn stdio_callback_panic_reaps_peer_before_joining_stderr() {
    let start = Instant::now();
    let result = std::panic::catch_unwind(|| {
        let _ = stdio_peer("exec /bin/sleep 30", "", process::TIMEOUT, |_| {
            panic!("synthetic callback failure")
        });
    });
    assert!(result.is_err());
    assert!(start.elapsed() < process::TIMEOUT);
}

use http_transport::{HttpTransport, Post, Response};

fn http_json(body: Vec<u8>, id: Option<&str>) -> Response {
    Response {
        status: 200,
        content_type: Some("application/json"),
        session_id: id.map(str::to_owned),
        body,
    }
}

fn http_accepted() -> Response {
    Response {
        status: 202,
        content_type: None,
        session_id: None,
        body: vec![],
    }
}

fn http_sse(body: Vec<u8>) -> Response {
    Response {
        status: 200,
        content_type: Some("text/event-stream"),
        session_id: None,
        body,
    }
}

type HttpPost = (Vec<u8>, Option<String>, Option<String>);

fn shared_http_transport(
    posts: &Rc<RefCell<Vec<HttpPost>>>,
    responses: &Rc<RefCell<VecDeque<Response>>>,
) -> HttpTransport<impl for<'a> FnMut(Post<'a>) -> io::Result<Response>> {
    let posts = Rc::clone(posts);
    let responses = Rc::clone(responses);
    HttpTransport::new(move |post| {
        posts.borrow_mut().push((
            post.body.to_vec(),
            post.session_id.map(str::to_owned),
            post.protocol_version.map(str::to_owned),
        ));
        responses
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected HTTP exchange"))
    })
}

fn sse_message(data: &[u8]) -> Vec<u8> {
    let mut body = b"data: ".to_vec();
    body.extend_from_slice(data);
    body.extend_from_slice(b"\n\n");
    body
}

#[test]
fn http_posts_keep_session_headers_isolated() {
    let long = "!~".repeat(128);
    let mut sessions = [Some(long.as_str()), None, Some("other")].map(|id| {
        let mut step = 0;
        Session::new(HttpTransport::new(move |post| {
            assert_eq!(post.content_type, "application/json");
            assert_eq!(post.accept, "application/json, text/event-stream");
            assert_eq!(post.protocol_version, (step > 0).then_some("2025-11-25"));
            assert_eq!(post.session_id, if step == 0 { None } else { id });
            step += 1;
            Ok(match step {
                1 => {
                    assert_eq!(post.body, init_request(1));
                    http_json(init_reply(1, INIT_RESULT), id)
                }
                2 => {
                    assert_eq!(post.body, INIT_NOTIFY);
                    http_accepted()
                }
                _ => {
                    assert_eq!(post.body, br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
                    http_json(reply(2), None)
                }
            })
        }))
    });
    for session in &mut sessions {
        session.initialize().unwrap();
    }
    for session in &mut sessions {
        assert!(session.ping().unwrap().is_empty());
    }
}

#[test]
fn http_rejects_invalid_initial_ids_and_notification_responses() {
    for id in ["", "a b", "a\r\nb", "é", "\x7f", &"x".repeat(257)] {
        let mut session = Session::new(HttpTransport::new(|post| {
            assert_eq!(post.body, init_request(1));
            Ok(http_json(init_reply(1, INIT_RESULT), Some(id)))
        }));
        assert_eq!(session.initialize(), Err(PingError::Transport));
    }
    for response in [
        Response {
            status: 200,
            ..http_accepted()
        },
        Response {
            body: vec![0],
            ..http_accepted()
        },
        Response {
            session_id: Some("late".into()),
            ..http_accepted()
        },
    ] {
        let mut responses = [http_json(init_reply(1, INIT_RESULT), None), response].into_iter();
        let mut session = Session::new(HttpTransport::new(|_| Ok(responses.next().unwrap())));
        assert_eq!(session.initialize(), Err(PingError::Transport));
        assert_eq!(session.ping(), Err(PingError::InvalidState));
    }
}

#[test]
fn http_sse_initializes_and_pings_with_framed_events() {
    let mut init = b"\xef\xbb\xbf: leading comment\r\nid: 7\ndata:\r\r".to_vec();
    init.extend_from_slice(b"event: message\r\n");
    init.extend_from_slice(b"data:  {\"jsonrpc\":\"2.0\",\r\n");
    init.extend_from_slice(b"data: \"id\":1,\"result\":");
    init.extend_from_slice(INIT_RESULT.as_bytes());
    init.extend_from_slice(b"}\r\n\r\n");
    let ping_body = sse_message(&reply(2));
    let mut step = 0;
    let mut session = Session::new(HttpTransport::new(move |post| {
        assert_eq!(post.content_type, "application/json");
        assert_eq!(post.accept, "application/json, text/event-stream");
        step += 1;
        Ok(match step {
            1 => {
                assert_eq!(post.body, init_request(1));
                assert_eq!(post.protocol_version, None);
                assert_eq!(post.session_id, None);
                Response {
                    session_id: Some("sse".into()),
                    ..http_sse(init.clone())
                }
            }
            2 => {
                assert_eq!(post.body, INIT_NOTIFY);
                assert_eq!(post.protocol_version, Some("2025-11-25"));
                assert_eq!(post.session_id, Some("sse"));
                http_accepted()
            }
            _ => {
                assert_eq!(post.body, ping_request(2));
                assert_eq!(post.protocol_version, Some("2025-11-25"));
                assert_eq!(post.session_id, Some("sse"));
                http_sse(ping_body.clone())
            }
        })
    }));
    session.initialize().unwrap();
    assert!(session.ping().unwrap().is_empty());
}

#[test]
fn http_sse_leaves_jsonrpc_validation_to_session() {
    let mut responses = [
        Ok(http_sse(sse_message(&init_reply(1, INIT_RESULT)))),
        Ok(http_accepted()),
        Ok(http_sse(sse_message(b"not json"))),
        Ok(http_sse(sse_message(
            b"{\"jsonrpc\":\"2.0\",\"id\":99,\"result\":{}}",
        ))),
        Ok(http_sse(sse_message(&reply(4)))),
    ]
    .into_iter();
    let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
    session.initialize().unwrap();
    assert_eq!(session.ping(), Err(PingError::InvalidResponse));
    assert_eq!(session.ping(), Err(PingError::IdMismatch));
    assert!(session.ping().unwrap().is_empty());

    let mut session = Session::new(HttpTransport::new(|_| {
        Ok(http_sse(sse_message(b"not json")))
    }));
    assert_eq!(session.initialize(), Err(PingError::InvalidResponse));
    assert_eq!(session.ping(), Err(PingError::InvalidState));
}

#[test]
fn http_sse_bounds_raw_body_before_decoding() {
    let mut exact = sse_message(&reply(2));
    exact.resize(MAX_RESPONSE_BYTES, b'c');
    let mut responses = [
        Ok(http_sse(sse_message(&init_reply(1, INIT_RESULT)))),
        Ok(http_accepted()),
        Ok(http_sse(exact)),
    ]
    .into_iter();
    let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
    session.initialize().unwrap();
    assert!(session.ping().unwrap().is_empty());

    let mut oversized = sse_message(&reply(2));
    oversized.resize(MAX_RESPONSE_BYTES + 1, b'c');
    let mut responses = [
        Ok(http_sse(sse_message(&init_reply(1, INIT_RESULT)))),
        Ok(http_accepted()),
        Ok(http_sse(oversized)),
    ]
    .into_iter();
    let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
    session.initialize().unwrap();
    assert_eq!(session.ping(), Err(PingError::Transport));
    assert_eq!(session.ping(), Err(PingError::Transport));
}

#[test]
fn http_sse_rejects_malformed_framing_and_poisons() {
    let valid = String::from_utf8(reply(2)).unwrap();
    let cases = [
        Vec::new(),
        b": comment\nid: 7\nevent: message\n\n".to_vec(),
        b"data:\n\n".to_vec(),
        b"event: custom\ndata: {}\n\n".to_vec(),
        format!("data: {valid}\n\ndata: {valid}\n\n").into_bytes(),
        format!("data: {valid}\n\nevent: custom\ndata: {valid}\n\n").into_bytes(),
        format!("data: {valid}\n").into_bytes(),
        format!("data: {valid}\n\ndata: partial\n").into_bytes(),
        format!("data: {valid}\n\ndata:\n\n").into_bytes(),
        b"data: \xff\n\n".to_vec(),
    ];
    for body in cases {
        let mut responses = [
            Ok(http_sse(sse_message(&init_reply(1, INIT_RESULT)))),
            Ok(http_accepted()),
            Ok(http_sse(body)),
        ]
        .into_iter();
        let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
        session.initialize().unwrap();
        assert_eq!(session.ping(), Err(PingError::Transport));
        assert_eq!(session.ping(), Err(PingError::Transport));
    }
}

#[test]
fn http_errors_are_terminal_and_redacted() {
    let valid = || http_json(reply(2), None);
    for response in [
        Ok(Response {
            status: 307,
            ..valid()
        }),
        Ok(Response {
            status: 404,
            ..valid()
        }),
        Ok(Response {
            content_type: Some("text/event-stream"),
            ..valid()
        }),
        Ok(Response {
            content_type: None,
            ..valid()
        }),
        Ok(http_json(reply(2), Some("changed"))),
        Ok(http_json(vec![0; MAX_RESPONSE_BYTES + 1], None)),
        Err(io::Error::other("private")),
    ] {
        let mut responses = [
            Ok(http_json(init_reply(1, INIT_RESULT), Some("first"))),
            Ok(http_accepted()),
            response,
        ]
        .into_iter();
        let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
        session.initialize().unwrap();
        assert_eq!(session.ping(), Err(PingError::Transport));
        assert_eq!(session.ping(), Err(PingError::Transport));
    }
    let mut transport = HttpTransport::new(|_| Err(io::Error::other("private")));
    assert_eq!(
        transport.request(&init_request(1)).unwrap_err().to_string(),
        "invalid HTTP exchange"
    );
}

#[test]
fn http_session_expiry_requires_explicit_fresh_reconnect() {
    let not_found = Response {
        status: 404,
        content_type: None,
        session_id: None,
        body: Vec::new(),
    };
    let responses = Rc::new(RefCell::new(VecDeque::from([
        http_json(init_reply(1, INIT_RESULT), Some("old")),
        http_accepted(),
        http_json(init_reply(1, INIT_RESULT), Some("steady")),
        http_accepted(),
        not_found,
        http_json(reply(2), None),
        http_json(init_reply(1, INIT_RESULT), Some("new")),
        http_accepted(),
        http_json(reply(2), None),
    ])));
    let posts = Rc::new(RefCell::new(Vec::new()));

    let mut expired = Session::new(shared_http_transport(&posts, &responses));
    let mut steady = Session::new(shared_http_transport(&posts, &responses));
    expired.initialize().unwrap();
    steady.initialize().unwrap();
    assert!(!expired.transport().session_expired());
    assert!(!steady.transport().session_expired());

    assert_eq!(expired.ping(), Err(PingError::Transport));
    assert!(expired.transport().session_expired());
    assert_eq!(posts.borrow().len(), 5);
    assert_eq!(expired.ping(), Err(PingError::Transport));
    assert_eq!(posts.borrow().len(), 5);

    assert!(steady.ping().unwrap().is_empty());
    assert!(!steady.transport().session_expired());

    let mut fresh = Session::new(shared_http_transport(&posts, &responses));
    fresh.initialize().unwrap();
    assert!(!fresh.transport().session_expired());
    assert!(fresh.ping().unwrap().is_empty());
    assert!(expired.transport().session_expired());

    let expected = vec![
        (init_request(1), None, None),
        (
            INIT_NOTIFY.to_vec(),
            Some("old".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
        (init_request(1), None, None),
        (
            INIT_NOTIFY.to_vec(),
            Some("steady".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
        (
            ping_request(2),
            Some("old".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
        (
            ping_request(2),
            Some("steady".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
        (init_request(1), None, None),
        (
            INIT_NOTIFY.to_vec(),
            Some("new".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
        (
            ping_request(2),
            Some("new".to_owned()),
            Some("2025-11-25".to_owned()),
        ),
    ];
    assert_eq!(posts.borrow().as_slice(), expected.as_slice());
}

#[test]
fn http_404_without_id_and_other_errors_are_not_expiry() {
    let not_found = Response {
        status: 404,
        content_type: None,
        session_id: None,
        body: Vec::new(),
    };
    let mut responses = [
        http_json(init_reply(1, INIT_RESULT), None),
        http_accepted(),
        not_found,
    ]
    .into_iter();
    let mut session = Session::new(HttpTransport::new(|post| {
        assert_eq!(post.session_id, None);
        Ok(responses.next().unwrap())
    }));
    session.initialize().unwrap();
    assert_eq!(session.ping(), Err(PingError::Transport));
    assert!(!session.transport().session_expired());
    assert_eq!(session.ping(), Err(PingError::Transport));

    for response in [
        Ok(Response {
            status: 500,
            ..http_json(reply(2), None)
        }),
        Ok(Response {
            status: 307,
            ..http_json(reply(2), None)
        }),
        Err(io::Error::other("private")),
    ] {
        let mut responses = [
            Ok(http_json(init_reply(1, INIT_RESULT), Some("first"))),
            Ok(http_accepted()),
            response,
        ]
        .into_iter();
        let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
        session.initialize().unwrap();
        assert_eq!(session.ping(), Err(PingError::Transport));
        assert!(!session.transport().session_expired());
        assert_eq!(session.ping(), Err(PingError::Transport));
    }
}

#[test]
fn http_initialized_404_expires_session_without_replay() {
    let responses = || {
        Rc::new(RefCell::new(VecDeque::from([
            http_json(init_reply(1, INIT_RESULT), Some("synthetic-id")),
            Response {
                status: 404,
                body: b"synthetic-body".to_vec(),
                ..http_accepted()
            },
        ])))
    };
    let posts = Rc::new(RefCell::new(Vec::new()));
    let mut session = Session::new(shared_http_transport(&posts, &responses()));
    assert_eq!(session.initialize(), Err(PingError::Transport));
    assert!(session.transport().session_expired());
    assert_eq!(session.initialize(), Err(PingError::InvalidState));
    assert_eq!(session.ping(), Err(PingError::InvalidState));
    let posts = posts.borrow();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0], (init_request(1), None, None));
    assert_eq!(posts[1].0, INIT_NOTIFY);
    assert_eq!(posts[1].1.as_deref(), Some("synthetic-id"));

    // Check redaction before Session maps the I/O error to PingError.
    let mut transport = shared_http_transport(&Rc::default(), &responses());
    transport.request(&init_request(1)).unwrap();
    assert_eq!(
        transport.notify(INIT_NOTIFY).unwrap_err().to_string(),
        "invalid HTTP exchange"
    );
}

#[test]
fn concurrent_http_sessions_isolate_expiry_and_ids() {
    let (steady_tx, steady_rx) = sync_channel(2);
    let (expired_tx, expired_rx) = sync_channel(2);

    thread::scope(|scope| {
        let steady = scope.spawn(move || {
            let responses = Rc::new(RefCell::new(VecDeque::from([
                http_json(init_reply(1, INIT_RESULT), Some("steady")),
                http_accepted(),
                http_json(reply(2), None),
                http_json(reply(3), None),
            ])));
            let posts = Rc::new(RefCell::new(Vec::new()));
            let mut session = Session::new(shared_http_transport(&posts, &responses));
            session.initialize().unwrap();
            assert!(!session.transport().session_expired());
            steady_tx.try_send(()).unwrap();
            expired_rx.recv_timeout(process::TIMEOUT).unwrap();

            assert!(session.ping().unwrap().is_empty());
            assert!(!session.transport().session_expired());
            steady_tx.try_send(()).unwrap();
            expired_rx.recv_timeout(process::TIMEOUT).unwrap();

            assert!(session.ping().unwrap().is_empty());
            assert!(!session.transport().session_expired());
            let expected = vec![
                (init_request(1), None, None),
                (
                    INIT_NOTIFY.to_vec(),
                    Some("steady".to_owned()),
                    Some("2025-11-25".to_owned()),
                ),
                (
                    ping_request(2),
                    Some("steady".to_owned()),
                    Some("2025-11-25".to_owned()),
                ),
                (
                    ping_request(3),
                    Some("steady".to_owned()),
                    Some("2025-11-25".to_owned()),
                ),
            ];
            assert_eq!(posts.borrow().as_slice(), expected.as_slice());
        });

        let expired = scope.spawn(move || {
            let responses = Rc::new(RefCell::new(VecDeque::from([
                http_json(init_reply(1, INIT_RESULT), Some("expired")),
                http_accepted(),
                Response {
                    status: 404,
                    content_type: None,
                    session_id: None,
                    body: Vec::new(),
                },
            ])));
            let posts = Rc::new(RefCell::new(Vec::new()));
            let mut session = Session::new(shared_http_transport(&posts, &responses));
            session.initialize().unwrap();
            assert!(!session.transport().session_expired());
            expired_tx.try_send(()).unwrap();
            steady_rx.recv_timeout(process::TIMEOUT).unwrap();

            steady_rx.recv_timeout(process::TIMEOUT).unwrap();
            assert_eq!(session.ping(), Err(PingError::Transport));
            assert!(session.transport().session_expired());
            expired_tx.try_send(()).unwrap();

            assert_eq!(session.ping(), Err(PingError::Transport));
            let expected = vec![
                (init_request(1), None, None),
                (
                    INIT_NOTIFY.to_vec(),
                    Some("expired".to_owned()),
                    Some("2025-11-25".to_owned()),
                ),
                (
                    ping_request(2),
                    Some("expired".to_owned()),
                    Some("2025-11-25".to_owned()),
                ),
            ];
            assert_eq!(posts.borrow().as_slice(), expected.as_slice());
        });

        steady.join().unwrap();
        expired.join().unwrap();
    });
}

#[test]
fn http_sse_joins_data_lines_with_newline_inside_json_string() {
    // Concatenating without a newline would produce a valid ping response.
    let mut responses = [
        Ok(http_json(init_reply(1, INIT_RESULT), None)),
        Ok(http_accepted()),
        Ok(http_sse(
            b"data: {\"jsonrpc\":\"2.\ndata: 0\",\"id\":2,\"result\":{}}\n\n".to_vec(),
        )),
        Ok(http_sse(sse_message(&reply(3)))),
    ]
    .into_iter();
    let mut session = Session::new(HttpTransport::new(|_| responses.next().unwrap()));
    session.initialize().unwrap();
    assert_eq!(session.ping(), Err(PingError::InvalidResponse));
    assert!(session.ping().unwrap().is_empty());
}

#[test]
fn http_session_expiry_reconnect_example() {
    // BEGIN http-session-expiry-example
    let not_found = Response {
        status: 404,
        content_type: None,
        session_id: None,
        body: Vec::new(),
    };
    let responses = Rc::new(RefCell::new(VecDeque::from([
        http_json(init_reply(1, INIT_RESULT), Some("old-id")),
        http_accepted(),
        not_found,
        http_json(init_reply(1, INIT_RESULT), Some("fresh-id")),
        http_accepted(),
        http_json(reply(2), None),
    ])));
    let posts = Rc::new(RefCell::new(Vec::new()));

    let mut expired = Session::new(shared_http_transport(&posts, &responses));
    expired.initialize().unwrap();
    assert_eq!(expired.ping(), Err(PingError::Transport));
    assert!(expired.transport().session_expired());
    let before = posts.borrow().len();
    assert_eq!(expired.ping(), Err(PingError::Transport));
    assert_eq!(posts.borrow().len(), before); // no replay after expiry

    let mut fresh = Session::new(shared_http_transport(&posts, &responses));
    fresh.initialize().unwrap();
    assert!(!fresh.transport().session_expired());
    assert!(fresh.ping().unwrap().is_empty());
    assert!(expired.transport().session_expired());

    let posts = posts.borrow();
    assert_eq!(posts.len(), 6);
    assert_eq!(posts[0].1.as_deref(), None); // expired initialize
    assert_eq!(posts[1].1.as_deref(), Some("old-id")); // expired notification
    assert_eq!(posts[2].1.as_deref(), Some("old-id")); // expired ping
    assert_eq!(posts[3].1.as_deref(), None); // fresh initialize
    assert_eq!(posts[4].1.as_deref(), Some("fresh-id")); // fresh notification
    assert_eq!(posts[5].1.as_deref(), Some("fresh-id"));
    // END http-session-expiry-example
}

#[test]
fn http_session_expiry_reconnect_example_matches_guide() {
    let begin = concat!("// BEGIN ", "http-session-expiry-example");
    let end = concat!("// END ", "http-session-expiry-example");
    let source_lines: Vec<_> = include_str!("mcp_client.rs").lines().collect();
    let guide_lines: Vec<_> = include_str!("../docs/testing/process.md").lines().collect();

    let unique_line = |lines: &[&str], needle: &str, kind: &str| {
        let mut matches = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.trim() == needle);
        let (index, _) = matches
            .next()
            .unwrap_or_else(|| panic!("missing {kind} {needle}"));
        assert!(matches.next().is_none(), "duplicate {kind} {needle}");
        index
    };
    let start = unique_line(&source_lines, begin, "marker");
    let stop = unique_line(&source_lines, end, "marker");
    assert!(start < stop, "end marker precedes begin marker");
    let body: Vec<_> = source_lines[start + 1..stop]
        .iter()
        .map(|line| {
            if line.is_empty() {
                line
            } else {
                line.strip_prefix("    ")
                    .unwrap_or_else(|| panic!("body must be indented one level: {line:?}"))
            }
        })
        .collect();

    let fence = "```rust http-session-expiry-example";
    let open = unique_line(&guide_lines, fence, "fence");
    let close = guide_lines
        .iter()
        .enumerate()
        .skip(open + 1)
        .find(|(_, line)| **line == "```")
        .map(|(index, _)| index)
        .unwrap_or_else(|| panic!("missing closing fence after {fence}"));
    let expected = &guide_lines[open + 1..close];
    assert_eq!(
        body.as_slice(),
        expected,
        "guide example drifted from marked test body"
    );
}
