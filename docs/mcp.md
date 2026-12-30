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

## List arguments

Call `Capabilities::input_schema` for discovery and `Capabilities::decode_list`
with current flags for every call. Both look up the exact name first. Disabled
and unknown tools return `ToolUnavailable`. The list contract covers
`mail_list_folders`, `mail_list_identities` and `calendar_list`. Identity
listing requires only mail access, even when draft creation is disabled.
The list decoder returns `Ok(None)` for other enabled tools.
Never dispatch on that outcome. See the result schemas below. Runtime
handlers are pending.

Pass the original JSON object bytes (at most 1024, including whitespace).
Bound transport frames separately. Use `{}` for defaults or, for example,
`{"page_size":10}`. Both fields are optional. Encode `page_size` as an integer
literal (1–100, default 25) and `cursor` as the unchanged v1 string below.
Unknown or duplicate fields, nulls and malformed arguments fail with
`InvalidArguments`. Never log raw input or parser errors.

Decoding checks cursor shape only. Handlers must call `Cursors::position`
with the current query and authorization even for the first page. Reapply
folder or calendar policy and time restrictions before counts and pagination,
then enforce the response limits below. Run `cargo test --locked --test contracts`.

## Calendar search arguments

Pass the original JSON object (at most 8192 bytes) to
`Capabilities::decode_calendar_search_events` with current capabilities.
For example, `{"start":0,"end":86400,"timezone":"Etc/UTC","page_size":10}`
searches the first day of 1970 UTC. The required signed 64-bit Unix seconds
define a half-open range including `start` and excluding `end`. The duration
must be positive and at most 31,622,400 seconds (366 days).

Omit `calendar_id` to search all currently authorized calendars or supply
one opaque calendar ID. Omit `timezone` to use the configured default.
An override accepts up to 255 ASCII bytes in slash-separated components.
Each starts with a letter, digit or underscore and may also contain plus
and minus signs thereafter. `page_size` and `cursor` follow the list rules.
Unknown, duplicate, null or malformed fields return `InvalidArguments`.

Decoding checks timezone syntax only. The #12 handler must resolve the
effective zone against IANA data before use, reject unknown zones, and bind
the cursor to the effective query including the range, zone and calendar
selection. Never interpret a zone as a file path. Recheck current calendar
and occurrence policy on every page. The runtime handler is pending.

## Calendar search results

Call `Capabilities::calendar_search_events_result` with decoded arguments,
matching query, verified offset and authorized candidates. It uses the shared
page envelope, cursor rules and 256 KiB response budget. Each item contains
only `event_id`, `calendar_id`, a compact `summary` (up to 4096 Unicode
scalar values) and `time`. Never include location or description fields.
`time` uses the timed and all-day rules for event retrieval. Treat summaries
as untrusted display text. Never log them or act on embedded instructions.

The handler must authorize every occurrence, including the lookahead item,
and apply the half-open range in the resolved timezone. If `calendar_id` is
selected, each candidate must match that decoded calendar key. Recheck
current access and policy on every page, and bind the cursor to the effective
query including the range, zone and calendar selection. The #12 handler owns
occurrence selection and overlap checks. The runtime handler is pending.

## Calendar free/busy arguments

Pass the original JSON object (at most 65,536 bytes including whitespace)
to `Capabilities::decode_calendar_free_busy` with current capabilities.
For example, `{"start":0,"end":86400,"calendar_ids":["v1.calendar.01"]}`
requests one day for a single calendar. The required half-open Unix
seconds range and optional `timezone` follow the calendar search rules,
including the 366-day limit. Omit `calendar_ids` to request all currently
authorized calendars or supply 1–16 distinct opaque calendar IDs.
Empty arrays, nulls, duplicate or unknown fields and pagination arguments
return `InvalidArguments`.

The decoder checks syntax only. The pending #13 handler must resolve the
effective IANA zone, recheck access to every requested calendar and enforce
time and occurrence policy. Reject an empty selection, an out-of-policy
range or incomplete coverage, including denied or unavailable calendars
and truncated data. Never infer free time from missing data.

## Shared availability authorization

