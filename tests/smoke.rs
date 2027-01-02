#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/process.rs"]
mod process;

use std::os::unix::process::ExitStatusExt;

#[test]
fn reports_version_without_configuration() {
    let output = process::binary(&["--version"]).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout == concat!("mailcal-mcp ", env!("CARGO_PKG_VERSION"), "\n").as_bytes());
    assert!(output.stderr.is_empty());
}

#[test]
fn unexpected_arguments_leave_stdout_clear() {
    let output = process::binary(&["--version", "unexpected"]).unwrap();
    assert!(matches!(output.status.code(), Some(code) if code != 0));
    assert_eq!(output.status.signal(), None);
    assert!(output.stdout.is_empty());
    assert!(output.stderr == b"Usage: mailcal-mcp --version\n");
}

#[test]
fn unknown_flag_leaves_stdout_clear() {
    let output = process::binary(&["--unknown"]).unwrap();
    assert!(matches!(output.status.code(), Some(code) if code != 0));
    assert_eq!(output.status.signal(), None);
    assert!(output.stdout.is_empty());
    assert!(output.stderr == b"Usage: mailcal-mcp --version\n");
}
