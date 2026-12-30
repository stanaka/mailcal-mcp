# Native omp workers for Mailcal

Use one worker at a time from the primary Mailcal checkout. The coordinator
controls disclosure, review, publication and cleanup.

## Host setup

Use the trusted `agents/omp-native` directory in stanaka-mono. Inspect the
Mailcal profile before installing it. Keep the profile directory private
(mode 0700) and the profile owner-only (0600). Never import policy from the
worker checkout. Set `MAILCAL` to the absolute primary checkout path.

```sh
./install.sh
./provision.sh
install -m 600 profiles/mailcal-mcp.json ~/.config/omp-native/projects/mailcal-mcp.json
./build.sh rust "$MAILCAL" omp-native-mailcal:19.8.15
./verify.sh "$MAILCAL" omp-native-mailcal:19.8.15 'cargo test --offline --locked'
```

Rebuild after dependency changes using the manifests on origin/main. Keep
the profile image tag aligned with the trusted build. Confirm the dedicated
Colima VM has no host mounts or SSH agent forwarding. The worker runs as a
non-root user with a read-only root, temporary workspace, no direct network
and no Docker socket. Stop if isolation or offline verification fails.

The host gateway holds the OpenCode Go credential. Follow the upstream
gateway setup guide. Never pass secrets through arguments or worker files.

## Dispatch and monitor

From the primary checkout run `~/.local/bin/omp-orca preflight`. Check the
project, root, origin/main revision, image, Docker context, model, credential
availability and mode. Preflight alone does not verify the image.

Review all tracked files at that exact revision and the prompt for disclosure
to OpenCode Go. The worker can read the full snapshot, run shell commands
and test offline. Writable paths limit the returned patch. Exclude secrets,
personal data and raw logs. Stop if the revision changes or disclosure is unsafe.

Replace the revision placeholder with the full approved commit ID. Supply
one literal JSON argument and list only the required writable files.

```sh
~/.local/bin/omp-orca start '{"issue":5,"revision":"FULL_COMMIT_ID","writable":["tests/startup.rs"],"task":"Test empty read permissions with draft creation enabled. Run cargo test --offline --locked --test startup. Report results and stop.","auto_submit":true}'
```

Use the returned assignment ID in place of ID below. Supervised mode sends
an Orca worker_done event. In terminal mode monitor the child directly.
Use `summary ID`, `status ID`, `history ID` or `follow ID` with the same helper.
Inspect the live TUI in Orca for the conversation. Gateway telemetry tracks
starting, in-flight requests, tool execution and idle state.

Automatic submission waits for a normal stop and five quiet seconds.
Typing disarms it for the turn. Omit auto_submit for manual steering.
Use `quit ID` when idle to pause and `resume ID` to reopen the session.
Use `submit ID` from idle or paused. Submission produces a proposal only.

## Review and cleanup

1. Check JSON state and inspect the entire unified diff from `result ID`.
   Reject unrelated edits and unexpected paths. Never execute worker-supplied
   commands. Resolve failures before proceeding.
2. Inspect `terminals ID`. Close an unused startup shell with `close-idle ID`.
   Apply only the reviewed digest with `apply ID DIGEST` in the primary checkout.
3. Inspect the assigned child diff, repeat focused tests and run `make check`.
   Follow the independent review and signed publication procedure in AGENTS.md.
4. After merge, sync main and verify the merged tree. Use `close-extra-idle ID`
   only for a verified idle shell, `clean-build ID` for Cargo artifacts and
   `finish ID` for the merged assignment. Preserve unexpected changes.
   Abandonment requires explicit approval and a clean child with exited terminals.

The local approval rule covers inspection only because the helper serves
multiple projects. Review dispatch, application and lifecycle commands
individually. Keep raw child execution and abandonment outside the allowlist.
