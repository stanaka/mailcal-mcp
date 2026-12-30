#[path = "../src/authorization.rs"]
mod authorization;
#[path = "../src/availability.rs"]
mod availability;
#[path = "common/clock.rs"]
mod clock;
#[allow(dead_code)]
#[path = "../src/config/mod.rs"]
mod config;
#[path = "../src/derived.rs"]
pub mod derived;
#[path = "../src/draft_access.rs"]
mod draft_access;
#[allow(dead_code)]
#[path = "common/environment.rs"]
mod environment;
#[allow(dead_code)]
#[path = "fixtures/markers.rs"]
mod markers;
#[path = "../src/mcp/mod.rs"]
pub mod mcp;
#[path = "../src/policy.rs"]
pub mod policy;
#[path = "../src/references.rs"]
pub mod references;

use clock::ControlledClock;
use config::startup::{prepare, ReadyConfig};
use environment::Environment;
use mcp::cursor::{Cursors, Query};
use mcp::error::ToolError::{
    DraftStatusUnknown, InvalidArguments, ResourceUnavailable, ToolUnavailable, UpstreamFailure,
};
use mcp::ids::ResourceKind;
use mcp::limits::{Framing, PageSize};
use references::{Message, Occurrence};
use std::cell::Cell;
use std::fs;
use std::time::{Duration, UNIX_EPOCH};

const FRAMING: Framing = Framing {
    envelope_bytes: 2,
    separator_bytes: 1,
};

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

fn query(resource: &str) -> Query<'_> {
    Query {
        operation: "mail_search",
        account: "u@example.invalid",
        resource,
        filters: "{}",
        ordering: "received_at_desc,uid_desc",
    }
}

