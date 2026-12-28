#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/socket.rs"]
pub mod socket;

use environment::Environment;
use socket::UniqueSocket;
use std::fs;
use std::io;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;

// Tests deliberately leave entries that the fixture must preserve.
struct Extra<'a>(&'a Path, fs::Metadata, fs::Metadata);

impl<'a> Extra<'a> {
    fn track(path: &'a Path) -> io::Result<Self> {
        Ok(Self(
            path,
            path.symlink_metadata()?,
            path.parent().unwrap().symlink_metadata()?,
        ))
    }
}

impl Drop for Extra<'_> {
    fn drop(&mut self) {
        let same = |p: &Path, m: &fs::Metadata| {
            p.symlink_metadata()
                .is_ok_and(|now| (now.dev(), now.ino()) == (m.dev(), m.ino()))
        };
        let parent = self.0.parent().unwrap();
        if same(parent, &self.2) && same(self.0, &self.1) {
            let _ = fs::remove_file(self.0);
            if !self.1.is_symlink() {
                let _ = fs::remove_dir(parent);
            }
        }
    }
}

#[test]
fn failed_metadata_or_chmod_rolls_back_and_allows_retry() -> io::Result<()> {
    for fail_metadata in [true, false] {
        let mut socket = UniqueSocket::new()?;
        let path = socket.path().to_owned();
        let error = socket
            .bind_with(
                |_| {
                    assert!(path.exists());
                    if fail_metadata {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    Ok(rustix::fs::lstat(&path)?)
                },
                |_| Err(io::ErrorKind::PermissionDenied.into()),
            )
            .unwrap_err();
        let expected = if fail_metadata {
            io::ErrorKind::Interrupted
        } else {
            io::ErrorKind::PermissionDenied
        };
        assert_eq!(error.kind(), expected);
        assert!(!path.try_exists()?);
        socket.bind()?;
        UnixStream::connect(&path)?;
        drop(socket);
        assert!(!path.parent().unwrap().try_exists()?);
    }
    Ok(())
}

#[test]
fn rollback_preserves_replacement_listener() -> io::Result<()> {
    let mut socket = UniqueSocket::new()?;
    let path = socket.path().to_owned();
    let mut replacement = None;
    let error = socket
        .bind_with(
            |_| {
                fs::remove_file(&path)?;
                replacement = Some((UnixListener::bind(&path)?, Extra::track(&path)?));
                Err(io::ErrorKind::Interrupted.into())
            },
            |_| panic!("unexpected chmod"),
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    drop(socket);
    UnixStream::connect(&path)?;
    drop(replacement);
    Ok(())
}

#[test]
fn parallel_sockets_are_private_and_reachable() -> io::Result<()> {
    let workers = [(); 8].map(|_| {
        thread::spawn(|| -> io::Result<_> {
            let mut socket = UniqueSocket::new()?;
            assert!(!socket.path().try_exists()?);
            socket.bind()?.set_nonblocking(true)?;
            Ok(socket)
        })
    });
    let sockets = workers.map(|worker| worker.join().unwrap());
    for socket in sockets {
        let socket = socket?;
        let path = socket.path();
        let root = path.parent().unwrap().to_owned();
        assert!(path.is_absolute() && path.as_os_str().len() < 104);
        assert_eq!(root.parent().unwrap(), Path::new("/tmp"));
        assert_eq!(root.metadata()?.permissions().mode() & 0o777, 0o700);
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        let _client = UnixStream::connect(path)?;
        drop(socket);
        assert!(!root.try_exists()?);
    }
    Ok(())
}

#[test]
fn replacement_survives_socket_drop_and_test_guard_cleans_on_unwind() -> io::Result<()> {
    let mut socket = UniqueSocket::new()?;
    socket.bind()?;
    let path = socket.path().to_owned();
    fs::remove_file(&path)?;
    fs::write(&path, b"keep")?;
    let extra = Extra::track(&path)?;
    drop(socket);
    assert_eq!(fs::read(&path)?, b"keep");
    assert!(std::panic::catch_unwind(move || {
        let _guard = extra;
        panic!("synthetic failure");
    })
    .is_err());
    assert!(!path.parent().unwrap().try_exists()?);
    Ok(())
}

#[test]
fn unwind_removes_owned_socket_but_preserves_neighbors() -> io::Result<()> {
    let mut socket = UniqueSocket::new()?;
    let path = socket.path().to_owned();
    let root = path.parent().unwrap();
    let other = root.join("other");
    fs::write(&other, b"keep")?;
    let _extra = Extra::track(&other)?;
    socket.bind()?;
    assert!(std::panic::catch_unwind(move || {
        let _guard = socket;
        panic!("synthetic failure");
    })
    .is_err());
    assert!(!path.try_exists()?);
    assert_eq!(fs::read(&other)?, b"keep");
    Ok(())
}

#[test]
fn failed_bind_and_replacement_preserve_active_listeners() -> io::Result<()> {
    for replace in [false, true] {
        let mut socket = UniqueSocket::new()?;
        let path = socket.path().to_owned();
        if replace {
            socket.bind()?;
            fs::remove_file(&path)?;
        }
        let _other = UnixListener::bind(&path)?;
        let _extra = Extra::track(&path)?;
        assert!(socket.bind().is_err());
        drop(socket);
        UnixStream::connect(&path)?;
    }
    Ok(())
}

#[test]
fn redirected_parent_cannot_redirect_bind_or_cleanup() -> io::Result<()> {
    let env = Environment::new()?;
    for bound in [false, true] {
        let mut socket = UniqueSocket::new()?;
        if bound {
            socket.bind()?;
        }
        let path = socket.path().to_owned();
        let root = path.parent().unwrap();
        let moved = env.credentials().join("moved");
        fs::rename(root, &moved)?;
        symlink(env.credentials(), root)?;
        let _link = Extra::track(root)?;
        assert!(socket.bind().is_err());
        let _other = UnixListener::bind(&path)?;
        drop(socket);
        assert!(root.is_symlink());
        UnixStream::connect(&path)?;
        fs::remove_file(&path)?;
        fs::remove_dir(moved)?;
    }
    Ok(())
}
