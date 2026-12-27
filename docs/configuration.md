# Credential references

The binary still supports only `--version`. The configuration module validates
names and selects a directory from supplied inputs without reading the process
environment or filesystem.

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
invalid selection fails without fallback. The future file loader must enforce
containment, including symlinks, and reject missing, empty or invalid required
files before startup. Deployment handles decryption.
