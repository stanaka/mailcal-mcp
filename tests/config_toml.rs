#[path = "../src/config/mod.rs"]
pub mod config;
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
