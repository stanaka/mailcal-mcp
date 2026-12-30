use super::{
    credential_directory, load_credential,
    services::{parse_with_overrides, Account, ConfigError, ReadPolicy},
    Credential, CredentialError, CredentialName,
};
use std::{collections::HashMap, fmt, path::Path, sync::Arc};

#[derive(Debug)]
pub struct ReadyConfig {
    pub mail: Option<ReadyAccount>,
    pub calendar: Option<ReadyAccount>,
    pub draft_creation: bool,
    pub http_bearer: Option<Arc<Credential>>,
}

pub struct ReadyAccount {
    pub username: String,
    pub credential: Arc<Credential>,
    pub read_policy: ReadPolicy,
}

impl fmt::Debug for ReadyAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadyAccount([redacted])")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartupError {
    Config(ConfigError),
    Credential(CredentialError),
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(e) => e.fmt(f),
            Self::Credential(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for StartupError {}

/// Validate merged settings and load all required files before returning.
pub fn prepare(
    input: &str,
    overrides: &[(&str, &str)],
    explicit: Option<&Path>,
    credentials_directory: Option<&Path>,
) -> Result<ReadyConfig, StartupError> {
    let services = parse_with_overrides(input, overrides).map_err(StartupError::Config)?;
    let root =
        credential_directory(explicit, credentials_directory).map_err(StartupError::Credential)?;

    // Read each shared name once, even if deployment rotates a file during startup.
    let mut files = HashMap::new();
    let mut resolve = |name: CredentialName| {
        if let Some(value) = files.get(name.as_str()) {
            return Ok(Arc::clone(value));
        }
        let value = Arc::new(load_credential(root, &name).map_err(StartupError::Credential)?);
        files.insert(name.as_str().to_owned(), Arc::clone(&value));
        Ok(value)
    };
    let mut account = |account: Account| {
        Ok(ReadyAccount {
            username: account.username,
            credential: resolve(account.credential)?,
            read_policy: account.read_policy,
        })
    };
    Ok(ReadyConfig {
        mail: services.mail.map(&mut account).transpose()?,
        calendar: services.calendar.map(account).transpose()?,
        draft_creation: services.draft_creation,
        http_bearer: services.http_bearer_credential.map(resolve).transpose()?,
    })
}