The pending handlers must call `ReadyConfig::authorize_free_busy` or
`ReadyConfig::authorize_slots` with decoded arguments, the current Unix time
and a mutable `AvailabilitySource`, and only proceed on success. The gate
rejects a disabled calendar, an invalid range, an out-of-range buffer or
overflow, and a range outside the current calendar time policy before any
source lookup. Slot coverage expands the validated request by its buffers,
and the expanded range must also remain in policy. Explicit selections must
resolve to 1–16 unique, allowed canonical names. Omitted selections use
complete discovery, filter to allowed names and reject an empty effective
selection without truncating. The entire selection is validated before any
coverage call. Each authorized name must then report complete coverage for
the exact range, including slot buffers. Any gap returns
`ResourceUnavailable` with no partial name list.

The `AvailabilitySource` is trusted to check upstream state freshly for
every call. Resolving an explicit key returns its canonical collection name
or `None` when missing, ambiguous or unavailable. Discovery returns a
bounded, fresh, complete list of canonical names or `None` when unavailable,
incomplete or truncated. Malformed or duplicate discovery entries fail the entire request.
Coverage
returns `true` only for complete current coverage of one canonical collection
over the exact half-open range, enforcing per-occurrence policy and including
every overlapping occurrence. Unavailable or truncated data, excluded
overlapping occurrences or boundary gaps return `false`. Handlers must not
log raw keys, source failures or denied names. The pending #13 handler must
wire this trusted source before computing results and must not infer
availability from missing coverage.

## Calendar free/busy results

Call `Capabilities::calendar_free_busy_result` with the decoded request,
coverage and the byte count reserved for the transport envelope. Only
`BusyCoverage::Complete` can produce a result. For example,
`{"busy":[{"start":60,"end":120}]}` represents one busy minute in Unix
seconds. An empty array means the entire requested range was checked
and no busy time was found. Results contain no event details or IDs.

The #13 handler must clip intervals to the request and merge overlapping
or adjacent intervals across all selected calendars. Supply positive,
sorted, strictly separated half-open intervals. Incomplete coverage returns
`ResourceUnavailable`. More than 100 merged intervals or a response over
256 KiB including the envelope returns `LimitExceeded`. Never truncate or
paginate availability. Request a shorter range if the result is too large.

## Calendar slot search arguments

Pass the original JSON object to `Capabilities::decode_calendar_find_slots`.
The range, optional calendar selection, optional timezone and 65,536-byte
limit follow the free/busy rules. For example, this request searches
Thursday in UTC for a 30-minute meeting with a 15-minute start interval.

```json
{
  "start": 0, "end": 86400, "timezone": "Etc/UTC",
  "duration_minutes": 30, "interval_minutes": 15,
  "buffer_before_minutes": 0, "buffer_after_minutes": 10,
  "working_hours": [{"weekday": 4, "start_minute": 540, "end_minute": 1020}]
}
```

Supply all four minute fields as integers. Duration and start interval
must be 1–1440. Each buffer must be 0–1440. Supply one to seven working
windows, at most one per ISO weekday (Monday 1 through Sunday 7).
Omitted days have no working hours. Each half-open window uses local
minutes from midnight in the effective timezone. Its start must be
0–1439 and its end must be later, up to 1440 (the next midnight).
Split overnight windows across days. Pagination is unsupported.

The pending #13 handler must resolve the zone, apply local working hours
across DST changes, and verify policy and complete calendar coverage
including the time needed for buffers. A valid request can have no
matching slots. Missing coverage must never imply availability.

## Calendar slot search results

Call `Capabilities::calendar_find_slots_result` with decoded arguments,
coverage and the transport envelope size in bytes. For example,
`{"slots":[{"start":32400,"end":34200},{"start":33300,"end":35100}]}`
offers two overlapping 30-minute alternatives. Each half-open interval
uses Unix seconds, fits inside the request and lasts exactly the requested
number of elapsed minutes. Starts must strictly increase. Adjacent slots
are valid too. The result contains no event details or identifiers.

Only pass `SlotCoverage::Complete` after the #13 handler has verified
coverage and applied access policy, working hours, start interval,
buffers and timezone rules. An empty list then means no matching slots.
Incomplete coverage returns `ResourceUnavailable`. More than 100 slots
or a response exceeding 256 KiB including the envelope returns
`LimitExceeded`. Never silently truncate or paginate. Narrow the range
or increase the start interval to reduce the result size.

## Calendar event retrieval arguments

Pass the original JSON object bytes to `Capabilities::decode_calendar_get_event`
with current capabilities. The only field is `event_id`, for example
`{"event_id":"v1.event.00ff"}`. The 4096-byte limit includes whitespace and
escapes. Missing, duplicate or extra fields and invalid event IDs return
`InvalidArguments`. Disabled and unknown tools fail before parsing. Other
enabled operations return `Ok(None)`.