#[test]
fn references_check_current_access_and_return_only_values() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'], history_seconds = 60 }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], past_seconds = 60, future_seconds = 0 }",
    );
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(1_000));
    let now = epoch(&clock);
    let message_id = ResourceKind::Message.encode(b"imap:INBOX:7:42").unwrap();
    let message_key = ResourceKind::Message.decode(&message_id).unwrap();
    let occurrence_id = ResourceKind::Event.encode(b"cal:work:event:1").unwrap();
    let occurrence_key = ResourceKind::Event.decode(&occurrence_id).unwrap();

    assert_eq!(
        ready
            .resolve_message(&message_key, now, |key| {
                assert_eq!(key.as_bytes(), b"imap:INBOX:7:42");
                Ok(Some(Message {
                    resource: "INBOX".to_owned(),
                    received_at: now,
                    value: "message",
                }))
            })
            .unwrap(),
        "message"
    );
    assert_eq!(
        ready
            .resolve_occurrence(&occurrence_key, now, |key| {
                assert_eq!(key.as_bytes(), b"cal:work:event:1");
                Ok(Some(Occurrence {
                    resource: "work".to_owned(),
                    start: now - 30,
                    end: now,
                    value: "occurrence",
                }))
            })
            .unwrap(),
        "occurrence"
    );

    assert_eq!(
        ready.resolve_message(&message_key, now, |_| Ok(Some(Message {
            resource: "Sent".to_owned(),
            received_at: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        ready.resolve_occurrence(&occurrence_key, now, |_| Ok(Some(Occurrence {
            resource: "home".to_owned(),
            start: now - 30,
            end: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        ready.resolve_message(&message_key, now, |_| Ok(None::<Message<()>>)),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        ready.resolve_occurrence(&occurrence_key, now, |_| Ok(None::<Occurrence<()>>)),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        ready.resolve_message::<()>(&message_key, now, |_| Err(UpstreamFailure)),
        Err(UpstreamFailure)
    );
    assert_eq!(
        ready.resolve_occurrence::<()>(&occurrence_key, now, |_| Err(UpstreamFailure)),
        Err(UpstreamFailure)
    );

    let changed = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['Archive'] }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['home'] }",
    );
    assert_eq!(
        changed.resolve_message(&message_key, now, |_| Ok(Some(Message {
            resource: "INBOX".to_owned(),
            received_at: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        changed.resolve_occurrence(&occurrence_key, now, |_| Ok(Some(Occurrence {
            resource: "work".to_owned(),
            start: now - 30,
            end: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );

    clock.checked_advance(Duration::from_secs(61)).unwrap();
    let later = epoch(&clock);
    assert_eq!(
        ready.resolve_message(&message_key, later, |_| Ok(Some(Message {
            resource: "INBOX".to_owned(),
            received_at: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        ready.resolve_occurrence(&occurrence_key, later, |_| Ok(Some(Occurrence {
            resource: "work".to_owned(),
            start: now - 30,
            end: now,
            value: (),
        }))),
        Err(ResourceUnavailable)
    );
}

#[test]
fn disabled_services_reject_references_and_positions_before_lookup() {
    let env = Environment::new().unwrap();
    let mail = prepared(&env, "mail = { username = 'u', credential = 'shared' }");
    let calendar = prepared(&env, "calendar = { username = 'u', credential = 'shared' }");
    let message_key = ResourceKind::Message
        .decode(&ResourceKind::Message.encode(b"message").unwrap())
        .unwrap();
    let event_key = ResourceKind::Event
        .decode(&ResourceKind::Event.encode(b"event").unwrap())
        .unwrap();
    let cursors = Cursors::new().unwrap();
    let token = cursors.issue(query("work"), 1).unwrap();

    let looked_up = Cell::new(false);
    assert_eq!(
        mail.resolve_occurrence(&event_key, 0, |_| {
            looked_up.set(true);
            Ok(None::<Occurrence<()>>)
        }),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        calendar.resolve_message(&message_key, 0, |_| {
            looked_up.set(true);
            Ok(None::<Message<()>>)
        }),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        mail.calendar_position(&cursors, query("work"), Some(&token), |_| {
            looked_up.set(true);
            Ok(Some("work".to_owned()))
        }),
        Err(ResourceUnavailable)
    );
    assert_eq!(
        calendar.folder_position(&cursors, query("INBOX"), Some(&token), |_| {
            looked_up.set(true);
            Ok(Some("INBOX".to_owned()))
        }),
        Err(ResourceUnavailable)
    );
    assert!(!looked_up.get());
}

#[test]
fn positions_check_page_one_policy_and_resume_with_fresh_resources() {
    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'] }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'] }",
    );
    let cursors = Cursors::new().unwrap();
    let folder = query("INBOX:7");
    let calendar = Query {
        operation: "calendar_search_events",
        ordering: "start,id",
        ..query("work:9")
    };
    let changed = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['Archive'] }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['home'] }",
    );
    let mail_token = cursors.issue(folder, 25).unwrap();
    let event_token = cursors.issue(calendar, 25).unwrap();
    for (token, offset) in [(None, 0), (Some(mail_token.as_str()), 25)] {
        let resolve = |q: Query<'_>| {
            assert_eq!(q.resource, folder.resource);
            assert_eq!(q.operation, folder.operation);
            assert_eq!(q.account, folder.account);
            assert_eq!(q.filters, folder.filters);
            assert_eq!(q.ordering, folder.ordering);
            Ok(Some("INBOX".to_owned()))
        };
        assert_eq!(
            ready.folder_position(&cursors, folder, token, resolve),
            Ok(offset)
        );
        assert_eq!(
            changed.folder_position(&cursors, folder, token, resolve),
            Err(ResourceUnavailable)
        );
        assert_eq!(
            ready.folder_position(&cursors, folder, token, |_| Ok(None)),
            Err(ResourceUnavailable)
        );
        assert_eq!(
            ready.folder_position(&cursors, folder, token, |_| Err(UpstreamFailure)),
            Err(UpstreamFailure)
        );
    }
    for (token, offset) in [(None, 0), (Some(event_token.as_str()), 25)] {
        let resolve = |q: Query<'_>| {
            assert_eq!(q.resource, calendar.resource);
            Ok(Some("work".to_owned()))
        };
        assert_eq!(
            ready.calendar_position(&cursors, calendar, token, resolve),
            Ok(offset)
        );
        assert_eq!(
            changed.calendar_position(&cursors, calendar, token, resolve),
            Err(ResourceUnavailable)
        );
        assert_eq!(
            ready.calendar_position(&cursors, calendar, token, |_| Ok(None)),
            Err(ResourceUnavailable)
        );
    }
    let other = Query {
        filters: "changed",
        ..folder
    };
    assert_eq!(
        ready.folder_position(&cursors, other, Some(&mail_token), |_| Ok(Some(
            "INBOX".into()
        ))),
        Err(InvalidArguments)
    );
}

fn message(resource: &str, received_at: i64, value: i32) -> Message<i32> {
    Message {
        resource: resource.into(),
        received_at,
        value,
    }
}

fn occurrence(resource: &str, start: i64, end: i64, value: i32) -> Occurrence<i32> {
    Occurrence {
        resource: resource.into(),
        start,
        end,
        value,
    }
}

fn paged<T>(size: PageSize, candidates: &[&T], offset: u32) -> (usize, bool, Option<u32>) {
    let page = size.fit(candidates, FRAMING, |_| 1).unwrap();
    (
        page.items.len(),
        page.truncated,
        page.next_offset(offset).unwrap(),
    )
}

#[test]
fn derived_authorization_filters_before_counts_offsets_and_lookahead() {
    let env = Environment::new().unwrap();
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(1_000));
    let now = epoch(&clock);
    let ready = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'], history_seconds = 60 }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'], past_seconds = 60, future_seconds = 0 }",
    );
    let messages = [
        message("Sent", now, 10),
        message("INBOX", now - 60, 11),
        message("INBOX", now - 61, 12),
        message("INBOX", now, 13),
        message("INBOX", now - 1, 16),
        message("Archive", now, 14),
        message("INBOX", now - 1000, 15),
    ];
    let occurrences = [
        occurrence("home", now - 10, now, 20),
        occurrence("work", now - 60, now - 59, 21),
        occurrence("work", now - 61, now - 60, 22),
        occurrence("work", now - 1, now, 23),
        occurrence("work", now - 2, now - 1, 25),
        occurrence("home", now - 1, now, 24),
        occurrence("work", now - 1000, now - 999, 26),
    ];
    let size = PageSize::new(Some(1)).unwrap();
    let mail_page = |offset| ready.message_candidates(&messages, now, offset, size);
    let calendar_page = |offset| ready.occurrence_candidates(&occurrences, now, offset, size);
    assert_eq!(ready.message_count(&messages, now), 3);
    assert_eq!(ready.occurrence_count(&occurrences, now), 3);
    assert_eq!(mail_page(0), vec![&11, &13]);
    assert_eq!(calendar_page(0), vec![&21, &23]);
    let page = paged(size, &mail_page(0), 0);
    assert_eq!(page, (1, true, Some(1)));
    let next = page.2.unwrap();
    assert_eq!(paged(size, &calendar_page(0), 0), (1, true, Some(1)));
    assert_eq!(paged(size, &mail_page(2), 2), (1, false, None));
    assert_eq!(paged(size, &calendar_page(2), 2), (1, false, None));
    assert!(mail_page(3).is_empty() && mail_page(u32::MAX).is_empty());
    assert!(calendar_page(3).is_empty() && calendar_page(u32::MAX).is_empty());

    clock.checked_advance(Duration::from_secs(50)).unwrap();
    let later = epoch(&clock);
    assert_eq!(ready.message_count(&messages, later), 2);
    assert_eq!(ready.occurrence_count(&occurrences, later), 2);
    let mail_page = |offset| ready.message_candidates(&messages, later, offset, size);
    let calendar_page = |offset| ready.occurrence_candidates(&occurrences, later, offset, size);
    assert_eq!(mail_page(0), vec![&13, &16]);
    assert_eq!(calendar_page(0), vec![&23, &25]);
    assert_eq!(mail_page(next), vec![&16]);
    assert_eq!(calendar_page(next), vec![&25]);

    let changed = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['Drafts'] }
         calendar = { username = 'u', credential = 'shared', allowed_calendars = ['personal'] }",
    );
    assert_eq!(changed.message_count(&messages, later), 0);
    assert_eq!(changed.occurrence_count(&occurrences, later), 0);
    assert!(changed
        .message_candidates(&messages, later, next, size)
        .is_empty());
    assert!(changed
        .occurrence_candidates(&occurrences, later, next, size)
        .is_empty());

    let mail = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = ['INBOX'] }",
    );
    let calendar = prepared(
        &env,
        "calendar = { username = 'u', credential = 'shared', allowed_calendars = ['work'] }",
    );
    assert_eq!(
        (
            mail.message_count(&messages, later),
            mail.occurrence_count(&occurrences, later)
        ),
        (5, 0)
    );
    assert_eq!(
        (
            calendar.message_count(&messages, later),
            calendar.occurrence_count(&occurrences, later)
        ),
        (0, 5)
    );
    assert!(mail
        .occurrence_candidates(&occurrences, later, 0, size)
        .is_empty());
    assert!(calendar
        .message_candidates(&messages, later, 0, size)
        .is_empty());
}

