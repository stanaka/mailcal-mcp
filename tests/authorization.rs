#[path = "../src/authorization.rs"]
mod authorization;
#[path = "common/clock.rs"]
mod clock;
#[allow(dead_code)]
#[path = "../src/config/mod.rs"]
mod config;
#[allow(dead_code)]
#[path = "common/environment.rs"]
mod environment;
#[allow(dead_code)]
#[path = "fixtures/markers.rs"]
mod markers;
#[path = "../src/policy.rs"]
pub mod policy;

use clock::ControlledClock;
use config::startup::{prepare, ReadyConfig};
use environment::Environment;
use std::fs;
use std::time::{Duration, UNIX_EPOCH};

fn prepared(env: &Environment, input: &str) -> ReadyConfig {
    let root = env.credentials();
    #[cfg(target_os = "macos")]
    let root = root.canonicalize().unwrap();
    fs::write(root.join("shared"), markers::BODY).unwrap();
    prepare(input, &[], Some(&root), None).unwrap()
}

fn epoch(clock: &ControlledClock) -> i64 {
    clock.now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

#[test]
fn disabled_services_deny_all_checks() {
    let env = Environment::new().unwrap();
    let mail = prepared(&env, "mail = { username = 'u', credential = 'shared' }");
    assert!(mail.allows_folder("INBOX") && mail.allows_message("INBOX", 0, 0));
    assert!(!mail.allows_calendar("work") && !mail.allows_occurrence("work", -1, 1, 0));

    let calendar = prepared(&env, "calendar = { username = 'u', credential = 'shared' }");
    assert!(!calendar.allows_folder("INBOX") && !calendar.allows_message("INBOX", 0, 0));
    assert!(calendar.allows_calendar("work"));
    assert!(calendar.allows_occurrence("work", -1, 1, 0));
}

#[test]
fn empty_allowlists_and_drafts_grant_no_access() {
    let env = Environment::new().unwrap();
    let empty = prepared(
        &env,
        "draft_creation = true
         mail = { username = 'u', credential = 'shared', allowed_folders = [] }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = [] }",
    );
    assert!(empty.draft_creation);
    assert!(!empty.allows_folder("Drafts") && !empty.allows_message("Drafts", 0, 0));
    assert!(!empty.allows_folder("INBOX") && !empty.allows_message("INBOX", 0, 0));
    assert!(!empty.allows_calendar("work") && !empty.allows_occurrence("work", -1, 1, 0));

    let inbox = prepared(
        &env,
        "draft_creation = true
         mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'] }",
    );
    assert!(inbox.draft_creation && inbox.allows_folder("INBOX"));
    assert!(inbox.allows_message("INBOX", 0, 0));
    assert!(!inbox.allows_folder("Drafts") && !inbox.allows_message("Drafts", 0, 0));
}

#[test]
fn identifiers_and_time_ranges_must_both_allow() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'], start_at = 0, end_at = 100 }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], start_at = 0, end_at = 100 }",
    );
    assert!(ready.allows_message("INBOX", 50, 50));
    for folder in ["Sent", "inbox"] {
        assert!(!ready.allows_message(folder, 50, 50));
    }
    for received in [-1, 100] {
        assert!(!ready.allows_message("INBOX", received, 50));
    }

    assert!(ready.allows_occurrence("work", 10, 20, 50));
    for collection in ["personal", "Work"] {
        assert!(!ready.allows_occurrence(collection, 10, 20, 50));
    }
    for (start, end) in [(0, 101), (10, 10)] {
        assert!(!ready.allows_occurrence("work", start, end, 50));
    }
}

#[test]
fn reevaluates_same_candidates_after_policy_changes_and_time_advance() {
    let env = Environment::new().unwrap();
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(1_000));
    let now = epoch(&clock);
    let input = "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'], history_seconds = 60 }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], past_seconds = 60, future_seconds = 0 }";
    let current = prepared(&env, input);
    assert!(current.allows_message("INBOX", 1_000, now));
    assert!(current.allows_occurrence("work", 990, 1_000, now));

    let changed_input = input
        .replace("'INBOX'", "'Archive'")
        .replace("'work'", "'home'");
    let changed = prepared(&env, &changed_input);
    assert!(!changed.allows_message("INBOX", 1_000, now));
    assert!(!changed.allows_occurrence("work", 990, 1_000, now));
    assert!(changed.allows_message("Archive", 1_000, now));
    assert!(changed.allows_occurrence("home", 990, 1_000, now));

    clock.checked_advance(Duration::from_secs(60)).unwrap();
    assert!(current.allows_message("INBOX", 1_000, epoch(&clock)));
    assert!(!current.allows_occurrence("work", 990, 1_000, epoch(&clock)));
    clock.checked_advance(Duration::from_secs(1)).unwrap();
    let later = epoch(&clock);
    assert!(!current.allows_message("INBOX", 1_000, later));
    assert!(!current.allows_occurrence("work", 990, 1_000, later));
}
