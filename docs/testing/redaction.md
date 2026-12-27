# Testing diagnostic redaction

Run `cargo test --locked --test redaction`. The negative control injects a
synthetic subject into a diagnostic and expects only the category name back.
All checks use borrowed bytes and local permissions. They create no files,
open no sockets and need no configuration or credentials.

## Add a scenario

Import the helper from a top-level integration test under `tests/`. Seed the
fixture with the marker for each private field. For example, check an event
returned by an authorized calendar read and its captured diagnostics:

```rust
#[path = "common/redaction.rs"]
mod redaction;

use redaction::{check_diagnostics, check_result, markers::CALENDAR};

#[test]
fn calendar_read() {
    let result = format!(r#"{{"summary":"{CALENDAR}"}}"#);
    let stderr = b"calendar_get_event succeeded\n";
    check_diagnostics(stderr).unwrap();
    check_result(result.as_bytes(), &[CALENDAR]).unwrap();
    assert!(result.contains(CALENDAR));
}
```

Replace the example buffers with separate bounded captures. Check stderr,
logs and error responses individually with `check_diagnostics`, including
on failure. Pass only a verified successful payload to `check_result`.
Check expected fields separately because an allowance applies to the whole
buffer and does not require the marker to appear. Avoid assertions that
dump captures on failure.

Use `Authorization: Bearer {AUTHORIZATION}` to test header forwarding or
logging, including leaks of the value alone. Use `BEARER_TOKEN` separately
for token scenarios. Neither marker, account names nor raw protocol errors
can be allowed in a successful result. Only `ADDRESS`, `SUBJECT`, `BODY`
and `CALENDAR` are valid allowances. Any other entry returns
`invalid allowance` even for an empty capture.

The scanner matches exact contiguous bytes. Reassemble chunks before checking
and test decoded fields separately for transformed content. To extend coverage,
add a distinct nonempty constant and category to `tests/fixtures/markers.rs`
and exercise it in a scenario. No marker may contain another marker.
The scanner rejects empty markers with `empty marker` before scanning
for them. Errors never include marker values. New markers are forbidden
by default.
