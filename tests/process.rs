#![cfg(unix)]

#[path = "common/environment.rs"]
pub mod environment;
#[path = "common/process.rs"]
mod process;

use environment::Environment;
use process::{binary, run, LIMIT, TIMEOUT};
use std::io::{self, ErrorKind};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Output;
use std::thread;
use std::time::{Duration, Instant};

fn peer(script: &str, timeout: Duration) -> io::Result<Output> {
    let env = Environment::new()?;
    let mut command = env.command(Path::new("/bin/sh"));
    run(
        command.args(["-c", script, "peer", &LIMIT.to_string()]),
        timeout,
    )
}

#[test]
fn failing_peer_fills_both_pipes_to_the_exact_limit() -> io::Result<()> {
    let output = peer(
        r#"printf "%0*d" "$1" 0 >&2; printf "%*s" "$1" ""; exit 23"#,
        TIMEOUT,
    )?;
    assert_eq!(output.status.code(), Some(23));
    assert!(output.stdout == vec![b' '; LIMIT]);
    assert!(output.stderr == vec![b'0'; LIMIT]);
    Ok(())
}

#[test]
fn either_stream_can_abort_a_running_peer() {
    for (redirect, name) in [("", "stdout"), (">&2", "stderr")] {
        let script = format!(r#"printf "%0*d" "$(($1 + 1))" 0 {redirect}; exec /bin/sleep 30"#);
        let error = peer(&script, TIMEOUT).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(error.to_string(), format!("{name} limit exceeded"));
    }
}

#[test]
fn deadline_applies_before_and_after_pipe_eof() {
    for script in ["exec /bin/sleep 30", "exec /bin/sleep 30 >&- 2>&-"] {
        let start = Instant::now();
        let error = peer(script, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(start.elapsed() < TIMEOUT);
    }
}

#[test]
fn repeated_parallel_runs_keep_results_separate() {
    let version = concat!("mailcal-mcp ", env!("CARGO_PKG_VERSION"), "\n").as_bytes();
    let usage = b"Usage: mailcal-mcp --version\n";
    thread::scope(|scope| {
        for valid in [true, false] {
            scope.spawn(move || {
                for _ in 0..3 {
                    let arg = if valid { "--version" } else { "invalid" };
                    let output = binary(&[arg]).unwrap();
                    if valid {
                        assert_eq!(output.status.code(), Some(0));
                        assert!(output.stdout == version);
                        assert!(output.stderr.is_empty());
                    } else {
                        assert!(matches!(output.status.code(), Some(code) if code != 0));
                        assert_eq!(output.status.signal(), None);
                        assert!(output.stdout.is_empty());
                        assert!(output.stderr == usage);
                    }
                }
            });
        }
    });
}
