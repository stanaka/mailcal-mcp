# Unique Unix test sockets

Run `cargo test --locked --test socket` on Linux or macOS with permission to
bind Unix sockets in `/tmp`. In a Unix integration test returning
`io::Result<()>`, import the helper as in `tests/socket.rs`.

```rust
let mut socket = socket::UniqueSocket::new()?;
socket.bind()?.set_nonblocking(true)?;
let client = std::os::unix::net::UnixStream::connect(socket.path())?;
```

Each guard creates a private `0700` directory under sticky `/tmp`, keeping the
absolute path short regardless of checkout depth or `TMPDIR`. The listener
is ready when bind returns and uses mode `0600`. Set deadlines for subsequent
I/O. Keep the guard alive for the whole exchange.

For a child that binds its own socket, pass the absent `socket.path()` without
calling `bind`. Stop and reap the child before dropping the guard. The child
owns cleanup of its socket. Use a separate [Environment](environment.md) for
child settings and credentials, since its teardown recursively removes files.

On return or unwind the guard checks the bound socket identity relative to
the open directory and removes only an empty original directory. Tests own
any replacements or extra files. Coordinate mutations with bind and teardown.
The identity checks cannot prevent a same-user process racing a filesystem
operation. A denied bind returns an error without falling back to a shared path.

If directory-relative verification or chmod fails, the fixture closes the
listener and tries to unlink the socket while its identity still matches the
initial post-bind snapshot. Retry on the same guard once the path is clear.
If the first snapshot fails, a recheck fails or the entry changes, cleanup
leaves the unverified path alone. This can leave a stale socket and its private
directory. Use a fresh guard in that case.

## Opt-in checkout socket pool

`UniqueSocket::bind_in_checkout(timeout)` is explicit opt-in for tools that
need a short path in the checkout itself. `new()` remains the private default
and is unchanged. The pool uses only the canonical checkout root and the four
fixed names `.test-1.sock` through `.test-4.sock`.

```rust
use std::time::Duration;

let socket = socket::UniqueSocket::bind_in_checkout(Duration::from_secs(3))?;
socket.listener()?.set_nonblocking(true)?;
let client = std::os::unix::net::UnixStream::connect(socket.path())?;
```

An atomic `UnixListener::bind` on each name is the reservation: no lock file is
created and no existing entry is unlinked before bind. Occupied entries,
including regular files, symlinks, active listeners and stale sockets, are
skipped. The call retries with bounded backoff under one monotonic deadline
and returns `TimedOut` when all four entries stay occupied. A newly bound
socket gets mode `0600`; setup reuses the directory and entry identity checks,
and rollback unlinks only the exact socket created. Drop removes only the
owned entry, using its dynamic `.test-N.sock` name, and preserves replacements
and neighbors. It never removes the checkout directory.

This scope is cooperative, same-user testing: the checkout is trusted like the
existing helper, filesystem races are not prevented, and stale entries are
never reclaimed, so four stale or unrelated entries can exhaust the pool.
Another process can hold entries until the timeout expires; reap child
processes before dropping the guard. Use private `new()` sockets for default
tests and do not mutate a real checkout from them. The socket suite exercises
the pool through an internal synthetic-root seam.
