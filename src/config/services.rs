use super::CredentialName;
use crate::policy::{CalendarPolicy, MailPolicy};
use std::{collections::BTreeSet, fmt};
use toml::{Table, Value};

#[derive(Debug)]
pub struct Services {
    pub mail: Option<Account<MailPolicy>>,
    pub calendar: Option<Account<CalendarPolicy>>,
    pub draft_creation: bool,
    pub http_bearer_credential: Option<CredentialName>,
}

pub struct Account<P> {
    pub username: String,
    pub credential: CredentialName,
    pub read_policy: ReadPolicy,
    pub time_policy: P,
}

pub struct ReadPolicy {
    allowed: Option<BTreeSet<String>>,
}

impl ReadPolicy {
    pub fn allows(&self, identifier: &str) -> bool {
        if !valid_identifier(identifier) {
            return false;
        }
        match &self.allowed {
            Some(allowed) => allowed.contains(identifier),
            None => true,
        }
    }
}

impl fmt::Debug for ReadPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadPolicy([redacted])")
    }
}

pub(crate) fn valid_identifier(value: &str) -> bool {
    value.len() <= 4096 && !value.trim().is_empty() && !value.contains(char::is_control)
}

impl<P> fmt::Debug for Account<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Account([redacted])")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    TooLarge,
    InvalidToml,
    InvalidFields,
    InvalidOverride,
    InvalidUsername,
    InvalidCredential,
    NoService,
    DraftsWithoutMail,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "configuration error ({self:?})")
    }
}

impl std::error::Error for ConfigError {}

use ConfigError::*;

pub fn parse(input: &str) -> Result<Services, ConfigError> {
    parse_with_overrides(input, &[])
}

/// Supply only MAILCAL_ entries, preserving duplicates for validation.
pub fn parse_with_overrides(
    input: &str,
    overrides: &[(&str, &str)],
) -> Result<Services, ConfigError> {
    if input.len() > 64 * 1024 {
        return Err(TooLarge);
    }
    let mut table = input.parse::<Table>().map_err(|_| InvalidToml)?;
    super::overrides::apply(&mut table, overrides)?;
    validate(table)
}

fn validate(mut table: Table) -> Result<Services, ConfigError> {
    let mail = table
        .remove("mail")
        .map(|value| account(value, "allowed_folders", mail_policy))
        .transpose()?;
    let calendar = table
        .remove("calendar")
        .map(|value| account(value, "allowed_calendars", calendar_policy))
        .transpose()?;
    let draft_creation = match table.remove("draft_creation") {
        Some(Value::Boolean(enabled)) => enabled,
        None => false,
        _ => return Err(InvalidFields),
    };
    let http_bearer_credential = table
        .remove("http_bearer_credential")
        .map(credential)
        .transpose()?;
    if !table.is_empty() {
        return Err(InvalidFields);
    }
    if mail.is_none() && calendar.is_none() {
        return Err(NoService);
    }
    if draft_creation && mail.is_none() {
        return Err(DraftsWithoutMail);
    }
    Ok(Services {
        mail,
        calendar,
        draft_creation,
        http_bearer_credential,
    })
}

fn account<P>(
    value: Value,
    allowlist_field: &str,
    policy: fn(&mut Table) -> Result<P, ConfigError>,
) -> Result<Account<P>, ConfigError> {
    let Value::Table(mut fields) = value else {
        return Err(InvalidFields);
    };
    let Some(Value::String(username)) = fields.remove("username") else {
        return Err(InvalidFields);
    };
    if username.len() > 1024 || username.trim().is_empty() || username.contains(char::is_control) {
        return Err(InvalidUsername);
    }
    let credential = credential(fields.remove("credential").ok_or(InvalidFields)?)?;
    let read_policy = read_policy(fields.remove(allowlist_field))?;
    let time_policy = policy(&mut fields)?;
    if !fields.is_empty() {
        return Err(InvalidFields);
    }
    Ok(Account {
        username,
        credential,
        read_policy,
        time_policy,
    })
}

fn optional_i64(fields: &mut Table, key: &str) -> Result<Option<i64>, ConfigError> {
    match fields.remove(key) {
        None => Ok(None),
        Some(Value::Integer(value)) => Ok(Some(value)),
        Some(_) => Err(InvalidFields),
    }
}

fn mail_policy(fields: &mut Table) -> Result<MailPolicy, ConfigError> {
    let start = optional_i64(fields, "start_at")?;
    let end = optional_i64(fields, "end_at")?;
    let history = optional_i64(fields, "history_seconds")?;
    MailPolicy::new(start, end, history).ok_or(InvalidFields)
}

fn calendar_policy(fields: &mut Table) -> Result<CalendarPolicy, ConfigError> {
    let start = optional_i64(fields, "start_at")?;
    let end = optional_i64(fields, "end_at")?;
    let past = optional_i64(fields, "past_seconds")?;
    let future = optional_i64(fields, "future_seconds")?;
    CalendarPolicy::new(start, end, past, future).ok_or(InvalidFields)
}

fn read_policy(value: Option<Value>) -> Result<ReadPolicy, ConfigError> {
    let Some(value) = value else {
        return Ok(ReadPolicy { allowed: None });
    };
    let Value::Array(values) = value else {
        return Err(InvalidFields);
    };
    let mut allowed = BTreeSet::new();
    for value in values {
        let Value::String(identifier) = value else {
            return Err(InvalidFields);
        };
        if !valid_identifier(&identifier) || !allowed.insert(identifier) {
            return Err(InvalidFields);
        }
    }
    Ok(ReadPolicy {
        allowed: Some(allowed),
    })
}

