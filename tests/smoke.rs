use std::process::Command;

#[test]
fn reports_version_without_configuration() {
    let output = Command::new(env!("CARGO_BIN_EXE_mailcal-mcp"))
        .env_clear()
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("mailcal-mcp ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn unexpected_arguments_leave_stdout_clear() {
    let output = Command::new(env!("CARGO_BIN_EXE_mailcal-mcp"))
        .env_clear()
        .args(["--version", "unexpected"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"Usage: mailcal-mcp --version\n");
}
