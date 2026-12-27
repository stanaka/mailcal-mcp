# Security model

This is the v1 design under #1, #20 and #28. The bootstrap binary supports
only `--version`. The controls below are requirements for future features.
See [verification](#verification) for the checks available today.

## Assets and authority

Protect upstream passwords, the HTTP bearer token, account names and addresses,
mail and attachments, drafts, events, attendees and locations. Folder names,
counts, identifiers, free time and even the existence of a match can reveal
private information. Protect mailbox state, calendar integrity, session isolation,
service capacity, local files, build artifacts and publishing credentials too.

The operator controls the host, configuration, credential directory and who can
connect. One stateless process serves one account per enabled service over one
transport. All admitted clients share that instance's authority. Use separate
instances for different access policies. Keep no database, persistent index or
background sync. The agent interprets content and composes drafts. The server
enforces policy and performs only these operations through typed MCP tools.

- **Mail** — list folders and configured sender identities, search one folder
  at a time and retrieve messages. Preserve unread flags even for previews.
  Default to Inbox with previews off. Return attachment metadata only.
- **Optional writes** — create a new plain-text draft, reply or forward for
  human review. Never send, use SMTP, or edit or delete existing messages.
- **Calendar** — list calendars, search and read events, merge busy intervals
  and compute available slots. Never write to CalDAV.

## Trust boundaries and failure handling

### Credential files and upstream destinations

The deployment decrypts and mounts secret files. Accept credential names only.
Select the explicit directory, then `CREDENTIALS_DIRECTORY`, then `/run/secrets`
by precedence. Validate names and containment at file access, including symlinks.
Fail startup on missing, empty, invalid or escaping required credentials.
Keep values out of TOML, environment variables, arguments, persistent storage
by the server, diagnostics and MCP responses.

Use shared or separate passwords only for the corresponding enabled services.
Verify TLS certificates and hostnames for iCloud defaults and explicit endpoints.
Check each discovery target (including CalDAV principal and calendar home) and
every redirect against trusted service destinations before sending credentials.
Reject downgrades and unknown origins. A valid certificate alone cannot authorize
a new destination. Never forward the MCP bearer token upstream.

### Client to transport

- **stdio** — the owning client controls the pipes. Reserve stdout for MCP.
- **Streamable HTTP** — default to loopback. Non-loopback binding requires
  explicit configuration and either a trusted network restricted to authorized
  clients or a TLS boundary that authenticates clients and prevents direct
  access to the backend. Bearer authentication remains optional. Without it,
  anyone who can reach the listener can read permitted data and create drafts
  if enabled, including remote clients on exposed interfaces.
  Validate Host against allowed authorities and reject untrusted Origin values
  even with a valid token. When enabled, load the bearer token from its credential
  file and reject missing or invalid tokens on every request using constant-time
  comparison. Allow local non-browser probes without Origin only under the same
  rules. Missing Origin never waives authentication.
- **Unix stream** — use newline-delimited stdio framing without HTTP. Bind only
  in a restricted parent directory. Enforce the configured socket permissions
  (default `0660`) from creation, with no permissive window. Verify ownership
  and staleness before removal. Preserve live listeners, replacements and
  unrelated files. Clean up only the instance's own socket.

Isolate session state and responses across concurrent connections. If using
session IDs, generate an unpredictable ID per session, invalidate it on teardown
and never accept it in place of authentication. Bound frames,
sessions, in-flight work and waits. Release resources on disconnect and shutdown.
Local health checks initialize and ping without redirects or upstream access.
Use the owner's pipes for stdio. Separate upstream verification authenticates
read-only without enumerating data.

### Untrusted arguments and content

Expose and dispatch only enabled tools through one registry. Validate typed
arguments and encode protocol fields safely. Never accept raw protocol commands.
Treat mail, attachments and calendar data as potential indirect prompt injection.
Never execute embedded instructions or load external resources, including during
HTML fallback and XML parsing.

Bound network bytes and time, redirects, parser nesting, decoded MIME and text,
XML and iCalendar input, time ranges, recurrence expansion, pages and output.
Handle malformed or excessive input without panics or unbounded retries.
Report truncation or failure explicitly. Keep raw protocol errors, authorization
headers and private data out of logs and errors. Return requested private content
only in authorized results.

### References and derived data

Omitted folder or calendar allowlists allow all. Empty lists deny all. Fail
closed on invalid policy. Intersect absolute bounds with rolling mail history
and calendar past/future windows at the current time. Use IMAP internal receipt
time, never the sender's Date header. Check each calendar occurrence individually.

Opaque versioned IDs and stateless query-bound cursors confer no authority.
Strictly validate size, version, type, fields and canonical encoding before use.
Reject stale references and mismatched queries. Recheck current policy for
discovery, counts, searches, direct reads, every page, reply and forward sources
and derived results. Filter before aggregation. Keep denied resources and
out-of-window series details out of results and errors.

Use half-open ranges, IANA zones and date-only all-day values. Account for DST,
exclusions, moved occurrences and cancellations consistently across reads and
availability. Reject free/busy and slot requests outside policy or with incomplete
coverage. An unavailable calendar or truncated expansion cannot establish free time.

### Draft side effects

Require explicit creation permission and a configured sender. Validate headers,
including source-derived fields, against injection. Exclude all own addresses
from computed reply-all recipients. Forward attachments only when the caller
explicitly requests their inclusion and the source remains accessible.

Creation grants no Drafts read access and vice versa. Internally resolve only
the configured or special-use Drafts destination for APPEND. Fail before writing
if ambiguous or missing. If reads are denied, suppress folder names, counts,
APPENDUID and message IDs even on success or failure.

Mark APPEND non-idempotent and set the draft flag. Confirmation without a UID
still succeeds. Distinguish rejection from lost confirmation. Return
`draft_status_unknown` on uncertainty and never retry automatically or advise
a blind retry. Ask the user to check Drafts in their mail client before resubmitting.

### Source to release

Treat PR code and metadata as untrusted. Keep PR tests read-only and separate
from the base-branch labeler with only pull request write permission. Never
execute PR code in privileged jobs or interpolate metadata into scripts.
Reserve publishing credentials for trusted releases. Pin third-party actions
to full commit SHAs, build locked dependencies and verify non-root images.

## Residual risks

A compromised host, trusted provider or build dependency can bypass these
controls. Shared passwords widen the impact of disclosure. Protect HTTP traffic
in transit. Loopback still admits local processes. Host and Origin checks
cannot authenticate clients.
Clients can retain authorized data or act on malicious text after retrieval.
Changing policy cannot recall prior results. Concurrent mailbox changes and
lost acknowledgements prevent exactly-once creation across restarts. Limits
bound individual work but cannot guarantee availability under sustained load.

## Verification

Run `make test` or the full `make check`. [Binary smoke tests](../tests/smoke.rs)
cover version output and invalid arguments. [PR policy tests](../tests/policy.test.cjs)
exercise synthetic fork events, workflow permission separation and size rules.
Neither suite exercises a running MCP server.

All rows below are **planned**. Feature owners add regression cases as features
land. Use #19 local fixtures only, with #25 synthetic leak markers and controlled
clocks, #26 scripted TLS peers and #27 real-binary clients. Never probe live
services for security weaknesses. `make e2e` and `make security` are planned.

| Test owner | Required regression evidence |
| --- | --- |
| Configuration #3 | Directory precedence, escaping symlinks, invalid files, no secret leaks on startup or runtime failure |
| MCP #4 | Disabled calls absent and rejected, malformed arguments bounded, noncanonical IDs and cursors rejected, tampering cannot bypass policy or query binding |
| Policy #5 | Changed allowlists and advancing clocks deny stale IDs, pages and indirect counts |
| Connections #6, discovery #11 | Bad certificates, hostname mismatch, downgrade and multi-hop redirects fail without credentials reaching an untrusted peer |
| IMAP #7, #8 | Receipt boundaries, query changes, unread flags, malformed nested MIME, oversized parts and HTML with no external fetch |
| Drafts #9, #10 | Denied reads with enabled creation, invalid identities and headers, stale sources, attachment opt-in, stored flags and one APPEND across lost confirmation |
| Draft destination #9 | No APPEND for missing or ambiguous targets, no denied folder metadata or IDs on success, rejection or uncertainty |
| CalDAV #11, #12, #13 | Malformed XML and iCalendar, no external XML loads, per-occurrence policy across DST, moves, cancellations and exact boundaries, refusal of incomplete availability |
| HTTP #14 | Loopback default, explicit wider bind, Host and Origin rejection with valid tokens, absent Origin with valid, missing and invalid tokens, auth disabled, constant-time comparison review |
| Sessions #14 | Verify secure random ID generation if used, reject expired IDs, isolate concurrent clients and responses, enforce limits and clean up on disconnect |
| stdio and sockets #14, deployment #15 | Framing, MCP-only stdout on failures, restricted parent, socket modes from creation, collisions, isolated probes and relay permissions |
| Integration #17 | Same twelve tool contracts, failures and reconnects across all three transports |
| CI #20, releases #16 | Dependency, secret and workflow scans, bounded parser fuzzing, visible required-tool failures, isolated publishing and artifact smoke tests |
