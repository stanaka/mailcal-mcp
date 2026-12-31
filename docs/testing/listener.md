# Loopback TCP peers

Run `cargo test --locked --test listener` on a host that permits local TCP
listeners. Each successful bind returns a ready listener on 127.0.0.1 with
an OS-assigned port. Give the client only `ready_addr()`. Keep the listener
alive until accept so another process cannot claim the port between steps.
No startup delay or probe connection is needed.

From a top-level integration test, a one-connection peer can start like this.

```rust
#[path = "common/listener.rs"]
pub mod listener;

use listener::LoopbackListener;
use std::{io, net::TcpStream, time::Duration};

fn accept_peer(listener: LoopbackListener) -> io::Result<TcpStream> {
    listener.accept(Duration::from_secs(3))
}
```

Bind before starting the client. Move the listener into a scoped thread
running the peer and use `TcpStream::connect_timeout` on the client side.
Join the peer and check its result. Returning from `accept_peer` drops the
listener even on error. The returned stream closes separately when dropped.
For multiple connections, borrow the listener and limit the number of accepts.

For a TLS peer, use the test-only helpers in `tests/common/tls.rs`. Generate
an ephemeral in-memory `localhost` certificate with `rcgen` and place its
PKCS#8 signing key in `PrivatePkcs8KeyDer`. Configure both server and client
with `builder_with_provider` using the `ring` `default_provider` and
`with_safe_default_protocol_versions`; avoid global crypto-provider changes.
Build an empty `RootCertStore` containing only the exact test server
certificate for the client. Keep identity verification enabled and avoid
verifier overrides, system trust, disk keys, and real data. The helper uses no
client authentication and keeps all identities private to the test process.

## Scripted loopback peers

`tests/common/script.rs` wraps `LoopbackListener` streams for reusable scripted
peers. Declare `common/listener.rs` as `listener` before `common/script.rs` as
`script`. The latter uses `crate::listener::LoopbackListener`.

```rust
use script::{run, DeadlineStream, Step::{Expect, Send}};

let mut peer = DeadlineStream::accept(&listener, Duration::from_secs(3))?;
run(&mut peer, &[Send(b"* OK ready\r\n"), Expect(b"a1 LOGIN alice synthetic\r\n")])
```

`DeadlineStream` owns the `TcpStream` and exposes no raw socket. One monotonic
deadline covers accept (including time waiting to accept) or connect and every
blocking read, write, and flush by resetting both socket timeouts to the
remaining budget before each operation. Use `DeadlineStream::connect(&listener, timeout)` for the local client.
Dropping the stream closes the connection on
success or failure.

`run` accepts any `Read + Write`, including the test TLS streams. Borrowed
`Expect` and `Send` steps omit `Debug`. Sends flush and expectations match exact
bytes with a fixed 1 KiB scratch buffer, failing closed on missing data,
mismatch, timeout, or IO errors. More than 128 steps or 1 MiB of aggregate
bytes fails before any IO. Errors carry fixed text with no payload or
underlying OS details.

The runner handles one synchronous stream with in-memory expectations.
Each `Expect` step checks only the expected prefix of the incoming stream:
it reads exactly the requested bytes and does not exclude trailing bytes
after them. Extra bytes remain unread for later steps. To reject trailing
bytes, extend the peer script after the expected request with a bounded read
past the expected prefix and require EOF, or compare the complete exchange
byte-for-byte as `noop_peer` and `received_marker` do. Run
`cargo test --locked --test script`. Use synthetic data, scoped threads,
client timeouts, and joined peers.

For an ambiguous IMAP APPEND, see `disconnect_after_append` in
`tests/script.rs`. The peer starts preauthenticated, prompts for the literal,
checks the synthetic message and its separate command terminator, then closes
before the tagged result. The client checks for EOF and joins the peer so a
script mismatch cannot masquerade as the intended disconnect. To model a
confirmed append, add a tagged OK after the terminator and expect it on the
client before EOF. Retry policy belongs in production client tests.

For IMAP LIST, use `exchange_list_reply` in `tests/script.rs`. The peer
sends PREAUTH, checks the tagged LIST request, sends one untagged response
and closes before tagged completion. The smoke test checks the exact bytes
and EOF for an unterminated quoted mailbox and a well-formed long LIST line.
The long line exceeds a synthetic 8192-byte threshold while the entire script
fits within `MAX_BYTES`. Production clients define their own limits.

To exercise another response, pass its synthetic wire bytes to
`exchange_list_reply`. Keep assertions free of message content.

For TLS, run `rustls` `complete_io` over a `DeadlineStream` on both scoped,
joined sides so the same `WAIT` budget covers handshake and script. Wrap each
completed connection and stream in `StreamOwned`, pass it to the same `run`
API for scripted greeting and command steps, and flush before dropping. Keep
both sides alive until their scripts finish so an early close cannot race with
a peer write or read. The positive loopback smoke test covers a scripted
greeting and command through this path.

For negative TLS tests, assert the client fails specifically with
`rustls::Error::InvalidCertificate` by downcasting the inner error of the
`io::Error` returned from `complete_io`. Use `wrong.invalid` to expect
`NotValidForNameContext`, and trust an unrelated ephemeral certificate to
expect `UnknownIssuer` or `BadSignature`. Do not accept an arbitrary IO error
as proof of rejection. Keep TLS helper code in `tests/common/tls.rs`; production
clients use their own trust configuration.

For an IMAP NOOP retry, `noop_peer` and `noop_smoke` in `tests/script.rs`
send a PREAUTH greeting and tagged NO to `a1 NOOP`, expect `a2 NOOP` only if
the client retries, and answer OK. The peer reads complete wire commands
through clean EOF and returns the observed retry count. Missing or partial
commands, wrong tags or commands, and bytes beyond the second attempt fail
with sanitized `ScriptError` values. The smoke cases cover zero and one retry
over loopback with scoped joined threads and a fixed deadline. In-memory
tests cover malformed inputs. The peer checks one byte at a time so a
short wrong command fails without waiting for the client to close.
Retry policy belongs in production client tests.

## CalDAV redirect smoke fixture

`caldav_redirect_fixture` in `tests/script.rs` binds two loopback origins on
different ports. The first checks a `PROPFIND /.well-known/caldav` request
with a synthetic authorization marker and returns a 307 redirect to the
second origin. The client checks the absolute `Location` and explicitly
sends `PROPFIND /dav/`, then closes so the peer can check for trailing bytes.

The second peer independently matches two exact request forms and reports
only whether it saw the marker. A positive control deliberately forwards
the marker. The other case omits it. To add a form, update the bounded
reader and its malformed-input cases alongside the client request builder.
Use only synthetic data. Production redirect policy belongs in client tests.

`caldav_principal_discovery_fixture` in `tests/script.rs` serves a synthetic
`Depth: 0` PROPFIND for a principal with the existing fixture authorization
marker and an explicit `calendar-home-set` property request. Its peer checks
the expected request prefix through `run` and returns a deterministic 207
Multi-Status body with DAV and CalDAV namespaces and principal and
calendar-home-set hrefs. The client independently checks framing,
Content-Length, exact body and EOF with bounded reads. The fixture returns
both client and peer results, so the success and wrong-`Depth` loopback tests
observe both errors. In-memory tests cover truncated, trailing-byte, wrong
`Content-Length`, wrong-href and 4096/4097-byte response rejection without
exposing payloads. Use only synthetic data. Production CalDAV parsing belongs
in client tests.
