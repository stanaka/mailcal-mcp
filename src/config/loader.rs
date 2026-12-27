use super::{credential_directory, CredentialError, CredentialName};
use rustix::fs::{open, openat, Mode, OFlags};
use std::path::{Component, Path};
use std::{fmt, fs::File, io::Read, os::unix::fs::MetadataExt};

const MAX_BYTES: u64 = 4096;

pub struct Credential(String);

impl Credential {
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential([redacted])")
    }
}

pub fn load_credential(root: &Path, name: &CredentialName) -> Result<Credential, CredentialError> {
    use CredentialError::{InvalidContents, InvalidDirectory, Unavailable};

    if root.as_os_str().len() > 4096 {
        return Err(InvalidDirectory);
    }
    let root = credential_directory(Some(root), None)?;
    // Pin each directory as we descend. Never resolve a checked path a second time.
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let directory = flags | OFlags::DIRECTORY;
    let mut dir = open("/", directory, Mode::empty()).map_err(|_| InvalidDirectory)?;
    for component in root.components().skip(1) {
        let Component::Normal(part) = component else {
            return Err(InvalidDirectory);
        };
        dir = openat(&dir, part, directory, Mode::empty()).map_err(|_| InvalidDirectory)?;
    }

    // Do not wait for a FIFO writer or acquire a controlling terminal.
    let flags = flags | OFlags::NONBLOCK | OFlags::NOCTTY;
    let fd = openat(&dir, name.as_str(), flags, Mode::empty()).map_err(|_| Unavailable)?;
    let file = File::from(fd);
    let metadata = file.metadata().map_err(|_| Unavailable)?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(Unavailable);
    }

    let mut bytes = Vec::new();
    let size = file
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unavailable)?;
    if size as u64 > MAX_BYTES {
        return Err(InvalidContents);
    }
    let mut value = String::from_utf8(bytes).map_err(|_| InvalidContents)?;
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(InvalidContents);
    }
    Ok(Credential(value))
}
