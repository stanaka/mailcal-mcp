# Service configuration

The binary still supports only `--version`. `config::services::parse` accepts
up to 64 KiB of UTF-8 TOML in memory. It performs no file or network access.
CLI startup wiring, process environment collection and endpoint selection are pending.

```toml
draft_creation = false
http_bearer_credential = "http-token"

[mail]
username = "reader@example.invalid"
credential = "mail-password"

[calendar]
username = "reader@example.invalid"
credential = "calendar-password"
```

Include one or both service tables. Each enables one account and requires
both strings. Usernames must be nonblank, free of control characters and at
most 1024 UTF-8 bytes. Use the same credential filename in both tables to
share an upstream password. Unknown keys and inline secret fields fail validation.

Place optional settings before the first table. Only `draft_creation = true`
enables draft creation and requires mail. It grants no read access to Drafts.
Omit `http_bearer_credential` to leave HTTP bearer authentication disabled.

The `toml` crate handles syntax, duplicate keys and nesting limits. Only
`std`, `parse` and `serde` are enabled to decode a table for separate schema
validation. Run `cargo test --locked --test config_toml` for parser checks.

## Injected environment overrides

Pass all `MAILCAL_` entries as UTF-8 name/value pairs to
`config::services::parse_with_overrides(toml, entries)`. Preserve duplicates.
The parser reads no process state and rejects duplicate names and any supplied
name outside this case-sensitive list.

| Name | TOML field | Example value |
| --- | --- | --- |
| `MAILCAL_MAIL_USERNAME` | `mail.username` | `reader@example.invalid` |
| `MAILCAL_MAIL_CREDENTIAL` | `mail.credential` | `shared-key` |
| `MAILCAL_CALENDAR_USERNAME` | `calendar.username` | `reader@example.invalid` |
| `MAILCAL_CALENDAR_CREDENTIAL` | `calendar.credential` | `shared-key` |
| `MAILCAL_HTTP_BEARER_CREDENTIAL` | `http_bearer_credential` | `http-token` |
| `MAILCAL_DRAFT_CREATION` | `draft_creation` | `false` |

Values are literal strings except for draft permission, which accepts only
`true` or `false`. Supply credential filenames only. Overrides replace matching
TOML values before validation. Wrong TOML types and unknown fields still fail.
Either account field enables its service, so the merged account must include
both fields. Empty values cannot disable a service or authentication.

## Credential references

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

## Startup preparation

Call `config::startup::prepare(toml, entries, explicit, credentials_directory)`
with the override pairs above and optional directory paths. Preparation validates
the merged settings first, then reads each distinct required filename once per
call. Only enabled accounts and a configured HTTP bearer require files. Any
failure returns a sanitized error without a partial configuration.

The returned `ReadyConfig` holds the resolved credentials in memory. Preparation
opens no network connections. Run `cargo test --locked --test startup` to check
resolution, failure handling and redaction with synthetic files.
