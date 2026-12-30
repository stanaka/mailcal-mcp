#[path = "../src/config/mod.rs"]
pub mod config;
#[path = "../src/policy.rs"]
pub mod policy;
#[path = "common/redaction.rs"]
mod redaction;

use config::services::{parse, ConfigError};
use redaction::{check_diagnostics, markers::*};
use std::error::Error;

const CAL: &str = "[calendar]\nusername='reader'\ncredential='shared'";

fn rejected(input: &str) -> ConfigError {
    let error = parse(input).unwrap_err();
    check_diagnostics(format!("{error} {error:#?}").as_bytes()).unwrap();
    assert!(error.source().is_none());
    error
}

#[test]
fn calendar_alone_cannot_enable_drafts() {
    let services = parse(CAL).unwrap();
    assert!(services.mail.is_none() && services.calendar.is_some() && !services.draft_creation);
    assert_eq!(
        rejected(&format!("draft_creation=true\n{CAL}")),
        ConfigError::DraftsWithoutMail
    );
    assert_eq!(rejected(""), ConfigError::NoService);
}

#[test]
fn shared_or_separate_references_and_explicit_permissions() {
    for name in ["shared", AUTHORIZATION] {
        let services = parse(&format!(
            "draft_creation=true\nhttp_bearer_credential='{BEARER_TOKEN}'\n{CAL}\n[mail]\nusername='{ACCOUNT}'\ncredential='{name}'"
        )).unwrap();
        check_diagnostics(format!("{services:#?}").as_bytes()).unwrap();
        assert!(services.draft_creation);
        assert!(services.http_bearer_credential.unwrap().as_str() == BEARER_TOKEN);
        assert_eq!(services.calendar.unwrap().credential.as_str(), "shared");
        let mail = services.mail.unwrap();
        assert!(mail.username == ACCOUNT && mail.credential.as_str() == name);
    }
}

#[test]
fn rejects_unknown_fields_secrets_malformed_input_and_invalid_references() {
    for extra in [
        "draft_creation='true'",
        "mail=[]",
        "mail={}",
        "mail.username='user'",
        "mail.credential='valid'",
        "http_bearer_credential=''",
        "http_bearer_credential='../x'",
        &format!("token='{BEARER_TOKEN}'"),
        &format!("authorization='{AUTHORIZATION}'"),
        &format!("http_bearer_credential='{BEARER_TOKEN}"),
    ] {
        rejected(&format!("{extra}\n{CAL}"));
    }
    for extra in [
        "typo=true",
        "username='duplicate'",
        "[calendar]",
        &format!("password='{BEARER_TOKEN}'"),
    ] {
        rejected(&format!("{CAL}\n{extra}"));
    }
    for invalid in ["../x", "", &"a".repeat(256)] {
        rejected(&CAL.replace("shared", invalid));
    }
}

#[test]
fn bounds_username_document_and_nesting() {
    for invalid in [" ", "bad\\r\\nname", &"é".repeat(513)] {
        assert_eq!(
            rejected(&CAL.replace("'reader'", &format!("\"{invalid}\""))),
            ConfigError::InvalidUsername
        );
    }
    let mut input = CAL.replace("reader", &"é".repeat(512));
    input.push_str(&" ".repeat(65536 - input.len()));
    parse(&input).unwrap();
    assert_eq!(rejected(&(input + " ")), ConfigError::TooLarge);
    rejected(&format!("{}key=1", "nested.".repeat(1000)));
}

#[test]
fn time_policies_intersect_absolute_rolling_and_service_specific_bounds() {
    let services = parse(
        "mail = { username = 'u', credential = 'c', start_at = -10, end_at = 15, history_seconds = 5 }
         calendar = { username = 'u', credential = 'c', start_at = -10, end_at = 20, past_seconds = 5, future_seconds = 6 }",
    )
    .unwrap();
    let mail = services.mail.unwrap().time_policy;
    assert!(mail.allows_receipt(10, 5) && mail.allows_receipt(10, 10));
    assert!(!mail.allows_receipt(10, 4) && !mail.allows_receipt(10, 11));
    assert!(!mail.allows_receipt(10, 15));
    let calendar = services.calendar.unwrap().time_policy;
    assert!(calendar.allows_occurrence(10, 5, 16));
    assert!(!calendar.allows_occurrence(10, 4, 15));
    assert!(!calendar.allows_occurrence(10, 5, 17));
    assert!(!calendar.allows_occurrence(10, 5, 5));

    let omitted = parse("mail = { username = 'u', credential = 'c' }").unwrap();
    let mail = omitted.mail.unwrap().time_policy;
    assert!(mail.allows_receipt(0, -100) && mail.allows_receipt(0, 100));
    let defaults = parse("calendar = { username = 'u', credential = 'c' }").unwrap();
    let calendar = defaults.calendar.unwrap().time_policy;
    assert!(calendar.allows_occurrence(0, -100000, 100000));
}

#[test]
fn accepts_zero_durations_zero_and_negative_epoch_bounds() {
    let services = parse(
        "mail = { username = 'u', credential = 'c', start_at = 0, end_at = 10 }
         calendar = { username = 'u', credential = 'c', start_at = -10, end_at = 0 }",
    )
    .unwrap();
    let mail = services.mail.unwrap().time_policy;
    assert!(mail.allows_receipt(100, 0) && !mail.allows_receipt(100, 10));
    let calendar = services.calendar.unwrap().time_policy;
    assert!(calendar.allows_occurrence(100, -5, -1));
    assert!(!calendar.allows_occurrence(100, -5, 1));
    parse("mail={username='u',credential='c',history_seconds=0}").unwrap();
    parse("calendar={username='u',credential='c',past_seconds=0,future_seconds=0}").unwrap();
}

#[test]
fn rejects_malformed_negative_and_cross_service_time_policies() {
    for input in [
        "mail={username='u',credential='c',start_at='0'}",
        "mail={username='u',credential='c',end_at=1.5}",
        "mail={username='u',credential='c',history_seconds=true}",
        "mail={username='u',credential='c',start_at=10,end_at=10}",
        "mail={username='u',credential='c',start_at=11,end_at=10}",
        "mail={username='u',credential='c',history_seconds=-1}",
        "mail={username='u',credential='c',past_seconds=1}",
        "mail={username='u',credential='c',future_seconds=1}",
        "calendar={username='u',credential='c',start_at=[]}",
        "calendar={username='u',credential='c',past_seconds='1'}",
        "calendar={username='u',credential='c',future_seconds=-1}",
        "calendar={username='u',credential='c',start_at=0,end_at=-1}",
        "calendar={username='u',credential='c',start_at=0,end_at=0}",
        "calendar={username='u',credential='c',history_seconds=1}",
    ] {
        assert_eq!(rejected(input), ConfigError::InvalidFields);
    }
}
