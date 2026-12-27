# Credential references

The binary still supports only `--version`. The configuration module validates
names, selects a directory from supplied inputs and can load individual files.
Startup and environment parsing are still pending.

Use a filename such as `mail-password` or `http_token.key` for each credential.
Names contain 1–255 ASCII letters, digits, dots, underscores or hyphens.
The names `.` and `..` are reserved. Validation preserves case and rejects
whitespace and path separators. Keep secret values exclusively in credential
files. A secret that resembles a valid name cannot be detected by syntax alone.

The first supplied directory wins, in this order.

1. Explicit credential directory
2. `CREDENTIALS_DIRECTORY`
3. `/run/secrets`

The selected path must be absolute and contain no NUL bytes. An empty or
invalid selection fails without fallback. Supply a physical path of at most
4096 bytes without `..` components or symlinks (e.g. `/private/tmp` on macOS).
Deployment controls the directory, its ancestors and mounts, handles decryption
and restricts access. Each file must be a direct, regular, single-link entry.
The loader uses safe `rustix` descriptor-relative opens to reject symlinks at
every step, including links inside the directory. Directories need read and
search permission.

Use one nonblank UTF-8 line per file, at most 4096 bytes including an optional
final LF or CRLF. The loader removes that ending, preserves spaces and rejects
control characters. Protocol-specific validation belongs to the caller.
Missing, unreadable or invalid files return sanitized errors. Run
`cargo test --locked --test credentials` for isolated file and redaction tests.
