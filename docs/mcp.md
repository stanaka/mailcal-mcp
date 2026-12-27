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
