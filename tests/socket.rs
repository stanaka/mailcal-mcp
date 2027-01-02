#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/process.rs"]
pub mod process;
#[path = "common/socket.rs"]
pub mod socket;

use environment::Environment;
use socket::UniqueSocket;
use std::fs;
use std::io;
use std::os::unix::fs::{symlink, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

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

fn private_checkout() -> io::Result<(Environment, PathBuf)> {
    let guard = Environment::new()?;
    let root = guard.credentials();
    Ok((guard, root))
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

#[test]
fn checkout_pool_binds_absolute_mode_and_keeps_root() -> io::Result<()> {
    let (_guard, root) = private_checkout()?;
    let canonical = fs::canonicalize(&root)?;
    let socket = UniqueSocket::bind_in_checkout_at(&canonical.join("."), Duration::from_secs(1))?;
    let path = socket.path();
    assert!(path.is_absolute());
    assert_eq!(path.parent(), Some(canonical.as_path()));
    assert_eq!(path.file_name().unwrap(), ".test-1.sock");
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
    assert_eq!(socket.listener()?.local_addr()?.as_pathname(), Some(path));
    let _client = UnixStream::connect(path)?;
    let name = path.file_name().unwrap().to_owned();
    drop(socket);
    assert!(!root.join(name).try_exists()?);
    assert!(root.try_exists()?);
    Ok(())
}

#[test]
fn checkout_pool_rejects_failures_then_retries() -> io::Result<()> {
    let (_guard, root) = private_checkout()?;
    let first = root.join(".test-1.sock");
    let error = UniqueSocket::bind_in_checkout_with(
        &root,
        Duration::from_secs(1),
        |_, _| Err(io::ErrorKind::Interrupted.into()),
        |_| unreachable!(),
    )
    .err()
    .expect("metadata failure");
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!first.try_exists()?);
    assert!(root.try_exists()?);

    let error = UniqueSocket::bind_in_checkout_with(
        &root,
        Duration::from_secs(1),
        |directory, name| {
            Ok(rustix::fs::statat(
                directory,
                name,
                rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
            )?)
        },
        |_| Err(io::ErrorKind::PermissionDenied.into()),
    )
    .err()
    .expect("chmod failure");
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(!first.try_exists()?);
    assert!(root.try_exists()?);

    let socket = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    assert_eq!(socket.path().file_name().unwrap(), ".test-1.sock");
    let _client = UnixStream::connect(socket.path())?;
    drop(socket);
    assert!(!first.try_exists()?);
    assert!(root.try_exists()?);
    Ok(())
}

#[test]
fn checkout_pool_preserves_neighbors_and_replacements() -> io::Result<()> {
    let (_guard, root) = private_checkout()?;
    let neighbor = root.join(".test-2.sock");
    fs::write(&neighbor, b"neighbor")?;
    let neighbor_before = neighbor.symlink_metadata()?;
    let socket = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    let path = socket.path().to_owned();
    assert_eq!(path.file_name().unwrap(), ".test-1.sock");
    fs::remove_file(&path)?;
    let replacement = UnixListener::bind(&path)?;
    let replacement_before = path.symlink_metadata()?;
    drop(socket);
    let neighbor_after = neighbor.symlink_metadata()?;
    assert_eq!(
        (neighbor_after.dev(), neighbor_after.ino()),
        (neighbor_before.dev(), neighbor_before.ino())
    );
    assert_eq!(fs::read(&neighbor)?, b"neighbor");
    let replacement_after = path.symlink_metadata()?;
    assert_eq!(
        (replacement_after.dev(), replacement_after.ino()),
        (replacement_before.dev(), replacement_before.ino())
    );
    let _client = UnixStream::connect(&path)?;
    drop(replacement);
    fs::remove_file(&path)?;
    fs::remove_file(&neighbor)?;
    assert!(root.try_exists()?);
    Ok(())
}

#[test]
fn checkout_pool_skips_occupied_entries_then_reuses_freed_slot() -> io::Result<()> {
    let (_guard, root) = private_checkout()?;
    let file = root.join(".test-1.sock");
    let link = root.join(".test-2.sock");
    let active = root.join(".test-3.sock");
    let stale = root.join(".test-4.sock");
    fs::write(&file, b"keep")?;
    symlink("missing", &link)?;
    let listener = UnixListener::bind(&active)?;
    {
        let _stale = UnixListener::bind(&stale)?;
    }
    let before = [
        file.symlink_metadata()?,
        link.symlink_metadata()?,
        active.symlink_metadata()?,
        stale.symlink_metadata()?,
    ];
    let start = Instant::now();
    let error = UniqueSocket::bind_in_checkout_at(&root, Duration::from_millis(20))
        .err()
        .expect("exhausted pool");
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() >= Duration::from_millis(20));
    for (path, old) in [&file, &link, &active, &stale].into_iter().zip(&before) {
        let now = path.symlink_metadata()?;
        assert_eq!((now.dev(), now.ino()), (old.dev(), old.ino()));
    }
    assert_eq!(fs::read(&file)?, b"keep");
    assert_eq!(fs::read_link(&link)?, PathBuf::from("missing"));
    assert!(!root.join("missing").try_exists()?);
    let _active_client = UnixStream::connect(&active)?;
    assert!(stale.symlink_metadata()?.file_type().is_socket());

    fs::remove_file(&file)?;
    let socket = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    assert_eq!(socket.path().file_name().unwrap(), ".test-1.sock");
    let _client = UnixStream::connect(socket.path())?;
    let path = socket.path().to_owned();
    drop(socket);
    assert!(!path.try_exists()?);
    assert!(link.symlink_metadata().is_ok());
    assert!(stale.symlink_metadata().is_ok());
    drop(listener);
    fs::remove_file(&link)?;
    fs::remove_file(&active)?;
    fs::remove_file(&stale)?;
    Ok(())
}

