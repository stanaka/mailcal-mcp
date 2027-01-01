#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/process.rs"]
mod process;

#[test]
fn reports_version_without_configuration() {
    let output = process::binary(&["--version"]).unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("mailcal-mcp ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn unexpected_arguments_leave_stdout_clear() {
    let output = process::binary(&["--version", "unexpected"]).unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"Usage: mailcal-mcp --version\n");
}

#[test]
fn unknown_flag_leaves_stdout_clear() {
    let output = process::binary(&["--unknown"]).unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"Usage: mailcal-mcp --version\n");
}
