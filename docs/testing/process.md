# Subprocess tests

Run `cargo test --locked --test process --test smoke` on Linux or macOS.
Import both modules as in `tests/smoke.rs`. For a new CLI scenario, call
the Cargo-built binary from a test returning `std::io::Result<()>`.

```rust
let output = process::binary(&["unexpected"])?;
assert!(!output.status.success());
assert!(output.stdout.is_empty());
assert!(output.stderr.starts_with(b"Usage:"));
```

Each call creates a fresh [Environment](environment.md) and closes stdin.
For custom fixtures, keep the environment alive while calling
`process::run(&mut command, process::TIMEOUT)` on an absolute executable
prepared with `Environment::command`. Use only synthetic inputs. Avoid
printing captured bytes on assertion failures.

Two readers drain stdout and stderr independently. Each accepts up to
256 KiB. One extra byte yields `InvalidData` naming the stream. A single
monotonic five-second default budget covers both reads and process exit.
Timeout yields `TimedOut`. Nonzero exits return the status and both streams.

Use direct children only. The guard kills and reaps the child on early
return or unwind before joining readers. Descendants holding inherited
pipes could prevent EOF and stall cleanup. As in `tests/process.rs`, use
shell builtins or replace the shell with `exec` for a synthetic peer.

## Bidirectional stdio sessions

`tests/common/stdio.rs` drives a synthetic peer over newline-delimited
stdout/stdin for an MCP session callback. Import `environment`, `process`
and `stdio` as in `tests/mcp_client.rs`, and build commands through
`Environment`.

```rust
let env = Environment::new()?;
let mut command = env.command(Path::new("/bin/sh"));
command.args(["-c", script, "peer"]);
let output = stdio::run(&mut command, process::TIMEOUT, |session| {
    session.initialize()?;
    session.ping()?;
    Ok(())
})?;
assert_eq!(output.status.code(), Some(0));
assert!(output.stderr == b"server-ready\n");
```

The callback receives a mutable `Session` over borrowed child stdin/stdout
pipes and returns `Result<(), PingError>`. Stdout is reserved for framed
protocol traffic. The driver does not return raw stdout. The driver returns exit status
and bounded stderr separately. Stderr capture runs concurrently and accepts
at most `process::LIMIT` bytes; overflow yields `InvalidData`. Callback
errors surface as payload-free `io::Error` values.

One monotonic budget starts before spawn and covers callback I/O, stderr
capture and exit. The driver cannot interrupt the spawn call itself.
Stdin is dropped after the callback, including on error, so a peer that
waits for EOF can exit. On error, timeout, overflow or panic the guard
kills and reaps the direct child before joining the session and stderr
threads, unblocking reads and writes. Completion is signalled even during
unwind so the driver never waits on a panicked callback.

Use trusted, bounded callbacks that block only on the session pipes. As with one-shot runs, direct children
must not pass inherited pipes to descendants, or cleanup can still stall.
Use `/bin/sh` builtins or `exec` replacement through `Environment` for
synthetic peers.

## Synthetic Streamable HTTP sessions

`tests/common/http_transport.rs` is an in-memory POST fixture for the JSON and
`text/event-stream` subset of Streamable HTTP, not live networking. It exercises
no sockets, TLS, authentication, streaming reconnect or cross-process state.
Non-notification replies must be HTTP 200 and are capped at
`MAX_RESPONSE_BYTES` (256 KiB) on the raw body before JSON or SSE handling.
Notification replies must be empty HTTP 202 responses. The fixture mirrors the
framing, status and session-ID bounds described in
[the README](../../README.md).

Create a fresh `Session` with its own `HttpTransport` per client. Any HTTP
transport exchange error marks that `HttpTransport` failed and stops further
POSTs, including replay attempts; this covers exchange closure failures,
unexpected status or content type, oversized reply bodies, malformed SSE
framing, invalid session IDs and non-empty or non-202 notification replies.
Only an HTTP 404 on a request that carried an outgoing session ID clears that
ID and marks `session_expired()` true; a 404 without an outgoing session ID or
any other exchange error does not mark expiry, though it still stops further
POSTs. Recovery from a failed transport requires a fresh `Session` and a fresh
`HttpTransport`, followed by `initialize()`. These transport-exchange rules do
not cover `Session` JSON-RPC validation errors such as `InvalidResponse` or
`IdMismatch`; those consume request IDs and follow the session state rules
instead.

The uniquely marked fence below is the body of
`http_session_expiry_reconnect_example` in `tests/mcp_client.rs`, using its
local imports and helpers (`Session`, `Response`, `Rc`, `RefCell`, `VecDeque`,
`shared_http_transport`, `http_json`, `http_accepted`, `init_reply`,
`INIT_RESULT`, `reply` and `PingError`). Run that existing test with
`cargo test --offline --locked --test mcp_client http_session_expiry_reconnect_example`,
or run all HTTP client tests with
`cargo test --offline --locked --test mcp_client`.

Keep this fence synchronized with the test body between the `BEGIN` and `END`
marker comments: `http_session_expiry_reconnect_example_matches_guide` compares
the dedented body with this fence and fails on missing delimiters or drift.

```rust http-session-expiry-example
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
```
