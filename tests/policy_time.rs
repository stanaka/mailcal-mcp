#[path = "common/clock.rs"]
pub mod clock;
#[path = "../src/policy.rs"]
mod policy;

use clock::ControlledClock;
use policy::{CalendarPolicy, MailPolicy};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs() as i64,
        Err(before) => -(before.duration().as_secs() as i64),
    }
}

fn now(clock: &ControlledClock) -> i64 {
    seconds(clock.now())
}

#[test]
fn advancing_clock_stales_results() {
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(1_000));
    let mail = MailPolicy::new(None, None, Some(60)).unwrap();
    let calendar = CalendarPolicy::new(None, None, Some(10), Some(10)).unwrap();
    assert!(mail.allows_receipt(now(&clock), 1_000));
    assert!(calendar.allows_occurrence(now(&clock), 990, 1_000));

    clock.checked_advance(Duration::from_secs(1)).unwrap();
    assert!(!calendar.allows_occurrence(now(&clock), 990, 1_000));
    assert!(mail.allows_receipt(now(&clock), 1_000));
    clock.checked_advance(Duration::from_secs(59)).unwrap();
    assert!(mail.allows_receipt(now(&clock), 1_000));
    clock.checked_advance(Duration::from_secs(1)).unwrap();
    assert!(!mail.allows_receipt(now(&clock), 1_000));
}

#[test]
fn exact_boundaries() {
    let mail = MailPolicy::new(Some(100), Some(200), None).unwrap();
    assert!(mail.allows_receipt(0, 100) && mail.allows_receipt(0, 199));
    assert!(!mail.allows_receipt(0, 99) && !mail.allows_receipt(0, 200));

    let mail = MailPolicy::new(None, None, Some(10)).unwrap();
    assert!(mail.allows_receipt(100, 90) && mail.allows_receipt(100, 100));
    assert!(!mail.allows_receipt(100, 89) && !mail.allows_receipt(100, 101));
    let mail = MailPolicy::new(None, None, Some(0)).unwrap();
    assert!(mail.allows_receipt(100, 100) && !mail.allows_receipt(100, 99));

    let calendar = CalendarPolicy::new(Some(100), Some(200), None, None).unwrap();
    assert!(calendar.allows_occurrence(0, 100, 200));
    assert!(!calendar.allows_occurrence(0, 99, 150));
    assert!(!calendar.allows_occurrence(0, 150, 201));
    assert!(!calendar.allows_occurrence(0, 100, 100));
    assert!(!calendar.allows_occurrence(0, 101, 100));

    let calendar = CalendarPolicy::new(None, None, Some(10), Some(10)).unwrap();
    assert!(calendar.allows_occurrence(150, 140, 160));
    assert!(calendar.allows_occurrence(150, 140, 150));
    assert!(calendar.allows_occurrence(150, 150, 160));
    assert!(!calendar.allows_occurrence(150, 139, 160));
    assert!(!calendar.allows_occurrence(150, 140, 161));
    assert!(!calendar.allows_occurrence(150, 150, 150));
}

#[test]
fn disjoint_or_empty_intersections_deny() {
    let mail = MailPolicy::new(Some(0), Some(10), Some(10)).unwrap();
    assert!(!mail.allows_receipt(100, 5));
    let calendar = CalendarPolicy::new(Some(0), Some(10), Some(5), Some(5)).unwrap();
    assert!(!calendar.allows_occurrence(100, 1, 2));
    let calendar = CalendarPolicy::new(None, None, Some(0), Some(0)).unwrap();
    assert!(!calendar.allows_occurrence(0, 0, 1));
}

