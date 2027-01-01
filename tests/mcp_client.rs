#[path = "common/mcp_client.rs"]
mod mcp_client;

use mcp_client::{PingClient, PingError, Session, Transport, MAX_RESPONSE_BYTES};
use serde_json::{json, Value};
use std::{collections::VecDeque, io};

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