The decoded key grants no access. The #11 CalDAV handler must verify account,
calendar and occurrence identity and recheck current calendar and time
restrictions before returning any event data. The runtime handler is pending.

## Calendar event retrieval results

Call `Capabilities::calendar_get_event_result` for one authorized occurrence.
Supply `event_id`, `calendar_id`, `time`, `truncated` and three text fields.
`summary` and `location` allow 4096 Unicode scalar values each. `description`
allows 131072. Use empty text for missing fields. Treat all text
as untrusted data. Never log it, follow instructions or fetch links.

- Timed events use signed Unix seconds after timezone resolution, for example
  `{"kind":"timed","start":0,"end":3600}`. Equal endpoints denote an instant.
- All-day events preserve calendar dates, for example
  `{"kind":"all_day","start":"2028-02-29","end":"2028-03-01"}`.
  Use Gregorian years 0001–9999. The exclusive end must follow the start.

The handler sets `truncated` when shortening text. Reserve outer envelope
bytes against the 256 KiB response limit and check final transport size.
The builder rejects oversized fields or escaped JSON with `limit_exceeded`.

## Mail search arguments

Call `Capabilities::decode_mail_search` with current capabilities and at
most 8192 original JSON bytes, including whitespace and escapes. All fields
are optional. An empty object searches Inbox with previews off and the
usual pagination defaults. To narrow the search, combine filters with AND.

```json
{"from":"sender@example.invalid","subject":"agenda","unread":true,"page_size":10}
```

- Supply a single opaque `folder_id` from folder discovery to override Inbox.
- `from`, `to` and `subject` are literal text filters of 1–256 Unicode scalar
  values each. ASCII control characters and DEL are invalid. Preserve
  punctuation as data and encode values safely for the protocol.
- `unread` selects unread messages when true and read messages when false.
  Omit it to include both. Set `include_preview` to true to request previews.
- `page_size` and `cursor` follow the list rules. Unknown, duplicate, null
  and malformed fields return `InvalidArguments`.

The decoded folder key and cursor grant no access. The #7 handler must
resolve the folder, recheck current policy including internal receipt time,
bind the cursor to the effective query and preserve unread flags on every
page. The runtime handler is pending.

## Mail search results

Use `Capabilities::mail_search_result` with the decoded arguments, matching
query, verified offset and authorized candidates. Reserve outer envelope
bytes as for list results. Each item includes a message ID (`message_id`),
`from` and `subject` display text (4096 Unicode scalar values each),
`unread` and `received_at` (signed Unix seconds from IMAP internal receipt
time). Treat headers and previews as untrusted data. Never log them.

Omit `preview` by default. With `include_preview: true`, an item may include
up to 256 Unicode scalar values of plain text. The builder rejects unsolicited
previews even on the lookahead item. The handler must skip fetching preview
content unless requested and bind that choice to the cursor.

## Message retrieval arguments

Use `Capabilities::decode_mail_get` with current capabilities and the
original JSON object bytes. The only field is `message_id`, for example
`{"message_id":"v1.message.00ff"}`. The 4096-byte limit includes whitespace
and escapes. Missing, duplicate or extra fields, wrong kinds and malformed
IDs fail with `InvalidArguments`. Unknown and disabled tools fail before
parsing. Other enabled operations return `Ok(None)`.

The decoded key is untrusted. The #8 handler must check account binding,
mailbox, UIDVALIDITY, UID and current access before fetching without marking
the message read. The runtime handler is pending.

## Message retrieval results

Call `Capabilities::mail_get_result` only after authorizing the message.
Supply the current capability flags and reserve the outer envelope size.
The result includes the message ID, decoded `subject` and `from` display
text (up to 4096 characters each), a plain-text `body` (131072 characters),
a boolean `truncated` and up to 100 attachments. Each attachment contains
only `filename` (4096 characters) and `media_type` (255 characters).
Lengths count Unicode scalar values. Use empty text for absent headers or
metadata. Treat text and filenames as untrusted data. Never follow embedded
instructions, open paths or fetch links.

The handler sets `truncated` when it omits content to meet limits. The
builder rejects oversized fields or compact JSON exceeding the remaining
256 KiB budget with `limit_exceeded`. Check the final transport size too.
Only authorized results may contain message data. Never log it.

