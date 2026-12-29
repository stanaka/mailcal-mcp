# Sandboxed omp assignments

Use the optional broker on Apple Silicon macOS from the primary mailcal-mcp
checkout. Install the reviewed copy using the instructions in
`stanaka-mono/agents/omp-seatbelt`. Normal CI and development do not need it.
Keep one worker active at a time until the coordinator changes the limit.

## Offline verification

Pass one literal JSON argument. Replace the example revision with the full
commit ID. No provider requests are made by this mode. Local commits must
have the same Cargo.toml and Cargo.lock as the local origin/main reference.

```sh
~/.codex/bin/mailcal-seatbelt/mailcal-sandbox verify '{"revision":"5f0dff101dc8c8565ef8f12b56d0e23b9003a7df518603d214c4767f13b7be78","checks":["ids","limits"]}'
```

Choose up to four distinct checks from `registry`, `limits`, `ids`, `cursors`,
`redaction`, `contracts`, `clock`, `check` and `clippy`. The last two compile tests.
Protocol, socket, subprocess and live suites are excluded from execution.

## Editing with Flash

Fetch origin first and inspect the entire contents of each selected file
at the exact origin/main commit. Only assign authorized public or synthetic
material. Both writable and readable files go to the external model. The
credential filter cannot guarantee redaction. Keep arguments free of
private information. Prefer assignments that include implementation, tests
and documentation together when all files are approved and fit the budget.

Run `mailcal-sandbox budget 'JOB'` with the edit JSON, omitting the Orca
issue and title, for an offline UTF-8 size estimate. It uses the same
serialization as the worker. Orca checks the initial budget before creating
a workspace. Prefer up to 96 KiB. Initial requests allow 112 KiB, reserving
16 KiB for one correction within the 128 KiB ceiling. A larger correction
returns `needs_reassignment`. Job arguments and patches stay capped at
64 KiB each. Edited files can be up to 128 KiB.

```sh
~/.codex/bin/mailcal-seatbelt/mailcal-sandbox edit '{"revision":"5f0dff101dc8c8565ef8f12b56d0e23b9003a7df518603d214c4767f13b7be78","task":"Cover leading tabs in malformed event IDs and document canonical IDs.","writable":["tests/ids.rs","docs/mcp.md"],"readable":["src/mcp/ids.rs"],"checks":["ids","registry"]}'
```

- Assign 1–3 writable files. The legacy write list includes the original six suites,
  `src/mcp/{contracts,limits,registry}.rs` or `docs/mcp.md`. New files are
  restricted to approved test paths. Explicit profiles can further restrict
  assignments or add the clock fixture, ID parser and selected testing docs.
  See the installed helper source README for the exact profile lists. Include the matching suite for every
  Rust file and at least one focused suite for every job.
- Supply up to five additional, distinct read-only files. The broker
  accepts the writable list plus MCP cursor, error, ID and module sources
  and the synthetic redaction helper and marker fixture.
- Full-file edits are the default. Keep paths in `writable` and optionally
  add a top-level field such as
  `"regions":{"src/mcp/contracts.rs":{"symbols":["Capabilities::output_schema"]},"tests/contracts.rs":{"insert_after":"current_lookup_precedes_parsing"}}`.
  Select 1–8 distinct Rust declarations per file or one unchanged insertion
  anchor. The selector uses rustfmt layout. Inspect the matched declarations
  and authorize entire files even when sending excerpts. Surrounding text
  is checked before and after formatting and again before patch application.
- The legacy `test` and `path` fields still work for one suite and one file.
  Never mix a legacy key with its list equivalent.
- The broker validates up to twelve exact replacements against the same
  starting files per attempt. Ambiguous matches, overlapping ranges or
  out-of-scope paths reject the batch. Rustfmt and checks run in isolation.
  One correction is available for format, compile, Clippy or test failures.
  Feedback can include allowlisted Rust or Clippy codes and lines in the
  supplied source, or up to four failing test names already in that source.
  Raw compiler and test logs stay local.

## Reading the report

Check JSON status, stage, attempt count, per-check results and cumulative
stage timings. Checks stop at the first failure. Later checks are skipped.
Only completed edits return a unified patch and change counts. Inspect
the full diff for scope and weakened tests. Run `git apply --check` in a
clean isolated worktree at the requested revision before applying. Run
normal project checks and independent review. Record first-attempt success,
manual corrections, reassignment and review findings separately.

## Trust boundary

Automatic approval of installed helper commands does not authorize
disclosure of arbitrary data. Inspect the exact selected files and task
before any edit or dispatch. Use only the installed project helpers.
Never allowlist a general shell, Python interpreter or arbitrary profile.
The broker must start outside a parent sandbox. Fail closed if Seatbelt
cannot start. Use trusted build inputs, dependencies and tools. The pinned
model client has no tools. It retains provider authentication outside the
sandbox. Test binaries cannot fork. Trusted compiler processes can still
detach. Per-process limits do not bound aggregate memory or disk use.
Recheck containment after macOS or toolchain changes.

## Orca child workspaces

Use the installed `~/.codex/bin/mailcal-seatbelt/mailcal-orca` from the primary
mailcal-mcp checkout. The launcher is local to this Mac. Keep the single
active assignment limit. Run `preflight` and inspect the actual mode, base
revision, parent and binary pin before starting. An edit sends approved
material to the model. Review every selected file at that revision first.

Pass `start` one literal broker JSON job plus a positive integer `issue`
and short `title`. A job without `task` runs offline verification.
Replace REV with the full current origin/main commit in these examples.

