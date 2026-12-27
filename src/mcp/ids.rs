use super::error::ToolError;
use std::fmt;

const MAX_KEY_BYTES: usize = 1024;
const HEX: &[u8; 16] = b"0123456789abcdef";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Folder,
    Message,
    Identity,
    Calendar,
    Event,
}

impl ResourceKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Folder => "v1.folder.",
            Self::Message => "v1.message.",
            Self::Identity => "v1.identity.",
            Self::Calendar => "v1.calendar.",
            Self::Event => "v1.event.",
        }
    }

    pub fn encode(self, key: &[u8]) -> Result<String, ToolError> {
        if !(1..=MAX_KEY_BYTES).contains(&key.len()) {
            return Err(ToolError::InvalidArguments);
        }
        let mut id = String::with_capacity(self.prefix().len() + 2 * key.len());
        id.push_str(self.prefix());
        for &byte in key {
            id.push(HEX[usize::from(byte >> 4)] as char);
            id.push(HEX[usize::from(byte & 15)] as char);
        }
        Ok(id)
    }

    /// Match the kind required by the tool. Parsing grants no access.
    pub fn decode(self, id: &str) -> Result<UntrustedKey, ToolError> {
        let prefix = self.prefix();
        if id.len() > prefix.len() + 2 * MAX_KEY_BYTES {
            return Err(ToolError::InvalidArguments);
        }
        let hex = id.strip_prefix(prefix).ok_or(ToolError::InvalidArguments)?;
        if hex.is_empty() {
            return Err(ToolError::InvalidArguments);
        }
        let mut key = Vec::with_capacity(hex.len() / 2);
        let mut digits = hex.bytes();
        while let Some(high) = digits.next() {
            let low = digits.next().ok_or(ToolError::InvalidArguments)?;
            key.push((digit(high)? << 4) | digit(low)?);
        }
        Ok(UntrustedKey(key))
    }
}

fn digit(byte: u8) -> Result<u8, ToolError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(ToolError::InvalidArguments),
    }
}

/// Validate protocol fields, binding, freshness and policy before use.
#[derive(PartialEq, Eq)]
pub struct UntrustedKey(Vec<u8>);

impl UntrustedKey {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for UntrustedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UntrustedKey([redacted])")
    }
}
