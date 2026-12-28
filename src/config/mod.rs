mod credential_name;
mod loader;
mod overrides;
pub mod services;
// Integration tests include config by path and exercise different subsets.
#[cfg_attr(test, allow(dead_code))]
pub mod startup;

pub use credential_name::CredentialName;
pub use loader::{load_credential, Credential};
use std::{fmt, path::Path};

#[derive(Debug, PartialEq, Eq)]
pub enum CredentialError {
    InvalidName,
    InvalidDirectory,
    Unavailable,
    InvalidContents,
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidName => "invalid credential name",
            Self::InvalidDirectory => "invalid credential directory",
            Self::Unavailable => "credential file unavailable",
            Self::InvalidContents => "invalid credential contents",
        })
    }
}

impl std::error::Error for CredentialError {}

/// Select the root only. The file loader must enforce containment when opening files.
pub fn credential_directory<'a>(
    explicit: Option<&'a Path>,
    credentials_directory: Option<&'a Path>,
) -> Result<&'a Path, CredentialError> {
    let root = explicit
        .or(credentials_directory)
        .unwrap_or_else(|| Path::new("/run/secrets"));
    if !root.is_absolute() || root.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(CredentialError::InvalidDirectory);
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_first_present_directory() {
        let explicit = Some(Path::new("/configured"));
        let env = Some(Path::new("/injected"));
        assert_eq!(credential_directory(explicit, env).ok(), explicit);
        assert_eq!(credential_directory(explicit, None).ok(), explicit);
        assert_eq!(credential_directory(None, env).ok(), env);
        assert_eq!(
            credential_directory(None, None),
            Ok(Path::new("/run/secrets"))
        );
    }

    #[test]
    fn invalid_directory_fails_without_fallback_or_disclosure() {
        let valid = Some(Path::new("/valid"));
        for path in ["", "synthetic-marker", "/synthetic-marker\0"] {
            let bad = Some(Path::new(path));
            assert_eq!(credential_directory(valid, bad).ok(), valid);
            for result in [
                credential_directory(bad, valid),
                credential_directory(None, bad),
            ] {
                let err = result.unwrap_err();
                assert_eq!(err.to_string(), "invalid credential directory");
                assert_eq!(format!("{err:?}"), "InvalidDirectory");
            }
        }
    }
}
