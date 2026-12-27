#[path = "common/clock.rs"]
pub mod clock;

use clock::ControlledClock;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn reads_are_stable_and_advances_accumulate() {
    let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut clock = ControlledClock::new(start);
    assert_eq!(clock.now(), start);
    assert_eq!(clock.checked_advance(Duration::ZERO), Some(start));
    assert_eq!(clock.now(), start);

    let tick = Duration::from_millis(500);
    assert_eq!(clock.checked_advance(tick), Some(start + tick));
    assert_eq!(clock.checked_advance(tick), Some(start + tick + tick));
    assert_eq!(clock.now(), start + Duration::from_secs(1));
}

#[test]
fn overflow_preserves_time_and_allows_another_advance() {
    let mut clock = ControlledClock::new(UNIX_EPOCH);
    assert_eq!(clock.checked_advance(Duration::MAX), None);
    assert_eq!(clock.now(), UNIX_EPOCH);
    let tick = Duration::from_secs(1);
    assert_eq!(clock.checked_advance(tick), Some(UNIX_EPOCH + tick));
}

#[test]
fn parallel_clocks_advance_independently() {
    let mut first = ControlledClock::new(UNIX_EPOCH);
    let mut second = ControlledClock::new(UNIX_EPOCH);
    std::thread::scope(|scope| {
        scope.spawn(|| first.checked_advance(Duration::from_secs(1)).unwrap());
        scope.spawn(|| second.checked_advance(Duration::from_secs(2)).unwrap());
    });
    assert_eq!(first.now(), UNIX_EPOCH + Duration::from_secs(1));
    assert_eq!(second.now(), UNIX_EPOCH + Duration::from_secs(2));
}