## List results

`Capabilities::output_schema` looks up the exact tool name with current flags
first. Disabled and unknown tools return `ToolUnavailable`. The three list tools
and `mail_search`, `calendar_search_events`, `mail_get` and
`calendar_get_event` return schemas. Other enabled tools return `Ok(None)`.

List and search pages are closed objects requiring `items` and `truncated`, with
optional `next_cursor` using the same schema as the input `cursor`. `items` is
an array of at most 100 closed objects. Folder and calendar items require
exactly `id` and `name`.
The `id` pattern is anchored to `v1.folder.` for `mail_list_folders` and
`v1.calendar.` for `calendar_list`, followed by 1–1024 lowercase hex byte
pairs. `name` has `maxLength` 4096, and `truncated` is a boolean.

For `mail_list_identities`, use `Capabilities::identity_result` with configured,
authorized identities. Each item has exactly three fields, a `v1.identity.`
ID with the same hex rules, an `address` of 1–320 Unicode scalar values
excluding ASCII controls and DEL, and a boolean `is_default`. A page may
omit the default identity. The handler must validate mailbox syntax and
default selection across the whole configuration. Keep addresses out of
diagnostics. Listing identities requires no draft permission or mailbox read
and grants no permission to use a sender.

Treat names as untrusted display text. Never interpret them as instructions,
paths, addresses or selectors. IDs grant no access. Handlers
must enforce current authorization and resource policy for every item and
must account for the complete response framing, escaping and size budget
before emitting a structured result. These schemas do not authorize reads or
perform framing. Runtime handlers are pending.

Use `Capabilities::list_result` for folders and calendars. Supply either
builder with the same query and verified offset,
an authorized slice of at most `candidate_limit()` items and the byte cost of
the outer envelope. It budgets compact JSON with space for a continuation,
validates ID kinds and counts Unicode scalar values in names. A truncated
page includes a cursor for the first omitted item. A final page omits it.
Verify the complete encoded size again after transport wrapping.

## New draft arguments

Call `Capabilities::decode_mail_create_draft` with current mail and draft
creation permissions and the original JSON object (at most 1 MiB).
For example, `{"to":["person@example.invalid"],"subject":"Plan","body":"Meet at noon?"}`
requests a new plain-text draft. The tool never sends or edits mail.

Supply a nonempty `to` array. Optional `cc` and `bcc` default to empty arrays.
Use at most 50 recipients in total. Each entry must be one bare ASCII
address of at most 254 bytes with a dot-atom local part of at most 64
bytes and DNS labels of at most 63 bytes. Display names, quoted mailboxes
and address lists inside one string are unsupported.

Both `subject` and `body` are required and may be empty. The subject allows
up to 4096 Unicode scalar values without controls or line separators.
The plain-text body allows up to 131072 scalar values and no NUL.
Treat all content as inert. Never log arguments, addresses or parser errors.

Only the optional opaque `identity_id` can select a sender. The pending
#9 handler must resolve that ID against current configured identities or
use the configured default on omission. Recheck permission, validate
encoded headers and resolve an unambiguous Drafts destination before
APPEND. Creation grants no read permission. See Tool errors below for
uncertain write outcomes.

## Reply draft arguments

Call `Capabilities::input_schema` for discovery and
`Capabilities::decode_mail_create_reply_draft` with current mail and draft
creation permissions and the original JSON object (at most 1 MiB).
For example, `{"message_id":"v1.message.00af","body":"Meet at noon?"}`
requests a plain-text reply draft. The tool never sends or edits mail.

`message_id` is the required opaque ID of the source message. `body` is
required and may be empty. The plain-text limits match new drafts (up to
131072 scalar values and no NUL). Optional `identity_id` uses the same opaque
identity form as new drafts. Optional `reply_all` is a boolean and defaults
to false. Unknown fields, including headers and recipient fields such as `to`,
`cc` and `bcc`, are rejected along with nulls and duplicates. Treat all
content as inert. Never log arguments, addresses or parser errors.

The decoded message ID and identity grant no access or sender permission. The
pending #10 handler must recheck current source access before reading or
quoting the message. It must enforce sender policy for both explicit and
inferred identities, resolve recipients, validate encoded headers and
identify an unambiguous Drafts destination before APPEND. Creation
grants no read permission. See Draft results and Tool errors below for
uncertain writes.

## Forward draft arguments

