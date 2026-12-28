use super::CredentialName;
use std::fmt;
use toml::{Table, Value};

#[derive(Debug)]
pub struct Services {
    pub mail: Option<Account>,
    pub calendar: Option<Account>,
    pub draft_creation: bool,
    pub http_bearer_credential: Option<CredentialName>,
}

pub struct Account {
    pub username: String,
    pub credential: CredentialName,
}

impl fmt::Debug for Account {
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
    let mail = table.remove("mail").map(account).transpose()?;
    let calendar = table.remove("calendar").map(account).transpose()?;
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

fn account(value: Value) -> Result<Account, ConfigError> {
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
    if !fields.is_empty() {
        return Err(InvalidFields);
    }
    Ok(Account {
        username,
        credential,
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
}
