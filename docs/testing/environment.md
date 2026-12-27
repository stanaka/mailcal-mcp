# Isolated test environments

Run `cargo test --locked --test environment` on Linux or macOS. Import the
helper as in `tests/environment.rs`. In a test returning `io::Result<()>`,
extend a scenario with a synthetic file and a local IMAP listener.

```rust
let env = Environment::new()?;
std::fs::write(env.credentials().join("mail"), b"synthetic-only")?;
let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
let config = LocalConfig::default().with_imap(listener.local_addr()?)?;
assert!(config.caldav().is_none());
let mut child = env.command(Path::new(env!("CARGO_BIN_EXE_mailcal-mcp")));
assert!(child.arg("--version").output()?.status.success());
```

Keep the listener bound for the scripted server and reap children before
dropping the environment. Cleanup assumes a sticky system `/tmp` and runs
on normal return and unwind. Use only synthetic data. The command clears
inherited variables and isolates the working directory, home, config,
temporary files and credential directory. It does not sandbox network access.

The binary has no config parser yet. When adding one, map absent endpoints
to disabled services and pass each enabled address explicitly with TLS
verification and a credential filename. Propagate setup errors without
retrying with provider defaults.