#[test]
fn invalid_bounds_return_none() {
    assert!(MailPolicy::new(Some(10), Some(10), None).is_none());
    assert!(MailPolicy::new(Some(11), Some(10), None).is_none());
    assert!(MailPolicy::new(None, None, Some(-1)).is_none());
    assert!(MailPolicy::new(Some(10), None, None).is_some());
    assert!(MailPolicy::new(None, Some(10), None).is_some());

    assert!(CalendarPolicy::new(Some(10), Some(10), None, None).is_none());
    assert!(CalendarPolicy::new(Some(11), Some(10), None, None).is_none());
    assert!(CalendarPolicy::new(None, None, Some(-1), None).is_none());
    assert!(CalendarPolicy::new(None, None, None, Some(-1)).is_none());
    assert!(CalendarPolicy::new(None, None, Some(0), Some(0)).is_some());
}

#[test]
fn overflow_is_denied() {
    let mail = MailPolicy::new(None, None, Some(1)).unwrap();
    assert!(!mail.allows_receipt(i64::MIN, 0));
    assert!(!mail.allows_receipt(i64::MIN, i64::MIN));

    let past = CalendarPolicy::new(None, None, Some(1), None).unwrap();
    assert!(!past.allows_occurrence(i64::MIN, i64::MIN, i64::MIN + 1));
    let future = CalendarPolicy::new(None, None, None, Some(1)).unwrap();
    assert!(!future.allows_occurrence(i64::MAX, i64::MAX - 1, i64::MAX));
}

#[test]
fn negative_epochs_are_signed_seconds() {
    let clock = ControlledClock::new(UNIX_EPOCH - Duration::from_secs(50));
    assert_eq!(now(&clock), -50);

    let mail = MailPolicy::new(Some(-100), Some(0), Some(10)).unwrap();
    assert!(mail.allows_receipt(now(&clock), -50));
    assert!(mail.allows_receipt(now(&clock), -60));
    assert!(!mail.allows_receipt(now(&clock), -49));
    assert!(!mail.allows_receipt(now(&clock), 0));

    let calendar = CalendarPolicy::new(Some(-100), Some(0), Some(10), Some(10)).unwrap();
    assert!(calendar.allows_occurrence(now(&clock), -60, -40));
    assert!(calendar.allows_occurrence(now(&clock), -59, -41));
    assert!(!calendar.allows_occurrence(now(&clock), -61, -40));
    assert!(!calendar.allows_occurrence(now(&clock), -60, -39));
}

#[test]
fn omitted_sides_are_unbounded() {
    let mail = MailPolicy::new(None, None, None).unwrap();
    assert!(mail.allows_receipt(i64::MIN, i64::MIN));
    assert!(mail.allows_receipt(i64::MAX, i64::MAX));

    let mail = MailPolicy::new(Some(100), None, None).unwrap();
    assert!(mail.allows_receipt(0, 100) && !mail.allows_receipt(0, 99));
    let mail = MailPolicy::new(None, Some(100), None).unwrap();
    assert!(mail.allows_receipt(0, 99) && !mail.allows_receipt(0, 100));

    let calendar = CalendarPolicy::new(None, None, None, None).unwrap();
    assert!(calendar.allows_occurrence(0, i64::MIN, i64::MAX));

    let calendar = CalendarPolicy::new(None, None, Some(10), None).unwrap();
    assert!(calendar.allows_occurrence(100, 90, 1_000));
    assert!(!calendar.allows_occurrence(100, 89, 1_000));
    let calendar = CalendarPolicy::new(None, None, None, Some(10)).unwrap();
    assert!(calendar.allows_occurrence(100, -1_000, 110));
    assert!(!calendar.allows_occurrence(100, -1_000, 111));
}

#[test]
fn partial_overlap_enforces_the_stricter_bound_on_each_side() {
    let mail = MailPolicy::new(Some(80), Some(95), Some(10)).unwrap();
    assert!(mail.allows_receipt(100, 90));
    assert!(!mail.allows_receipt(100, 89));
    assert!(!mail.allows_receipt(100, 95));

    let calendar = CalendarPolicy::new(Some(95), Some(120), Some(10), Some(10)).unwrap();
    assert!(calendar.allows_occurrence(100, 95, 110));
    assert!(!calendar.allows_occurrence(100, 94, 110));
    assert!(!calendar.allows_occurrence(100, 95, 111));
}
