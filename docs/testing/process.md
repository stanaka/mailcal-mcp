# One-shot subprocess tests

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
