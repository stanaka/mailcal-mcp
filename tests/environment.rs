#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;

use environment::{Environment, LocalConfig};
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;

#[test]
fn parallel_environments_keep_same_named_files_private() -> io::Result<()> {
    let workers = [1, 2].map(|value| {
        thread::spawn(move || -> io::Result<_> {
            let env = Environment::new()?;
            fs::write(env.credentials().join("test"), [value])?;
            Ok(env)
        })
    });
    let [first, second] = workers.map(|worker| worker.join().unwrap().unwrap());
    assert_ne!(first.credentials(), second.credentials());
    for (env, value) in [(first, 1), (second, 2)] {
        let dir = env.credentials();
        let root = dir.parent().unwrap();
        for path in [root, &dir] {
            assert_eq!(fs::metadata(path)?.permissions().mode() & 0o777, 0o700);
        }
        assert!(fs::read(dir.join("test"))? == [value]);
        drop(env);
        assert!(!root.try_exists()?);
    }
    Ok(())
}

#[test]
fn child_sees_only_explicit_settings() -> io::Result<()> {
    let env = Environment::new()?;
    let dir = env.credentials();
    let root = dir.parent().unwrap().display();
    let output = env.command(Path::new("/usr/bin/env")).output()?;
    assert!(output.status.success());
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let mut lines: Vec<_> = stdout.lines().collect();
    lines.sort();
    assert!(
        lines
            == [
                format!("CREDENTIALS_DIRECTORY={}", dir.display()),
                format!("HOME={root}"),
                format!("TMPDIR={root}"),
                format!("XDG_CONFIG_HOME={root}"),
            ]
    );
    Ok(())
}

#[test]
fn cleans_up_after_child_failure_and_unwind() -> io::Result<()> {
    let env = Environment::new()?;
    let dir = env.credentials();
    let output = env
        .command(Path::new(env!("CARGO_BIN_EXE_mailcal-mcp")))
        .arg("unexpected")
        .output()?;
    assert!(!output.status.success());
    assert!(std::panic::catch_unwind(move || {
        let _guard = env;
        panic!("synthetic failure");
    })
    .is_err());
    assert!(!dir.parent().unwrap().try_exists()?);
    Ok(())
}

#[test]
fn only_enabled_local_endpoints_are_present() -> io::Result<()> {
    let mail = SocketAddr::from(([127, 0, 0, 1], 12345));
    let calendar = "[::1]:12346".parse().unwrap();
    let config = LocalConfig::default();
    assert_eq!((config.imap(), config.caldav()), (None, None));
    let config = config.with_imap(mail)?;
    assert_eq!((config.imap(), config.caldav()), (Some(mail), None));
    let both = config.with_caldav(calendar)?;
    assert_eq!((both.imap(), both.caldav()), (Some(mail), Some(calendar)));
    let config = LocalConfig::default().with_caldav(calendar)?;
    assert_eq!((config.imap(), config.caldav()), (None, Some(calendar)));
    for input in ["0.0.0.0:12345", "192.0.2.1:443", "127.0.0.1:0", "[::]:443"] {
        let addr = input.parse().unwrap();
        assert!(LocalConfig::default().with_imap(addr).is_err());
        assert!(LocalConfig::default().with_caldav(addr).is_err());
    }
    Ok(())
}
