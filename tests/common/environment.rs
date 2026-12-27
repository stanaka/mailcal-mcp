use std::collections::hash_map::RandomState;
use std::fs::{self, DirBuilder};
use std::hash::BuildHasher;
use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Environment {
    root: PathBuf,
}

impl Environment {
    pub fn new() -> io::Result<Self> {
        // Use the system sticky directory, independent of developer TMPDIR.
        for _ in 0..16 {
            let id = RandomState::new().hash_one(std::process::id());
            let root = PathBuf::from(format!("/tmp/mailcal-{id:016x}"));
            match DirBuilder::new().mode(0o700).create(&root) {
                Ok(()) => {
                    let env = Self { root };
                    DirBuilder::new().mode(0o700).create(env.credentials())?;
                    return Ok(env);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub fn credentials(&self) -> PathBuf {
        self.root.join("credentials")
    }

    pub fn command(&self, program: &Path) -> Command {
        assert!(program.is_absolute());
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .current_dir(&self.root)
            .env("HOME", &self.root)
            .env("TMPDIR", &self.root)
            .env("XDG_CONFIG_HOME", &self.root)
            .env("CREDENTIALS_DIRECTORY", self.credentials());
        cmd
    }
}

impl Drop for Environment {
    fn drop(&mut self) {
        // Never panic during unwinding.
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// An absent service is disabled. Never substitute a provider default.
#[derive(Default)]
pub struct LocalConfig {
    imap: Option<SocketAddr>,
    caldav: Option<SocketAddr>,
}

impl LocalConfig {
    pub fn with_imap(mut self, addr: SocketAddr) -> io::Result<Self> {
        self.imap = Some(local(addr)?);
        Ok(self)
    }

    pub fn with_caldav(mut self, addr: SocketAddr) -> io::Result<Self> {
        self.caldav = Some(local(addr)?);
        Ok(self)
    }

    pub fn imap(&self) -> Option<SocketAddr> {
        self.imap
    }

    pub fn caldav(&self) -> Option<SocketAddr> {
        self.caldav
    }
}

fn local(addr: SocketAddr) -> io::Result<SocketAddr> {
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(addr)
}
