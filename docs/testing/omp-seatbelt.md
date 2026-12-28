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
`redaction`, `contracts`, `check` and `clippy`. The last two compile tests.
Protocol, socket, subprocess and live suites are excluded from execution.

## Editing with Flash

Fetch origin first and inspect the entire contents of each selected file
at the exact origin/main commit. Only assign authorized public or synthetic
material. Both writable and readable files go to the external model. The
credential filter cannot guarantee redaction. Keep arguments free of
private information. Limit the combined serialized model input to 64 KiB.

```sh
~/.codex/bin/mailcal-seatbelt/mailcal-sandbox edit '{"revision":"5f0dff101dc8c8565ef8f12b56d0e23b9003a7df518603d214c4767f13b7be78","task":"Cover leading tabs in malformed event IDs and document canonical IDs.","writable":["tests/ids.rs","docs/mcp.md"],"readable":["src/mcp/ids.rs"],"checks":["ids","registry"]}'
```

- Assign 1–3 writable files. Select the six focused test files,
  `src/mcp/{contracts,limits,registry}.rs` or `docs/mcp.md`. New files are
  restricted to the listed tests. Include the matching suite for every
  Rust file and at least one focused suite for every job.
- Supply up to five additional, distinct read-only files. The broker
  accepts the writable list plus MCP cursor, error, ID and module sources
  and the synthetic redaction helper and marker fixture.
- The legacy `test` and `path` fields still work for one suite and one file.
  Never mix a legacy key with its list equivalent.
- The broker validates up to twelve exact replacements against the same
  starting files per attempt. Ambiguous matches, overlapping ranges or
  out-of-scope paths reject the batch. Rustfmt and checks run in isolation.
  One correction is available for format, compile or test failures. The
  model receives a fixed failure category and authorized source only.

## Reading the report

Check JSON status, stage, attempt count, per-check results and cumulative
stage timings. Checks stop at the first failure. Later checks are skipped.
Only completed edits return a unified patch and change counts. Inspect
the full diff for scope and weakened tests. Run `git apply --check` in a
clean isolated worktree at the requested revision before applying. Run
normal project checks and independent review. Record first-attempt success,
manual corrections, reassignment and review findings separately.

## Trust boundary

Only the installed broker's `verify` operation is eligible for automatic
approval under the local project rule. Keep `edit` separately approved.
Never allowlist a general shell, Python interpreter or arbitrary profile.
The broker must start outside a parent sandbox. Fail closed if Seatbelt
cannot start. Use trusted build inputs, dependencies and tools. The pinned
model client has no tools. It retains provider authentication outside the
sandbox. Test binaries cannot fork. Trusted compiler processes can still
detach. Per-process limits do not bound aggregate memory or disk use.
Recheck containment after macOS or toolchain changes.
