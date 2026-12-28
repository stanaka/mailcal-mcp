# PR workflow isolation

Run `node --test tests/policy.test.cjs` from a trusted checkout. The test
executes the local inline JavaScript with fake GitHub APIs. Review that code
before running it locally. The fixtures need no token, live fork or account.
Use `rustup run 1.98.1 make check` for the full local check.

## Findings at 3b352e2 (#2, #20, #29)

- **Labeler.** `labels.yml` handles `pull_request_target` on the base revision.
  Its only grant is `pull-requests: write`, which permits more than labeling.
  The only job calls local `size.yml`. The pinned GitHub Script action reads
  the base PR and paginates files and labels. Only size labels are changed.
  No checkout, artifact, shell or fork code enters this job. Only the PR
  number enters the concurrency expression.
- **PR checks.** `ci.yml` runs on `pull_request` with empty default permissions.
  The job running PR code gets contents read access and disables credential
  persistence in the pinned checkout. The metadata caller gets PR read
  access and the shared script skips writes for this event.
- **Publishing.** Neither caller passes publishing secrets or grants package
  writes or OIDC access. No release workflow exists at this revision. Review
  future release triggers, artifact provenance and credential boundaries
  separately before enabling publication.

## Regression coverage and limits

An edited fork fixture places expression and shell syntax in the title,
body, filename and an unrelated label. Check the exact diagnostics, base
repository and PR number, pagination arguments and resulting label writes.
In-memory mutations change triggers, broaden grants, persist credentials,
pass secrets, interpolate metadata or append checkout. Each must fail the
static check. The test never runs those variants.

The tests compare the three reviewed workflow definitions literally outside
the script, so even formatting or pin changes can require fixture updates.
Review each change before updating the expected text. The script checks
cover indentation, expressions and sampled behavior. They cannot detect
arbitrary JavaScript side effects. New workflow files, action internals,
repository settings and effective runner permissions need separate review.