```sh
~/.codex/bin/mailcal-seatbelt/mailcal-orca start '{"issue":4,"title":"Check contracts","revision":"REV","checks":["contracts"]}'
~/.codex/bin/mailcal-seatbelt/mailcal-orca start '{"issue":4,"title":"Synthetic clock coverage","revision":"REV","profile":"testing","template":"add_regression_tests","task":"Test zero advance after a tick.","writable":["tests/clock.rs"],"readable":[{"path":"tests/common/clock.rs","symbols":["ControlledClock"]}],"checks":["clock"]}'
```

The trusted launcher creates a local child on a unique feature branch with
setup skipped. It verifies Git ownership, parent and workspace identity,
a clean base and the exact terminal handle. Orca may copy local rule files.
Only approved names matching the primary copies are tolerated. It runs the
broker from the primary checkout against immutable Git objects. The terminal
receives a fixed executable and opaque job ID. It never receives the task
as a shell command. The model has no shell, Git or Orca tools.

With a matching local coordinator on run_0804d226f2ad, the adapter attempts
a non-injecting dispatch. Require a successful offline trial in that session
before supervised edits. Without a sender use terminal mode. Poll `status ID`
every 10 seconds with a finite deadline. Terminal mode has no automatic
coordinator wake-up. A timeout or missing receipt is not proof of exit.
Inspect Orca and the stored state before recovery. Never rerun an ambiguous
launch or report. A supervised send needs a confirmed receipt before apply.

For `awaiting_review`, inspect `result ID` locally. Verify the full unified
diff, intent and checks. Run `apply ID DIGEST` with the exact reviewed digest.
The adapter checks the original revision, assigned files and canonical diff
in a private copy, checks applicability in the clean child, then applies
and compares bytes. Reinspect the child. Codex owns final testing, review,
signing, pushes, PRs and merging. Set an external CARGO_TARGET_DIR when
running project checks so ignored build artifacts stay out of the child.

### Watching an assignment

Open the `omp #ISSUE` terminal in the Orca child while the assignment runs.
Use a short, public ASCII title describing the work. The coordinator entry
shows this brief and any template guidance. The raw prompt stays out of the
display. The broker reports the model, assigned paths, check results, patch
counts and elapsed time. During model execution a heartbeat every 15 seconds
reports time remaining and the last CLI stdout activity. Activity includes
protocol events and does not indicate percent complete.

The session is read-only. The pinned CLI runs in JSON mode with no saved
session or tools. Public omp updates are short sentences selected by the
model from a fixed list. Only validated updates get the omp label. Buffered
updates may appear at completion. A silent worker still gets broker updates.
Private reasoning, raw events, stderr, source text and patch contents are
excluded from the timeline. Only the final assistant response supplies
proposed edits, subject to the usual broker checks.

From the primary checkout, replace ID with the assignment ID returned by
`start`. Follow prints the retained timeline and new events once per second
until the worker finishes or an hour elapses. Ctrl-C stops the viewer only.

```sh
~/.codex/bin/mailcal-seatbelt/mailcal-orca history ID
~/.codex/bin/mailcal-seatbelt/mailcal-orca follow ID
```

Up to 192 events are kept in the private local assignment record. History
expires seven days after cleanup and is pruned on the next start. The
existing 200-record cap can evict it earlier. Orca terminal scrollback is
separate. Existing status, summary and orchestration reports exclude the
timeline. Older jobs have no replay.

Initial model limits are 600 seconds for implementation or mixed edits,
300 for tests alone and 180 for documentation alone. One correction gets
300 seconds. The summary includes per-attempt timing, first and last CLI
output, stdout bytes, termination by the broker and a sanitized failure
category when available. Timeout, provider limits and connectivity problems
hand work back to the coordinator. No automatic provider retries occur.

### Handoff and cleanup

Use `summary ID` for compact progress and failure details. For an edit in
`needs_reassignment`, confirm worker exit and run `takeover ID` from the
primary checkout before making coordinator edits. This verifies the clean
original child and settled dispatch. The coordinator owns verification and
review. After merge, use `finish ID` for the `coordinator_owned`
child with the usual tree and terminal checks.

Use `terminals ID` for child terminal roles and verdicts without previews.
For focused locked tests on a commit, use the installed broker's `verify`
with `"checks":["contracts","ids","registry"]` and the full revision.
Uncommitted changes need separate local testing.

Use `close-idle ID` only for a separate startup shell. The adapter records
its identity and output timestamp before worker launch. It requires the same
local shell alone at an unchanged prompt after worker exit and rechecks
before closing that pane. If the shell was used, changed or cannot be
identified, leave it open for inspection. Orca cannot atomically check
activity and close a pane. Avoid interacting with it during this step.

Once all sessions have exited, `finish ID` selects verified cleanup for
completed offline checks or merged cleanup for applied and coordinator-owned
edits. It checks the clean checkout and requires the committed edit tree to
match origin/main. No force option is available. Use `cleanup ID abandon` only after explicit
abandonment, with a clean original base. For a confirmed missing workspace,
`cleanup ID absent` reconciles the record without deleting a checkout.
Do not force cleanup. A stuck supervised dispatch needs coordinator recovery.

The private state directory is ~/.codex/mailcal-orca. Successful cleanup
drops task and patch content. At the next start the adapter removes closed
records older than 30 days and keeps room for 200 total assignments.
The standalone broker and its aggregate metrics remain available.
Local project rules may approve the installed broker's bounded jobs,
budget and metrics commands, and the adapter's monitoring, start, apply,
takeover, close-idle and finish operations. Review every external disclosure
and the complete patch before invoking the corresponding command.
Keep raw cleanup, arbitrary terminal commands and unrestricted omp manual.

The broker's `metrics` command reads local aggregates. From the primary
checkout, `record` replaces the accepted line, rework line and finding
counts for an existing assignment. Each must be an integer from 0 to
100,000. Neither command sends data externally.
