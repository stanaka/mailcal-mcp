use rustix::fs::{statat, unlinkat, AtFlags, FileType, Stat};
use std::collections::hash_map::RandomState;
use std::fs::{self, DirBuilder, File};
use std::hash::BuildHasher;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

const NAME: &str = "test.sock";

pub struct UniqueSocket {
    path: PathBuf,
    directory: File,
    bound: Option<(UnixListener, Stat)>,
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
                directory,
                bound: None,
            });
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub fn path(&self) -> &Path {
        &self.path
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
        self.bind_with(
            |directory| Ok(statat(directory, NAME, AtFlags::SYMLINK_NOFOLLOW)?),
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
        if let Ok(now) = statat(&self.directory, NAME, AtFlags::SYMLINK_NOFOLLOW) {
            if (now.st_dev, now.st_ino) == (owned.st_dev, owned.st_ino) {
                let _ = unlinkat(&self.directory, NAME, AtFlags::empty());
            }
        }
    }
}

impl Drop for UniqueSocket {
    fn drop(&mut self) {
        // Keep the listener alive through unlink. Never follow a moved parent.
        if let Some((_, owned)) = &self.bound {
            self.unlink_owned(owned);
        }
        if self.original_directory() {
            let _ = fs::remove_dir(self.path.parent().unwrap());
        }
    }
}
