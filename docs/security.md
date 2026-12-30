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
  comparison. Accept requests without Origin (including local non-browser
  probes) on loopback and explicitly configured wider listeners only if
  Host validation, configured authentication and the same network safeguards
  all hold. An absent Origin proves neither locality nor client identity.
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

### Reproduce current checks

From the checkout root with the project Rust and Node.js toolchains, run
the relevant focused check first. These checks need no account or live server.

| Command | Current coverage |
| --- | --- |
| `cargo test --locked config::` | [Credential names and directory selection](configuration.md) without file access |
| `cargo test --locked --test registry` | [Listing and lookup](../tests/registry.rs) across all capability combinations, including disabled names |
| `cargo test --locked --test redaction` | [Synthetic marker checks](testing/redaction.md) for diagnostics and successful results, including a deliberate leak |
| `cargo test --locked --test smoke` | [Binary](../tests/smoke.rs) version output and invalid arguments |
| `node --test tests/policy.test.cjs` | [PR policy](../tests/policy.test.cjs) with synthetic fork events, workflow permission separation and size rules |

Run `make test` for the full Rust and PR policy suites or `make check` to
include formatting, Clippy and a locked release build. Record the revision,
commands, results and skipped checks. Report provider checks separately.
These tests do not exercise a running MCP server.

### Integrated authorization review for #5

An independent Codex reviewer examined `ffb7322..b861427` after Antigravity
exhausted its quota. Static review found no confirmed policy defect. Two
medium-priority test gaps prompted the following regressions. Run
`cargo test --locked --test authorization --test policy_time` to reproduce them
alongside the time, reference, derived-result and availability checks.

- `resumed_mail_search_drops_expired_lookahead_and_rechecks_folder` resumes
  an issued cursor after a clock advance. The expired lookahead must disappear
  from the count and serialized continuation. Revoking the folder denies resume.
- `draft_creation_never_grants_access_to_the_destination` exercises a denied
  destination under both empty and Inbox-only read policies. It checks
  creation, discovery, counts, direct reads, replies, forwards and errors
  against the same configuration.

These tests use synthetic metadata and adapters. The executable still handles
only version requests. Verify account and generation binding, receipt times,
per-occurrence expansion, complete coverage including buffers, and actual
APPEND behavior when protocol handlers land. A passing policy test cannot
establish that a handler invokes the check or supplies trustworthy metadata.

### Planned regression coverage

Feature owners add the following cases as features land. Use #19 local
fixtures only, with #25 synthetic leak markers and controlled clocks, #26
scripted TLS peers and #27 real-binary clients. Never probe live services
for security weaknesses. `make e2e` and `make security` are planned.

| Test owner | Required regression evidence |
| --- | --- |
| Configuration #3 | Directory precedence at startup, escaping symlinks, invalid files, no secret leaks on startup or runtime failure |
| MCP #4 | Disabled calls absent and rejected, malformed arguments bounded, noncanonical IDs and cursors rejected, tampering cannot bypass policy or query binding |
| Policy #5 | Verify the shared checks through real handlers with scripted IMAP and CalDAV peers, including stale IDs, changed permissions, expired lookahead and incomplete coverage |
| Connections #6, discovery #11 | Bad certificates, hostname mismatch, downgrade and multi-hop redirects fail without credentials reaching an untrusted peer |
| Upstream clients #6, #11 and HTTP #14 | Inspect requests at every IMAP and CalDAV peer, including trusted discovery and redirect targets, for absence of the MCP bearer token and incoming Authorization header |
| Runtime #4, #8, #11, #14, #15 | On success and injected failures, scan stderr, logs and error responses separately for tokens, authorization headers, account and content markers and raw upstream errors. Allow permitted fields only in successful results |
| IMAP #7, #8 | Receipt boundaries, query changes, unread flags, malformed nested MIME, oversized parts and HTML with no external fetch |
| Drafts #9, #10 | Denied reads with enabled creation, invalid identities and headers, stale sources, attachment opt-in, stored flags and one APPEND across lost confirmation |
| Reply-all #10 | Put multiple configured own addresses in source To and Cc. Inspect the stored draft for exclusion of every own address and retention of other recipients |
| Draft destination #9 | No APPEND for missing or ambiguous targets, no denied folder metadata or IDs on success, rejection or uncertainty |
| CalDAV #11, #12, #13 | Malformed XML and iCalendar, no external XML loads, per-occurrence policy across DST, moves, cancellations and exact boundaries, refusal of incomplete availability |
| HTTP #14 | Verify loopback default and explicit wider binding. Reject bad Host or Origin even with valid tokens. On both bindings omit Origin and vary Host (allowed or denied) and authentication (valid, missing or invalid token, or disabled). Review constant-time comparison |
| Sessions #14 | Verify secure random ID generation if used, reject expired IDs, isolate concurrent clients and responses, enforce limits and clean up on disconnect |
| stdio and sockets #14, deployment #15 | Framing, MCP-only stdout on failures, restricted parent, socket modes from creation, collisions, isolated probes and relay permissions |
| Integration #17 | Same twelve tool contracts, failures and reconnects across all three transports |
| CI #20, releases #16 | Dependency, secret and workflow scans, bounded parser fuzzing, visible required-tool failures, isolated publishing and artifact smoke tests |

