use super::CredentialError;
use std::{fmt, str::FromStr};

/// A single filename component for a credential on Linux or macOS.
pub struct CredentialName(String);

impl FromStr for CredentialName {
    type Err = CredentialError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        if !(1..=255).contains(&name.len())
            || matches!(name, "." | "..")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(CredentialError::InvalidName);
        }
        Ok(Self(name.to_owned()))
    }
}

impl CredentialName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for CredentialName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialName([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_valid_names_and_redacts_debug() {
        for input in ["0", "Synthetic_marker-1.key", &"a".repeat(255)] {
            let name = input.parse::<CredentialName>().unwrap();
            assert_eq!(name.as_str(), input);
            assert_eq!(format!("{name:?}"), "CredentialName([redacted])");
        }
    }

    #[test]
    fn rejects_invalid_names_without_echoing_input() {
        for input in [
            "",
            ".",
            "..",
            "../marker",
            "/marker",
            "a/b",
            "a/",
            r"a\b",
            "C:marker",
            " marker",
            "marker\n",
            "marker\0",
            "é",
            "a%2fb",
            &"a".repeat(256),
        ] {
            let err = input.parse::<CredentialName>().unwrap_err();
            assert_eq!(err.to_string(), "invalid credential name");
            assert_eq!(format!("{err:?}"), "InvalidName");
        }
    }
}