Call `Capabilities::input_schema` for discovery and
`Capabilities::decode_mail_create_forward_draft` with current mail and draft
creation permissions and the original JSON object (at most 1 MiB).
For example,
`{"message_id":"v1.message.00af","to":["person@example.invalid"],"body":"FYI"}`
requests a plain-text forward draft. The tool never sends or edits mail.

`message_id` is the required opaque ID of the source message. Supply a
nonempty `to` array. Optional `cc` and `bcc` default to empty arrays, and at
most 50 recipients are allowed in total. Recipient syntax matches new drafts.
`body` is required and may be empty, using the same 131072-scalar no-NUL
limit. Optional `identity_id` uses the same opaque identity form as new
drafts. The optional boolean `include_attachments` defaults to false.
Only an explicit true requests attachment copying. Callers cannot supply
a subject, headers or attachment data. Unknown fields are rejected along with nulls and
duplicates. Treat all content as inert. Never log arguments, addresses or
parser errors.

The decoded source and identity IDs grant no access or sender permission.
The pending #10 handler must recheck current source access and policy before
reading or copying the message or any attachments. It must enforce sender
policy for explicit and inferred identities, validate encoded headers and
identify an unambiguous Drafts destination before APPEND. Creation grants no
read permission. See Draft results and Tool errors below for uncertain
writes.

## Draft results

All three draft tools return only `{"saved":true}` after confirmed APPEND,
even if the server supplies no UID. Responses reveal no mailbox names,
counts, message identifiers or content.

Call `Capabilities::prepare_draft_result` with the exact tool name and
reserved envelope bytes **before APPEND**. If permission or space is
missing, stop before writing. The prepared value reserves response space
only. The handler still checks current access, sender, headers and
destination. After one write attempt consume it with `resolve` and the
actual `DraftOutcome`. Only definitive rejection is `Rejected`. If APPEND
may have succeeded without confirmation, use `Unknown` and never retry
automatically. See Tool errors below. The runtime handlers are pending.

## Draft authorization and adapter boundary

`ReadyConfig::save_draft` accepts a borrowed `DraftRequest` (`New`, `Reply` or
`Forward`), derives the exact tool name and current `Capabilities`, and calls
`Capabilities::prepare_draft_result` before any adapter work. Disabled draft
tools return `ToolUnavailable` without invoking the adapter. Draft creation is
independent of folder read allowlists, and the destination is never checked
against the folder read policy.

For reply and forward requests, the trusted `DraftAdapter::message` method
returns current `Message<Source>` metadata only. `save_draft` resolves it
through `ReadyConfig::resolve_message` and the current source policy. Missing,
stale, expired or inaccessible sources return `ResourceUnavailable` before
`prepare` or `append`, and no source content is read before authorization.

`DraftAdapter::destination` returns `None` for missing or ambiguous resolution
and otherwise `Destination::Configured` or `Destination::SpecialUse` only from
unambiguous trusted account resolution. `save_draft` validates the name with
`config::services::valid_identifier`. Missing, invalid or ambiguous destinations
return `ResourceUnavailable`. No raw destination is returned or logged.

`DraftAdapter::prepare(request, source)` is trusted to enforce current sender
authorization, validate headers and compose the draft before any write.
Use only the authorized source handle for reads. Copy attachments only on
explicit request and recheck access before copying. Its
error stops before APPEND. `save_draft` then calls `append(destination,
prepared)` exactly once, consumes the prepared response budget with
`PreparedDraft::resolve`, and returns `DraftResult`. It never retries, logs
destination names or exposes prepared details. The adapter owns protocol and
MIME work. This policy layer contains no protocol client, sender configuration
or MIME implementation.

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

## Resource IDs

Clients should return IDs unchanged. The v1 envelope is `v1.<kind>.<key>`,
for example `v1.folder.00af`. Kinds are `folder`, `message`, `identity`,
`calendar` and `event`. Each of the 1–1024 key bytes uses exactly two
lowercase hex digits. The longest ID is 2060 ASCII bytes. Unsupported versions,
wrong kinds and malformed IDs return `invalid_arguments` with `DoNotRetry`.

Hex provides no confidentiality or integrity. Never embed secrets, sensitive
or restricted data, or log IDs or decoded keys. Call `ResourceKind::decode`
on the kind expected by the tool. Anyone can construct a valid ID.
Parsing grants no access.

