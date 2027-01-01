# Subprocess tests

Run `cargo test --locked --test process --test smoke` on Linux or macOS.
Import both modules as in `tests/smoke.rs`. For a new CLI scenario, call
the Cargo-built binary from a test returning `std::io::Result<()>`.

```rust
let output = process::binary(&["unexpected"])?;
assert!(!output.status.success());
assert!(output.stdout.is_empty());
assert!(output.stderr.starts_with(b"Usage:"));
```

Each call creates a fresh [Environment](environment.md) and closes stdin.
For custom fixtures, keep the environment alive while calling
`process::run(&mut command, process::TIMEOUT)` on an absolute executable
prepared with `Environment::command`. Use only synthetic inputs. Avoid
printing captured bytes on assertion failures.

Two readers drain stdout and stderr independently. Each accepts up to
256 KiB. One extra byte yields `InvalidData` naming the stream. A single
monotonic five-second default budget covers both reads and process exit.
Timeout yields `TimedOut`. Nonzero exits return the status and both streams.

Use direct children only. The guard kills and reaps the child on early
return or unwind before joining readers. Descendants holding inherited
pipes could prevent EOF and stall cleanup. As in `tests/process.rs`, use
shell builtins or replace the shell with `exec` for a synthetic peer.

## Bidirectional stdio sessions

`tests/common/stdio.rs` drives a synthetic peer over newline-delimited
stdout/stdin for an MCP session callback. Import `environment`, `process`
and `stdio` as in `tests/mcp_client.rs`, and build commands through
`Environment`.

```rust
let env = Environment::new()?;
let mut command = env.command(Path::new("/bin/sh"));
command.args(["-c", script, "peer"]);
let output = stdio::run(&mut command, process::TIMEOUT, |session| {
    session.initialize()?;
    session.ping()?;
    Ok(())
})?;
assert_eq!(output.status.code(), Some(0));
assert!(output.stderr == b"server-ready\n");
```

The callback receives a mutable `Session` over borrowed child stdin/stdout
pipes and returns `Result<(), PingError>`. Stdout is reserved for framed
protocol traffic. The driver does not return raw stdout. The driver returns exit status
and bounded stderr separately. Stderr capture runs concurrently and accepts
at most `process::LIMIT` bytes; overflow yields `InvalidData`. Callback
errors surface as payload-free `io::Error` values.

One monotonic budget starts before spawn and covers callback I/O, stderr
capture and exit. The driver cannot interrupt the spawn call itself.
Stdin is dropped after the callback, including on error, so a peer that
waits for EOF can exit. On error, timeout, overflow or panic the guard
kills and reaps the direct child before joining the session and stderr
threads, unblocking reads and writes. Completion is signalled even during
unwind so the driver never waits on a panicked callback.

Use trusted, bounded callbacks that block only on the session pipes. As with one-shot runs, direct children
must not pass inherited pipes to descendants, or cleanup can still stall.
Use `/bin/sh` builtins or `exec` replacement through `Environment` for
synthetic peers.
