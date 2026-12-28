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
