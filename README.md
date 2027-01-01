# mailcal-mcp

A stateless Rust binary for a planned IMAP and CalDAV MCP server, licensed under MIT.
The bootstrap supports `--version` only. It needs no accounts, database or services.

## Local checks

Install stable Rust with Cargo, rustfmt and Clippy, GNU Make and Node.js 22+
(for the dependency-free workflow tests). With rustup, use
`rustup component add rustfmt clippy`.

- `make test` runs locked Rust tests, including real binary smoke tests, and synthetic PR events.
- `make e2e` runs the binary smoke, startup, subprocess, Unix socket, loopback
  listener, scripted IMAP and CalDAV tests, and the MCP ping client suite.
  These suites also run in `make test`. They need no accounts, Docker or
  external services. If your default Cargo predates Rust 2024, use
  `rustup run stable make e2e` with an up-to-date stable toolchain.
- `make check` checks formatting, runs Clippy with warnings denied, calls
  `make test` and builds the locked release binary. PR CI runs this same target.
- For just the binary run `cargo build --release --locked`, then
  `./target/release/mailcal-mcp --version`.

### Extending the end-to-end tests

The smoke tests launch the current binary. Until MCP transports land, synthetic
clients exercise the local protocol peers separately. For each new session,
create a fresh [test environment](docs/testing/environment.md), use a
[unique socket](docs/testing/socket.md) or an ephemeral
[loopback listener](docs/testing/listener.md), and bound the
[child process](docs/testing/process.md) lifetime. Run sessions concurrently
and check that each receives only its own replies and diagnostics.

The [test client](tests/common/mcp_client.rs) exercises the
[MCP 2025-11-25 lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)
with a [synthetic adapter](tests/mcp_client.rs). Create a fresh `Session` per
connection. Call `initialize()` to validate the server reply and send
`notifications/initialized` before calling `ping()`. A failed handshake or
local `close()` ends the session. The adapter owns framing, deadlines and
disconnect, and must bound reads to 256 KiB before returning a response.

For stdio or Unix streams, use the test-only
[`LineTransport`](tests/common/line_transport.rs). It writes and flushes one
LF-terminated message per call, accepts LF or CRLF replies and refuses further
operations after a framing or I/O error. The caller must supply deadline-bound streams or
supervised pipes so reads and writes cannot block indefinitely.

For synthetic Streamable HTTP tests, pass an in-memory POST handler to
[`HttpTransport::new`](tests/common/http_transport.rs) and wrap it in a fresh
`Session` per client. The handler supplies parsed fields and a body capped at
256 KiB before decoding. `application/json` replies pass through unchanged.
`text/event-stream` replies must be strict UTF-8 with an optional leading BOM
and CR, LF or CRLF line endings. The fixture ignores comments and unknown
fields, splits each field at its first colon and strips one optional leading
space, joins multiline `data` values with newlines and dispatches on blank
lines. Empty `data` priming may precede exactly one nonempty default or
`message` event. Missing, duplicate or custom data events and unfinished data
are rejected, even after a valid event. JSON-RPC validation stays in `Session`.
Notifications require status 202 and an empty body, session IDs are limited to
256 visible ASCII bytes, and redirects are rejected. Network I/O,
authentication, transport-level SSE streaming and reconnection remain future
work.

Session isolation and explicit fresh reconnect after expiry are covered in
[the Streamable HTTP process notes](docs/testing/process.md#synthetic-streamable-http-sessions).

For example, add a scripted IMAP exchange to `tests/script.rs` and run
`make e2e`. For a new integration test file, add its `--test` selector to
the target. PR CI already discovers all integration tests through `make check`.

## Pull requests

Use a Conventional Commit title such as `feat(mail): list folders` and reference the issue.
Count additions plus deletions across the entire PR, including hand-written tests.
Commit size is advisory (prefer 50–150 lines, soft limit 250).
Exclude files named `Cargo.lock`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`
or `*.generated.<extension>`, and trees under `generated/`, `vendor/` or
`fixtures/large/` at any depth. Incomplete file listings fail the check.

| Repository label | Counted lines |
| --- | --- |
| size/XS | 0–50 |
| size/S | 51–200 |
| size/M | 201–400 |
| size/L | 401–800 |
| size/XL | 801+ |

Explain changes over 400 lines. Above 800, include a nonempty
`## Size justification` section in the description. Editing the description reruns
checks without another commit. Size exceptions need no human approval.

Require successful `check` and `metadata / policy` jobs, applicable security
checks and independent review of sensitive changes before squash merging.
See #18 for review guidance, #19 for planned integration tests and #20 for security checks.

The read-only PR jobs run separately from the base-branch labeler. The latter
needs the five labels above to exist and uses only the pull request API permission
to read metadata and update labels. It runs on open, reopen, new commits and edits
once the workflow is on the base branch. Never check out PR code in that job.
