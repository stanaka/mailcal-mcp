# MCP capability registry

The binary still supports only `--version`. The registry is compiled through
`tests/registry.rs` until handlers and transports are available.

| Required flags | Tools | Access |
| --- | --- | --- |
| `mail` | `mail_list_folders`, `mail_search`, `mail_get`, `mail_list_identities` | Read-only |
| `mail` and `draft_creation` | `mail_create_draft`, `mail_create_reply_draft`, `mail_create_forward_draft` | Non-idempotent write |
| `calendar` | `calendar_list`, `calendar_search_events`, `calendar_get_event`, `calendar_free_busy`, `calendar_find_slots` | Read-only |

All flags default to false. Transports should use `Capabilities::list` for discovery
and `Capabilities::lookup` with current, server-configured flags before dispatch.
Only exact names match. Disabled and unknown names both return `None`.

Handlers must still enforce current resource and sender policy, including access
to reply and forward sources. Draft creation permission is independent of reading
the Drafts folder. Never retry an ambiguous draft write.

## Tool errors

`ToolError` supplies a fixed code (up to 32 bytes), message (up to 96 bytes)
and typed retry guidance. Display adds two separator bytes. Keep raw causes,
arguments and resource details out of both diagnostics and error responses.
Use `ToolUnavailable` for unknown and disabled tools alike, and
`ResourceUnavailable` for missing and inaccessible resources alike.

- `DoNotRetry` means do not repeat the unchanged request.
- `RetryLater` applies only to read timeouts.
- `CheckDraftsFirst` means never retry automatically. Ask the user to check
  Drafts in their mail client before resubmitting.

Pass the actual operation's access to `in_flight_io`. Use read semantics for
preliminary reads. Once APPEND may have started, any loss of confirmation
(including a timeout or malformed reply) means `draft_status_unknown`.
Use `draft_rejected` only for a definitive rejection. Confirmed success
without a UID is still success. Transport encoding and dispatch are pending.