#[path = "authorization/availability.rs"]
mod availability_tests;
#[path = "authorization/drafts.rs"]
mod draft_tests;

#[test]
fn resumed_mail_search_drops_expired_lookahead_and_rechecks_folder() {
    use mcp::{contracts::MailSearchItem, registry::Capabilities};
    use serde_json::json;

    let env = Environment::new().unwrap();
    let ready = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', history_seconds = 60 }",
    );
    let revoked = prepared(
        &env,
        "mail = { username = 'u', credential = 'shared', allowed_folders = [] }",
    );
    let mut clock = ControlledClock::new(UNIX_EPOCH + Duration::from_secs(100));
    let caps = Capabilities {
        mail: true,
        ..Default::default()
    };
    let cursors = Cursors::new().unwrap();
    let q = query("INBOX:7");
    let ids = ["a", "b", "c"].map(|key| ResourceKind::Message.encode(key.as_bytes()).unwrap());
    let rows = [(100, 0), (90, 1), (40, 2)].map(|(received_at, index)| Message {
        resource: "INBOX".into(),
        received_at,
        value: (received_at, &ids[index]),
    });
    let search = |config: &ReadyConfig, now, input: serde_json::Value| {
        let args = caps
            .decode_mail_search(q.operation, &serde_json::to_vec(&input).unwrap())?
            .unwrap();
        let offset = config.folder_position(&cursors, q, args.page.cursor.as_deref(), |_| {
            Ok(Some("INBOX".into()))
        })?;
        let candidates = config.message_candidates(&rows, now, offset, args.page.page_size);
        let items: Vec<_> = candidates
            .into_iter()
            .map(|&(received_at, message_id)| MailSearchItem {
                message_id,
                from: "sender@example.invalid",
                subject: "test",
                unread: true,
                received_at,
                preview: None,
            })
            .collect();
        let result = caps.mail_search_result(q, &cursors, offset, &args, &items, 0)?;
        Ok::<_, mcp::error::ToolError>(serde_json::to_value(result).unwrap())
    };
    let first = search(&ready, epoch(&clock), json!({"page_size":1})).unwrap();
    let resume = json!({"page_size":1,"cursor":first["next_cursor"]});
    assert_eq!(ready.message_count(&rows, epoch(&clock)), 3);
    assert_eq!(
        search(&ready, epoch(&clock), resume.clone()).unwrap()["truncated"],
        true
    );

    clock.checked_advance(Duration::from_secs(1)).unwrap();
    let now = epoch(&clock);
    assert_eq!(ready.message_count(&rows, now), 2);
    let page = search(&ready, now, resume.clone()).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["message_id"], ids[1]);
    assert_eq!(page["truncated"], false);
    assert!(page.get("next_cursor").is_none());
    assert_eq!(search(&revoked, now, resume), Err(ResourceUnavailable));
}