fn credential(value: Value) -> Result<CredentialName, ConfigError> {
    value
        .as_str()
        .ok_or(InvalidFields)?
        .parse()
        .map_err(|_| InvalidCredential)
}

#[test]
fn minimal_mail_configuration_defaults_to_read_only() {
    let services = parse("mail = { username = 'user', credential = 'name' }").unwrap();
    assert!(!services.draft_creation);
    assert!(services.calendar.is_none());
    assert!(services.http_bearer_credential.is_none());
    let mail = services.mail.unwrap();
    assert_eq!(mail.username, "user");
    assert_eq!(mail.credential.as_str(), "name");
    assert!(mail.time_policy.allows_receipt(0, 0));
}

#[test]
fn read_allowlists_are_independent_exact_and_default_to_all() {
    let omitted =
        parse("[mail]\nusername='u'\ncredential='c'\n[calendar]\nusername='u'\ncredential='c'")
            .unwrap();
    let mail = omitted.mail.unwrap();
    let calendar = omitted.calendar.unwrap();
    assert!(mail.read_policy.allows("INBOX"));
    assert!(mail.read_policy.allows("Archive/2025"));
    assert!(calendar.read_policy.allows("work"));
    assert!(!mail.read_policy.allows(""));
    assert!(!mail.read_policy.allows("  "));
    assert!(!mail.read_policy.allows("bad\nname"));
    assert!(!mail.read_policy.allows(&"x".repeat(4097)));

    let restricted = parse(
        "draft_creation=true\n[mail]\nusername='u'\ncredential='c'\nallowed_folders=['INBOX','Archive/2025']\n[calendar]\nusername='u'\ncredential='c'\nallowed_calendars=['Work']",
    )
    .unwrap();
    assert!(restricted.draft_creation);
    let mail = restricted.mail.unwrap();
    assert!(mail.read_policy.allows("INBOX"));
    assert!(mail.read_policy.allows("Archive/2025"));
    assert!(!mail.read_policy.allows("inbox"));
    assert!(!mail.read_policy.allows("Archive/*"));
    assert!(!mail.read_policy.allows("Archive/2025 "));
    assert!(!mail.read_policy.allows("Drafts"));
    let calendar = restricted.calendar.unwrap();
    assert!(calendar.read_policy.allows("Work"));
    assert!(!calendar.read_policy.allows("work"));
    assert!(!calendar.read_policy.allows("Work Calendar"));
    assert!(!calendar.read_policy.allows("Other"));

    let inbox_only =
        parse("draft_creation=true\nmail={username='u',credential='c',allowed_folders=['INBOX']}")
            .unwrap();
    assert!(inbox_only.draft_creation);
    let policy = inbox_only.mail.unwrap().read_policy;
    assert!(policy.allows("INBOX"));
    assert!(!policy.allows("INBOX/Sub"));
    assert!(!policy.allows("Drafts"));

    let empty = parse(
        "draft_creation=true\nmail={username='u',credential='c',allowed_folders=[]}\ncalendar={username='u',credential='c',allowed_calendars=[]}",
    )
    .unwrap();
    assert!(empty.draft_creation);
    assert!(!empty.mail.unwrap().read_policy.allows("INBOX"));
    assert!(!empty.calendar.unwrap().read_policy.allows("work"));
}

#[test]
fn rejects_malformed_and_cross_service_allowlists_with_exact_bounds() {
    let exact_bytes = "é".repeat(2048);
    let valid = parse(&format!(
        "mail={{username='u',credential='c',allowed_folders=['{exact_bytes}']}}"
    ))
    .unwrap();
    assert!(valid.mail.unwrap().read_policy.allows(&exact_bytes));

    let over_bytes = "é".repeat(2049);
    let over_ascii = "x".repeat(4097);
    for input in [
        "mail={username='u',credential='c',allowed_folders='INBOX'}".to_string(),
        "mail={username='u',credential='c',allowed_folders=[1]}".to_string(),
        "mail={username='u',credential='c',allowed_folders=true}".to_string(),
        "mail={username='u',credential='c',allowed_folders=['']}".to_string(),
        "mail={username='u',credential='c',allowed_folders=['  ']}".to_string(),
        "mail={username='u',credential='c',allowed_folders=[\"bad\\tname\"]}".to_string(),
        "mail={username='u',credential='c',allowed_folders=['INBOX','INBOX']}".to_string(),
        format!("mail={{username='u',credential='c',allowed_folders=['{over_bytes}']}}"),
        format!("mail={{username='u',credential='c',allowed_folders=['{over_ascii}']}}"),
        "mail={username='u',credential='c',allowed_calendars=['INBOX']}".to_string(),
        "calendar={username='u',credential='c',allowed_folders=['work']}".to_string(),
        "calendar={username='u',credential='c',allowed_calendars=['Work','Work']}".to_string(),
    ] {
        let error = parse(&input).unwrap_err();
        assert_eq!(error, InvalidFields);
    }
}

#[test]
fn read_policy_debug_is_redacted() {
    let services =
        parse("mail={username='u',credential='c',allowed_folders=['secret-folder-marker']}")
            .unwrap();
    assert!(!format!("{services:#?}").contains("secret-folder-marker"));
    let mail = services.mail.unwrap();
    assert_eq!(format!("{:?}", mail.read_policy), "ReadPolicy([redacted])");
    assert!(!format!("{mail:?}").contains("secret-folder-marker"));
}