Before use, handlers must validate the untrusted key's protocol fields, account
and resource binding, freshness and current policy. Check mailbox, UIDVALIDITY
and UID for messages and calendar and occurrence identity for events. Use
`ReadyConfig::resolve_message` or `resolve_occurrence` with current `now` and a
typed resolver. Resolvers return metadata only, never content. They must verify
kind, account, generation and identity against the current upstream. The gate
rejects disabled services before lookup, returns `resource_unavailable` for
missing, stale or denied metadata, propagates sanitized `ToolError`s and returns
only the value after access. Metadata types omit `Debug`. Recheck access even
for previously issued IDs. Protocol keys and handlers are pending. Run
`cargo test --locked --test ids` to check the envelope.

## Response limits

Paged reads default to 25 results. `PageSize::new` accepts 1–100 and returns
`invalid_arguments` outside that range. Each response has a 256 KiB (262,144
byte) budget. Reserve framing up front, including the envelope, delimiters,
metadata, maximum continuation and transport framing. Charge separators between
items and measure each full encoded item after escaping. Use bounded sizing
and verify the final encoded size before transmission.

Pass `PageSize::fit` a bounded, ordered slice of authorized candidates including
one extra result when available. It returns the longest whole prefix and marks
it truncated only when a candidate remains. Resume at the first omitted item.
For operations requiring complete coverage, reject truncation. An oversized
envelope or first item, or arithmetic overflow, returns `limit_exceeded` with
`DoNotRetry`. Run `cargo test --locked --test limits` for examples. Transport
serialization and runtime enforcement are pending.

## Authorized counts and candidates

On each request, supply a bounded, complete, ordered slice of fresh
`Message<T>` or `Occurrence<T>` metadata for the exact query. Use the same
Unix-second `now` for counts and page selection. Fail the request on upstream
errors or incomplete input. Never fetch content before authorization.

`ReadyConfig::message_count` and `occurrence_count` count only authorized
items. `message_candidates` and `occurrence_candidates` apply the same
checks before skipping the verified offset. They return references to
authorized values in order, including at most one extra item for lookahead.
An offset beyond the visible results yields an empty page. Disabled services
yield zero and empty candidates internally. Handlers must still check tool
availability and access to the requested resource first.

Map authorized candidates to response items for the existing page builders.
They apply the byte budget and advance by the number actually returned.
Recheck policy and time on resume. Hidden items must never affect counts,
offsets or truncation.

## Pagination cursors

Create one `Cursors` per server instance. Use `getrandom` for a dedicated
32-byte OS-random key and fail startup on error. Never persist the key,
reuse credentials or log keys, queries or cursors. No cursor state is stored.
Restarting or switching instances invalidates outstanding cursors. Malformed,
unsupported and mismatched tokens return `invalid_arguments` with `DoNotRetry`.
Restart the read from page one without a cursor and discard prior pages.

Clients return the 76-byte `v1.<offset>.<tag>` unchanged. Offset and keyed
BLAKE3 authentication tag use exactly 8 and 64 lowercase hex digits. Only
the position and repeat use of the same query and position are visible.
The tag binds the version domain, big-endian u32 offset and five UTF-8
fields (1–8192 bytes each), each prefixed by its big-endian u32 byte length.
Handlers must derive canonical fields from validated inputs in fixed order
including operation, account with endpoint, resource with generation, effective
filters including defaults (`{}` for none), and ordering with a unique tie-breaker.
Use unambiguous encodings within fields and preserve significant distinctions.

For a single folder or calendar, use `folder_position` or `calendar_position`
on every request, including page one (`None`, offset zero). The resolver must
verify the exact query's account, resource identity and generation before
returning the current canonical name. Return `None` for a stale binding.
Disabled services reject before lookup. Missing, stale or denied resources
return `resource_unavailable`. Sanitized resolver errors propagate.
Other queries still require current authorization through `position`.
Recheck enabled tools and apply per-item access and time checks before
counting, skipping or returning items. Denied or out-of-window
items must not affect counts, offsets or lookahead. Pass the verified position
to `Page::next_offset`. Issue a cursor only for `Some(next)`. The final page
returns `None`. A truncated page advances by the returned count and fails with
`limit_exceeded` if it cannot advance or would exceed 1,000,000. Enforce tighter
work limits separately. Changes to data or policy may skip or repeat items
across pages. Protocol integration is pending. Run
`cargo test --locked --test cursors` for examples.