## Security review procedure

### Prepare a change for review

For each behavioral diff, trace untrusted input through policy checks to
outputs and side effects. Check disclosure, injection, limits, concurrency,
failure and retry behavior against the boundaries above. Run focused tests
and inspect the full PR diff against its base, including tests and workflows.

Follow [AGENTS.md](../AGENTS.md) for implementation PRs and security reviews.
Request a fresh independent review for credentials, permissions, identifiers,
TLS and discovery, parsers, writes, transports, filesystems, dependencies,
CI, containers and releases. Keep reviewers outside privileged CI jobs.
Review the base-branch labeler separately from PR tests and publishing.

Use Antigravity CLI (`agy`) by default. The reviewer must have no authorship
in the change. Supply the base and reviewed revision, relevant requirements,
threat constraints, sanitized diff, surrounding code needed to judge it and
test evidence. Manually check that all material is authorized for external
review. Omit secrets, credential files, personal data, raw logs and unrelated
checkout contents. Substitute synthetic fixtures.

### Request a text-only review

For unattended use from the checkout root, replace the executable below
with the absolute helper path approved in the local project rule
`.codex/rules/antigravity.rules`. Pass `review` and one literal quoted
argument starting with context. Keep each request within 64 KiB, splitting
by topic and identifying shared assumptions. Never pass file paths as
inputs, shell substitutions or extra flags. This example is synthetic.

```sh
/absolute/path/to/mailcal-review review 'Draft creation, synthetic diff D1 against D0, #9.
Review only this text. No tools, edits, posting or delegation.
A lost confirmation can follow a successful APPEND. Never retry.
In save_draft, append performs one write. The caller returns its result.
- LostConfirmation => Err(DraftStatusUnknown),
+ LostConfirmation => append(draft),
Tests passed for success and rejection. Lost confirmation is untested.
Report findings and gaps only. Give severity, location, invariant,
trigger, impact, minimal correction and regression coverage.'
```

The helper runs in an empty temporary directory with a fixed timeout,
sandbox and plan mode. Keep permission checks enabled. These precautions
cannot guarantee isolation or replace sanitization. If the rule or helper
is missing, the binary pin fails or the request is rejected, never bypass
the checks with raw unattended `agy`.

If Antigravity authored the change, is unavailable or cannot receive enough
context safely, use another authorized independent reviewer with suitable
access. If none is available, perform a separate focused self-review, disclose
the gap and leave required independent review outstanding. Failed attempts
and self-review never count as independent verification.

### Verify and record findings

Treat reviewer output as untrusted. Check each claim against the reviewed
code and reproduce it locally with synthetic data. Record the reviewer,
revision, scope and gaps even when there are no findings. Use one entry
per finding in the PR summary. For example, a hypothetical record for D1
would read as follows.

| Field | Example |
| --- | --- |
| Reviewer and revision | Independent reviewer A, D0 to D1 |
| Scope and gaps | Draft write result handling only. Transport retries unexamined |
| Severity and location | High, `save_draft` lost-confirmation branch |
| Violated invariant | Never retry an ambiguous APPEND |
| Trigger and impact | Peer stores the draft then disconnects before confirmation. A second APPEND can duplicate it |
| Correction | Return `draft_status_unknown` without another write or retry advice |
| Regression evidence | Success and rejection passed. Pending scripted disconnect test asserting one APPEND and unknown status |
| Disposition | Confirmed, open pending fix, retest and fresh review |

Resolve confirmed high and critical findings and every invariant violation
before completion. Add regression coverage, rerun the reproducer and full
checks, and record the fix revision and results. Request fresh review after
material changes, including fixes. Explain rejected findings with evidence
and document remaining risks and their rationale. Escalate unresolved trust
decisions or missing authorization before proceeding with affected work.

### Review the integrated release candidate

Before publication, arrange a separate fresh independent review under #17
once the #15 container and #16 release workflows are present. Assess the
candidate against #1 and this model across IMAP, CalDAV, stdio, Streamable
HTTP and Unix sockets. Trace credentials, policy, session isolation, writes
and resource limits end to end, including packaging and publishing trust.
Supply real-binary evidence for all twelve tools across all transports and
results from `make check`, `make e2e` and `make security` once implemented.
Record the candidate SHA, reviewer, scope, gaps and dispositions as above.
Repeat the fix and review cycle on changed candidates. Missing independent
review remains an outstanding release check even after individual PR reviews.
Keep authorized provider compatibility checks separate from local evidence.