#[test]
fn checkout_pool_unwind_releases_owned_slot_and_preserves_neighbors() -> io::Result<()> {
    let (_guard, root) = private_checkout()?;
    let owned = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    let held = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    let owned_path = owned.path().to_owned();
    let held_path = held.path().to_owned();
    assert_eq!(owned_path.file_name().unwrap(), ".test-1.sock");
    assert_eq!(held_path.file_name().unwrap(), ".test-2.sock");
    let unrelated = root.join("unrelated");
    fs::write(&unrelated, b"keep")?;
    let before = unrelated.symlink_metadata()?;
    assert!(std::panic::catch_unwind(move || {
        let _owned = owned;
        panic!("synthetic failure");
    })
    .is_err());
    assert!(!owned_path.try_exists()?);
    UnixStream::connect(&held_path)?;
    let rebound = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    assert_eq!(rebound.path(), owned_path);
    UnixStream::connect(&held_path)?;
    let after = unrelated.symlink_metadata()?;
    assert_eq!((after.dev(), after.ino()), (before.dev(), before.ino()));
    assert_eq!(fs::read(&unrelated)?, b"keep");
    drop(rebound);
    drop(held);
    assert!(!owned_path.try_exists()?);
    assert!(!held_path.try_exists()?);
    assert_eq!(fs::read(&unrelated)?, b"keep");
    assert!(root.try_exists()?);
    fs::remove_file(&unrelated)?;
    Ok(())
}

#[test]
fn checkout_pool_reserves_across_processes() -> io::Result<()> {
    let env = Environment::new()?;
    let root = env.credentials();
    let mut held = Vec::new();
    for slot in 1..=3 {
        let socket = UniqueSocket::bind_in_checkout_at(&root, process::TIMEOUT)?;
        assert_eq!(
            socket.path(),
            root.canonicalize()?.join(format!(".test-{slot}.sock"))
        );
        held.push(socket);
    }

    // The child has to claim the fourth slot while the parent holds three.
    let mut command = env.command(&std::env::current_exe()?);
    command
        .current_dir(&root)
        .args(["--exact", "checkout_pool_child", "--ignored", "--nocapture"]);
    let output = process::run(&mut command, process::TIMEOUT)?;
    assert!(output.status.success());
    assert!(output
        .stdout
        .windows(b"reserved fourth slot".len())
        .any(|s| s == b"reserved fourth slot"));
    for socket in &held {
        UnixStream::connect(socket.path())?;
    }
    assert!(!root.join(".test-4.sock").try_exists()?);
    drop(held);
    assert!(fs::read_dir(root)?.next().is_none());
    Ok(())
}

#[test]
#[ignore = "invoked by checkout_pool_reserves_across_processes"]
fn checkout_pool_child() -> io::Result<()> {
    let root = std::env::current_dir()?;
    // Only run inside the synthetic checkout prepared by the parent.
    if root.file_name() != Some(std::ffi::OsStr::new("credentials"))
        || root
            != Path::new(&std::env::var_os("CREDENTIALS_DIRECTORY").unwrap_or_default())
                .canonicalize()?
    {
        return Ok(());
    }
    let fourth = UniqueSocket::bind_in_checkout_at(&root, Duration::from_secs(1))?;
    assert_eq!(fourth.path(), root.join(".test-4.sock"));
    let error = UniqueSocket::bind_in_checkout_at(&root, Duration::from_millis(20))
        .err()
        .expect("all slots occupied");
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    println!("reserved fourth slot");
    Ok(())
}
