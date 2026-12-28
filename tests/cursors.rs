#[path = "../src/mcp/mod.rs"]
pub mod mcp;
#[path = "common/redaction.rs"]
mod redaction;

use mcp::cursor::{Cursors, Query};
use mcp::error::{RetryGuidance, ToolError::*};
use redaction::{check_diagnostics, markers::*};

const Q: Query = Query {
    operation: "mail_search",
    account: ACCOUNT,
    resource: "inbox",
    filters: SUBJECT,
    ordering: "uid-desc",
};

#[test]
fn every_page_requires_current_access() {
    let keys = Cursors::new().unwrap();
    let token = keys.issue(Q, 1).unwrap();
    for (page, offset) in [(None, 0), (Some(token.as_str()), 1)] {
        assert_eq!(keys.position(Q, page, |_| Ok(())), Ok(offset));
        assert_eq!(
            keys.position(Q, page, |q| {
                assert_eq!(q.resource, Q.resource);
                Err(ResourceUnavailable)
            }),
            Err(ResourceUnavailable)
        );
    }
}

#[test]
fn binds_each_field_and_instance() {
    let keys = Cursors::new().unwrap();
    let token = keys.issue(Q, 25).unwrap();
    check_diagnostics(token.as_bytes()).unwrap();
    let resume = |keys: &Cursors, query| keys.position(query, Some(&token), |_| Ok(()));
    assert_eq!(resume(&Cursors::new().unwrap(), Q), Err(InvalidArguments));
    for query in [
        Query {
            operation: "calendar_search_events",
            ..Q
        },
        Query {
            account: ADDRESS,
            ..Q
        },
        Query {
            resource: CALENDAR,
            ..Q
        },
        Query { filters: BODY, ..Q },
        Query {
            ordering: "uid-asc",
            ..Q
        },
        Query {
            resource: "inbo",
            filters: &format!("x{SUBJECT}"),
            ..Q
        },
    ] {
        assert_eq!(resume(&keys, query), Err(InvalidArguments));
    }
}

#[test]
fn enforces_byte_and_offset_limits() {
    let keys = Cursors::new().unwrap();
    let max = Query {
        filters: &"é".repeat(4096),
        ..Q
    };
    let token = keys.issue(max, 1_000_000).unwrap();
    assert_eq!(keys.position(max, Some(&token), |_| Ok(())), Ok(1_000_000));
    for offset in [0, 1_000_001, u32::MAX] {
        assert_eq!(keys.issue(Q, offset), Err(InvalidArguments));
    }
    for filters in ["", &"a".repeat(8193)] {
        let query = Query { filters, ..Q };
        assert_eq!(keys.issue(query, 1), Err(InvalidArguments));
        assert_eq!(
            keys.position(query, None, |_| Ok(())),
            Err(InvalidArguments)
        );
    }
}

#[test]
fn rejects_noncanonical_or_modified_tokens_without_echo() {
    let keys = Cursors::new().unwrap();
    let token = keys.issue(Q, 10).unwrap();
    assert!(token.starts_with("v1.0000000a."));
    assert_eq!(token.len(), 76);
    let reject = |value: &str| {
        let error = keys.position(Q, Some(value), |_| Ok(())).unwrap_err();
        assert_eq!(error, InvalidArguments);
        assert_eq!(error.retry(), RetryGuidance::DoNotRetry);
        check_diagnostics(format!("{error:?} {error}").as_bytes()).unwrap();
    };
    for value in [
        "",
        PROTOCOL_ERROR,
        &token[..75],
        &format!("{token}0"),
        &token.replace("v1.", "v2."),
        &token.replace("0a.", "0A."),
        &format!("v1.{}{}", "é".repeat(4), &token[11..]),
    ] {
        reject(value);
    }
    for index in 0..token.len() {
        let mut changed = token.clone().into_bytes();
        changed[index] = if changed[index] == b'0' { b'1' } else { b'0' };
        reject(&String::from_utf8(changed).unwrap());
    }
}
