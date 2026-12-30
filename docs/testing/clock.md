# Controlled time

Run `cargo test --locked --test clock`. Each `ControlledClock` owns its time.
Pass `clock.now()` to the calculation under test on each request. Reads stay
fixed until a successful advance. Overflow returns `None` without changing
the clock. Dropping the fixture requires no cleanup, even on unwind.

To test an exclusive end boundary, start a new integration test file under
`tests/` with this example. Replace the sample predicate with the policy
calculation when extending coverage.

```rust
#[path = "common/clock.rs"]
pub mod clock;

use clock::ControlledClock;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn expires_at_end() {
    let mut clock = ControlledClock::new(UNIX_EPOCH);
    let end = UNIX_EPOCH + Duration::from_secs(60);
    let active = |now| now < end;
    assert!(active(clock.now()));
    clock.checked_advance(Duration::from_secs(60)).unwrap();
    assert!(!active(clock.now()));
}
```

This fixture affects only callers that consume its value. Keep real
monotonic deadlines for subprocess and network timeouts.

## Policy time authorization

`src/policy.rs` uses signed `i64` Unix seconds with `now` injected into every
decision. Absolute bounds are optional half-open `[start, end)` intervals and
reject equal or inverted ends. `MailPolicy::allows_receipt` also applies an
optional rolling history window `[now - history, now]`, inclusive at `now`.
`CalendarPolicy::allows_occurrence` requires full containment of a nonempty
half-open occurrence in the absolute bounds and in optional independent
rolling limits `[now - past, now + future)`. Omitted sides are unbounded;
negative rolling values are rejected. Arithmetic overflow or empty
intersections deny access. Run `cargo test --offline --locked --test policy_time`.
