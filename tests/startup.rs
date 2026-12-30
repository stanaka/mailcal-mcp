#[path = "../src/config/mod.rs"]
mod config;
#[allow(dead_code)]
#[path = "common/environment.rs"]
mod environment;
#[path = "../src/policy.rs"]
pub mod policy;
#[path = "common/redaction.rs"]
mod redaction;

use config::{
    services::ConfigError,
    startup::{prepare, ReadyConfig, StartupError},
    CredentialError,
};
use environment::Environment;
use redaction::{check_diagnostics, markers::*};
use std::{fs, os::unix::fs::symlink, path::PathBuf, sync::Arc};

fn fixture() -> (Environment, PathBuf) {
    let env = Environment::new().unwrap();
    let root = env.credentials();
    #[cfg(target_os = "macos")]
    let root = root.canonicalize().unwrap();
    (env, root)
}

fn rejected(result: Result<ReadyConfig, StartupError>, expected: StartupError) {
    let err = result.unwrap_err();
    check_diagnostics(format!("{err} {err:?}").as_bytes()).unwrap();
    assert_eq!(err, expected);
}

#[test]
fn merged_accounts_share_one_file_without_http() {
    let (_env, root) = fixture();
    fs::write(root.join("shared"), BODY).unwrap();
    let input = format!(
        "mail = {{ username = '{ACCOUNT}', credential = 'shared', allowed_folders = ['INBOX'] }}
         calendar = {{ username = '{ADDRESS}', credential = 'unused', allowed_calendars = [] }}"
    );
    let entries = [
        ("MAILCAL_CALENDAR_CREDENTIAL", "shared"),
        ("MAILCAL_DRAFT_CREATION", "true"),
    ];
    let ready = prepare(&input, &entries, Some(&root), root.parent()).unwrap();
    check_diagnostics(format!("{ready:?}").as_bytes()).unwrap();
    assert!(ready.draft_creation && ready.http_bearer.is_none());
    assert!(!format!("{ready:?}").contains("INBOX"));
    let mail = ready.mail.unwrap();
    assert!(mail.read_policy.allows("INBOX"));
    assert!(!mail.read_policy.allows("Drafts"));
    let calendar = ready.calendar.unwrap();
    assert!(!calendar.read_policy.allows("work"));
    assert!(mail.username == ACCOUNT && calendar.username == ADDRESS);
    assert!(mail.credential.expose_secret() == BODY);
    assert!(Arc::ptr_eq(&mail.credential, &calendar.credential));
}

#[test]
fn independent_services_and_optional_bearer() {
    let (_env, root) = fixture();
    let mail = format!("mail = {{ username = '{ACCOUNT}', credential = 'm' }}");
    let calendar = format!("calendar = {{ username = '{ADDRESS}', credential = 'c' }}");
    let run = |input: &str| prepare(input, &[], None, Some(&root)).unwrap();
    fs::write(root.join("m"), BODY).unwrap();
    assert!(run(&mail).calendar.is_none());
    fs::write(root.join("c"), CALENDAR).unwrap();
    assert!(run(&calendar).mail.is_none());
    fs::write(root.join("token"), BEARER_TOKEN).unwrap();
    let ready = run(&format!(
        "http_bearer_credential = 'token'\n{mail}\n{calendar}"
    ));
    check_diagnostics(format!("{ready:#?}").as_bytes()).unwrap();
    assert!(ready.mail.unwrap().credential.expose_secret() == BODY);
    assert!(ready.calendar.unwrap().credential.expose_secret() == CALENDAR);
    assert!(ready.http_bearer.unwrap().expose_secret() == BEARER_TOKEN);
}

#[test]
fn invalid_overrides_fail_before_file_access() {
    let (_env, root) = fixture();
    let input = format!("mail = {{ username = '{ACCOUNT}', credential = 'missing' }}");
    rejected(
        prepare(
            &input,
            &[("MAILCAL_HTTP_TOKEN", BEARER_TOKEN)],
            Some(&root),
            None,
        ),
        StartupError::Config(ConfigError::InvalidOverride),
    );
}

#[test]
fn any_required_file_can_block_startup() {
    use CredentialError::{InvalidContents, Unavailable};
    let (_env, root) = fixture();
    fs::write(root.join("valid"), BODY).unwrap();
    let outside = root.parent().unwrap().join("outside");
    fs::write(&outside, BEARER_TOKEN).unwrap();
    let input = format!(
        "mail = {{ username = '{ACCOUNT}', credential = 'valid' }}
         calendar = {{ username = '{ADDRESS}', credential = 'valid' }}"
    );
    for key in [
        "MAILCAL_MAIL_CREDENTIAL",
        "MAILCAL_CALENDAR_CREDENTIAL",
        "MAILCAL_HTTP_BEARER_CREDENTIAL",
    ] {
        let file = root.join(key);
        let check = |error| {
            rejected(
                prepare(&input, &[(key, key)], Some(&root), None),
                StartupError::Credential(error),
            )
        };
        check(Unavailable);
        fs::write(&file, "").unwrap();
        check(InvalidContents);
        fs::write(&file, format!("{AUTHORIZATION}\n{BEARER_TOKEN}")).unwrap();
        check(InvalidContents);
        fs::remove_file(&file).unwrap();
        symlink(&outside, &file).unwrap();
        check(Unavailable);
    }
}

#[test]
fn retains_time_policies_after_overrides_and_redacts_debug() {
    let (_env, root) = fixture();
    fs::write(root.join("shared"), BODY).unwrap();
    let input = "mail = { username = 'old', credential = 'missing', start_at = 0, end_at = 10, history_seconds = 5 }
         calendar = { username = 'old', credential = 'missing', start_at = -10, end_at = 10, past_seconds = 5, future_seconds = 5 }";
    let entries = [
        ("MAILCAL_MAIL_USERNAME", ACCOUNT),
        ("MAILCAL_MAIL_CREDENTIAL", "shared"),
        ("MAILCAL_CALENDAR_USERNAME", ADDRESS),
        ("MAILCAL_CALENDAR_CREDENTIAL", "shared"),
    ];
    let ready = prepare(input, &entries, Some(&root), None).unwrap();
    check_diagnostics(format!("{ready:#?}").as_bytes()).unwrap();
    assert_eq!(
        format!("{:?}", ready.mail.as_ref().unwrap()),
        "ReadyAccount([redacted])"
    );
    let mail = ready.mail.unwrap();
    assert!(mail.time_policy.allows_receipt(5, 0));
    assert!(!mail.time_policy.allows_receipt(5, 10));
    let calendar = ready.calendar.unwrap();
    assert!(calendar.time_policy.allows_occurrence(0, -5, 5));
    assert!(!calendar.time_policy.allows_occurrence(0, -6, 5));
    assert!(!calendar.time_policy.allows_occurrence(0, -5, 6));
    assert!(Arc::ptr_eq(&mail.credential, &calendar.credential));
}

#[test]
fn invalid_time_policy_fails_before_file_access() {
    let (_env, root) = fixture();
    for input in [
        "mail = { username = 'u', credential = 'missing', history_seconds = -1 }",
        "calendar = { username = 'u', credential = 'missing', start_at = 10, end_at = 10 }",
    ] {
        rejected(
            prepare(input, &[], Some(&root), None),
            StartupError::Config(ConfigError::InvalidFields),
        );
    }
}
