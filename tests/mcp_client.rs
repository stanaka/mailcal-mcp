#[path = "common/mcp_client.rs"]
mod mcp_client;

use mcp_client::{PingClient, PingError, MAX_RESPONSE_BYTES};
use serde_json::{json, Value};
use std::io;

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
