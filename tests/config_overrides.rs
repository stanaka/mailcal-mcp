#[path = "../src/config/mod.rs"]
pub mod config;
#[path = "../src/policy.rs"]
pub mod policy;
#[path = "common/redaction.rs"]
mod redaction;

use config::services::{parse_with_overrides as parse, ConfigError};
use redaction::{check_diagnostics, markers::*};

const CAL: &str = "calendar = { username = 'reader', credential = 'old' }";
const DRAFTS: &str = "MAILCAL_DRAFT_CREATION";
const MAIL_USER: &str = "MAILCAL_MAIL_USERNAME";
const MAIL_KEY: &str = "MAILCAL_MAIL_CREDENTIAL";

fn rejected(input: &str, entries: &[(&str, &str)]) -> ConfigError {
    let error = parse(input, entries).unwrap_err();
    check_diagnostics(format!("{error} {error:#?}").as_bytes()).unwrap();
    error
}

#[test]
fn overrides_complete_accounts_and_replace_toml_before_validation() {
    let input = format!("http_bearer_credential='old'\ndraft_creation=false\n{CAL}");
    for name in ["shared", AUTHORIZATION] {
        let services = parse(
            &input,
            &[
                (DRAFTS, "true"),
                (MAIL_KEY, name),
                (MAIL_USER, ACCOUNT),
                ("MAILCAL_CALENDAR_USERNAME", ADDRESS),
                ("MAILCAL_CALENDAR_CREDENTIAL", "shared"),
                ("MAILCAL_HTTP_BEARER_CREDENTIAL", BEARER_TOKEN),
            ],
        )
        .unwrap();
        check_diagnostics(format!("{services:#?}").as_bytes()).unwrap();
        assert!(services.draft_creation);
        assert!(services.http_bearer_credential.unwrap().as_str() == BEARER_TOKEN);
        let mail = services.mail.unwrap();
        assert!(mail.username == ACCOUNT && mail.credential.as_str() == name);
        let calendar = services.calendar.unwrap();
        assert!(calendar.username == ADDRESS && calendar.credential.as_str() == "shared");
    }
}

#[test]
fn permissions_require_exact_booleans_and_mail() {
    let input = format!("draft_creation=true\n{CAL}");
    assert!(!parse(&input, &[(DRAFTS, "false")]).unwrap().draft_creation);
    assert_eq!(
        rejected(CAL, &[(DRAFTS, "true")]),
        ConfigError::DraftsWithoutMail
    );
    for raw in ["", "1", "True", "false ", BEARER_TOKEN] {
        rejected(CAL, &[(DRAFTS, raw)]);
    }
    rejected(
        &format!("draft_creation='true'\n{CAL}"),
        &[(DRAFTS, "false")],
    );
}

#[test]
fn rejects_duplicates_unknown_names_secrets_and_invalid_accounts() {
    for key in [
        "MAILCAL_",
        "MAILCAL_mail_username",
        "MAILCAL_DRAFT_CREATION ",
        "MAILCAL_MAIL_PASSWORD",
        "MAILCAL_HTTP_BEARER_TOKEN",
        &format!("MAILCAL_{ACCOUNT}"),
    ] {
        assert_eq!(
            rejected(CAL, &[(key, BEARER_TOKEN)]),
            ConfigError::InvalidOverride
        );
    }
    rejected(CAL, &[(DRAFTS, "false"), (DRAFTS, "false")]);
    rejected(CAL, &[(MAIL_USER, ACCOUNT)]);
    rejected(CAL, &[("MAILCAL_CALENDAR_USERNAME", &"a".repeat(1025))]);
    rejected(
        CAL,
        &[("MAILCAL_CALENDAR_USERNAME", &format!("{ACCOUNT}\r"))],
    );
    rejected(CAL, &[("MAILCAL_HTTP_BEARER_CREDENTIAL", "../key")]);
    rejected(CAL, &[(MAIL_USER, ACCOUNT), (MAIL_KEY, "")]);
    rejected(
        &format!("password='{BEARER_TOKEN}'\n{CAL}"),
        &[(DRAFTS, "false")],
    );
}

#[test]
fn time_policy_fields_have_no_overrides_and_survive_account_overrides() {
    for key in [
        "MAILCAL_MAIL_START_AT",
        "MAILCAL_MAIL_HISTORY_SECONDS",
        "MAILCAL_CALENDAR_PAST_SECONDS",
    ] {
        assert_eq!(rejected(CAL, &[(key, "1")]), ConfigError::InvalidOverride);
    }
    let services = parse(
        "mail = { username = 'old', credential = 'c', start_at = 0, end_at = 10 }",
        &[(MAIL_USER, ACCOUNT)],
    )
    .unwrap();
    let mail = services.mail.unwrap();
    assert_eq!(mail.username, ACCOUNT);
    assert!(mail.time_policy.allows_receipt(1, 0));
    assert!(!mail.time_policy.allows_receipt(1, 10));
}
