use rustix::fs::{statat, unlinkat, AtFlags, FileType, Stat};
use std::collections::hash_map::RandomState;
use std::fs::{self, DirBuilder, File};
use std::hash::BuildHasher;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const NAME: &str = "test.sock";
const POOL: [&str; 4] = [
    ".test-1.sock",
    ".test-2.sock",
    ".test-3.sock",
    ".test-4.sock",
];

pub struct UniqueSocket {
    path: PathBuf,
    name: &'static str,
    directory: File,
    bound: Option<(UnixListener, Stat)>,
    remove_directory: bool,
}

impl UniqueSocket {
    /// Reserve an absent path for a child server or a local test listener.
    pub fn new() -> io::Result<Self> {
        for _ in 0..16 {
            let id = RandomState::new().hash_one(std::process::id());
            let root = PathBuf::from(format!("/tmp/mailcal-sock-{id:016x}"));
            match DirBuilder::new().mode(0o700).create(&root) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
            let directory = File::open(&root).inspect_err(|_| {
                let _ = fs::remove_dir(&root);
            })?;
            return Ok(Self {
                path: root.join(NAME),
                name: NAME,
                directory,
                bound: None,
                remove_directory: true,
            });
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn listener(&self) -> io::Result<&UnixListener> {
        self.bound
            .as_ref()
            .map(|(listener, _)| listener)
            .ok_or_else(|| io::ErrorKind::NotConnected.into())
    }

    /// Opt in to one of four fixed short paths in the checkout directory.
    pub fn bind_in_checkout(timeout: Duration) -> io::Result<Self> {
        Self::bind_in_checkout_at(Path::new(env!("CARGO_MANIFEST_DIR")), timeout)
    }

    pub(super) fn bind_in_checkout_at(root: &Path, timeout: Duration) -> io::Result<Self> {
        Self::bind_in_checkout_with(
            root,
            timeout,
            |directory, name| Ok(statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)?),
            |path| fs::set_permissions(path, fs::Permissions::from_mode(0o600)),
        )
    }

    pub(super) fn bind_in_checkout_with(
        root: &Path,
        timeout: Duration,
        mut metadata: impl FnMut(&File, &str) -> io::Result<Stat>,
        mut chmod: impl FnMut(&Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        let root = fs::canonicalize(root)?;
        let directory = File::open(&root)?;
        let mut socket = Self {
            path: root.join(POOL[0]),
            name: POOL[0],
            directory,
            bound: None,
            remove_directory: false,
        };
        if !socket.original_directory() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let start = Instant::now();
        let mut backoff = Duration::from_millis(1);
        loop {
            for name in POOL {
                // Some platforms follow a dangling symlink during bind. Skip
                // every existing entry. Bind still arbitrates concurrent claims.
                match statat(&socket.directory, name, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(_) => continue,
                    Err(rustix::io::Errno::NOENT) => {}
                    Err(error) => return Err(error.into()),
                }
                socket.name = name;
                socket.path.set_file_name(name);
                let result = socket
                    .bind_with(|directory| metadata(directory, name), |path| chmod(path))
                    .map(|_| ());
                match result {
                    Ok(()) => return Ok(socket),
                    Err(error) if occupied(&error) => {}
                    Err(error) => return Err(error),
                }
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(backoff.min(remaining));
            if start.elapsed() >= timeout {
                return Err(io::ErrorKind::TimedOut.into());
            }
            backoff = (backoff * 2).min(Duration::from_millis(8));
        }
    }

    fn original_directory(&self) -> bool {
        let Ok(original) = self.directory.metadata() else {
            return false;
        };
        self.path
            .parent()
            .unwrap()
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.dev() == original.dev() && m.ino() == original.ino())
    }

    pub fn bind(&mut self) -> io::Result<&UnixListener> {
        let name = self.name;
        self.bind_with(
            |directory| Ok(statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)?),
            |path| fs::set_permissions(path, fs::Permissions::from_mode(0o600)),
        )
    }

    pub(super) fn bind_with(
        &mut self,
        metadata: impl FnOnce(&File) -> io::Result<Stat>,
        chmod: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<&UnixListener> {
        if self.bound.is_some() || !self.original_directory() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let listener = UnixListener::bind(&self.path)?;
        let entry = rustix::fs::lstat(&self.path)?;
        if FileType::from_raw_mode(entry.st_mode) != FileType::Socket {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Verify the absolute chmod target through the original directory.
        let setup = metadata(&self.directory).and_then(|target| {
            if (target.st_dev, target.st_ino) != (entry.st_dev, entry.st_ino) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            chmod(&self.path)
        });
        if let Err(error) = setup {
            self.unlink_owned(&entry);
            return Err(error);
        }
        Ok(&self.bound.insert((listener, entry)).0)
    }

    fn unlink_owned(&self, owned: &Stat) {
        if let Ok(now) = statat(&self.directory, self.name, AtFlags::SYMLINK_NOFOLLOW) {
            if (now.st_dev, now.st_ino) == (owned.st_dev, owned.st_ino) {
                let _ = unlinkat(&self.directory, self.name, AtFlags::empty());
            }
        }
    }
}

fn occupied(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::AddrInUse | io::ErrorKind::AlreadyExists
    )
}

impl Drop for UniqueSocket {
    fn drop(&mut self) {
        // Keep the listener alive through unlink. Never follow a moved parent.
        if let Some((_, owned)) = &self.bound {
            self.unlink_owned(owned);
        }
        if self.remove_directory && self.original_directory() {
            let _ = fs::remove_dir(self.path.parent().unwrap());
        }
    }
}
