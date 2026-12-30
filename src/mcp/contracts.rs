use super::{
    cursor::{Cursors, Query},
    error::ToolError::{self, InvalidArguments},
    ids::{ResourceKind, UntrustedKey},
    limits::{Framing, PageSize, MAX_RESPONSE_BYTES, MAX_RESULTS},
    registry::Capabilities,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

pub struct ListArguments {
    pub page_size: PageSize,
    /// Unauthenticated until the handler calls Cursors::position.
    pub cursor: Option<String>,
}

impl ListArguments {
    fn new(size: Option<i64>, cursor: Option<String>) -> Result<Self, ToolError> {
        if cursor.as_deref().is_some_and(|s| !valid_shape(s)) {
            return Err(InvalidArguments);
        }
        Ok(Self {
            page_size: PageSize::new(size)?,
            cursor,
        })
    }
}

/// Half-open Unix-second range. The handler must resolve the zone and authorize occurrences.
pub struct CalendarSearchArguments {
    pub start: i64,
    pub end: i64,
    pub calendar: Option<UntrustedKey>,
    pub timezone: Option<String>,
    pub page: ListArguments,
}

pub struct CalendarFreeBusyArguments {
    pub start: i64,
    pub end: i64,
    pub calendars: Option<Vec<UntrustedKey>>,
    pub timezone: Option<String>,
}

pub struct WorkingHours {
    pub weekday: i64,
    pub start_minute: i64,
    pub end_minute: i64,
}

pub struct CalendarFindSlotsArguments {
    pub range: CalendarFreeBusyArguments,
    pub duration_minutes: i64,
    pub interval_minutes: i64,
    pub buffer_before_minutes: i64,
    pub buffer_after_minutes: i64,
    pub working_hours: Vec<WorkingHours>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarSearchInput {
    start: i64,
    end: i64,
    #[serde(default, deserialize_with = "present")]
    calendar_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    timezone: Option<String>,
    #[serde(default, deserialize_with = "present")]
    page_size: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarFreeBusyInput {
    start: i64,
    end: i64,
    #[serde(default, deserialize_with = "present")]
    calendar_ids: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    timezone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarFindSlotsInput {
    start: i64,
    end: i64,
    #[serde(default, deserialize_with = "present")]
    calendar_ids: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    timezone: Option<String>,
    duration_minutes: i64,
    interval_minutes: i64,
    buffer_before_minutes: i64,
    buffer_after_minutes: i64,
    working_hours: Vec<WorkingHours>,
}

pub struct MailSearchArguments {
    /// None means Inbox. A decoded key still requires authorization.
    pub folder: Option<UntrustedKey>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub subject: Option<String>,
    pub unread: Option<bool>,
    pub include_preview: bool,
    pub page: ListArguments,
}

pub struct DraftArguments {
    pub identity: Option<UntrustedKey>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
}

pub struct ReplyDraftArguments {
    pub message: UntrustedKey,
    pub identity: Option<UntrustedKey>,
    pub reply_all: bool,
    pub body: String,
}

pub struct ForwardDraftArguments {
    pub message: UntrustedKey,
    pub identity: Option<UntrustedKey>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub include_attachments: bool,
    pub body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(default, deserialize_with = "present")]
    page_size: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailGetInput {
    message_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarGetEventInput {
    event_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailSearchInput {
    #[serde(default, deserialize_with = "present")]
    folder_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    from: Option<String>,
    #[serde(default, deserialize_with = "present")]
    to: Option<String>,
    #[serde(default, deserialize_with = "present")]
    subject: Option<String>,
    #[serde(default, deserialize_with = "present")]
    unread: Option<bool>,
    #[serde(default)]
    include_preview: bool,
    #[serde(default, deserialize_with = "present")]
    page_size: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailCreateDraftInput {
    #[serde(default, deserialize_with = "present")]
    identity_id: Option<String>,
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    subject: String,
    body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailCreateReplyDraftInput {
    message_id: String,
    #[serde(default, deserialize_with = "present")]
    identity_id: Option<String>,
    #[serde(default)]
    reply_all: bool,
    body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailCreateForwardDraftInput {
    message_id: String,
    #[serde(default, deserialize_with = "present")]
    identity_id: Option<String>,
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    #[serde(default)]
    include_attachments: bool,
    body: String,
}

// Only omission selects the default. Explicit null must fail.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl<'de> Deserialize<'de> for WorkingHours {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{value::MapAccessDeserializer, MapAccess, Visitor};

        struct WorkingHoursVisitor;

        impl<'de> Visitor<'de> for WorkingHoursVisitor {
            type Value = WorkingHours;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a working hours object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                // Require object syntax while retaining Serde's duplicate field checks.
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Window {
                    weekday: i64,
                    start_minute: i64,
                    end_minute: i64,
                }
                let Window {
                    weekday,
                    start_minute,
                    end_minute,
                } = Window::deserialize(MapAccessDeserializer::new(map))?;
                Ok(WorkingHours {
                    weekday,
                    start_minute,
                    end_minute,
                })
            }
        }

        deserializer.deserialize_map(WorkingHoursVisitor)
    }
}

const MAX_ADDRESS: usize = 320;
const MAX_NAME: usize = 4096;
const CURSOR_LEN: usize = 76;
const MAX_SUBJECT: usize = 4096;
const MAX_FROM: usize = 4096;
const MAX_BODY: usize = 131_072;
const MAX_ATTACHMENTS: usize = 100;
const MAX_FILENAME: usize = 4096;
const MAX_MEDIA_TYPE: usize = 255;
const MAX_SEARCH_TEXT: usize = 256;
const MAX_PREVIEW: usize = 256;
const MAX_DRAFT_BYTES: usize = 1_048_576;
const MAX_DRAFT_RECIPIENTS: usize = 50;
const MAX_BARE_ADDRESS: usize = 254;
const DRAFT_ADDRESS_PATTERN: &str = r"^[A-Za-z0-9!#$%&'*+/=?^_`{|}~-]+(?:\.[A-Za-z0-9!#$%&'*+/=?^_`{|}~-]+)*@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$";
const DRAFT_SUBJECT_PATTERN: &str = r"^[^\u0000-\u001F\u007F-\u009F\u2028\u2029]*$";
const DRAFT_BODY_PATTERN: &str = r"^[^\u0000]*$";
const MESSAGE_PATTERN: &str = r"^v1\.message\.(?:[0-9a-f]{2}){1,1024}$";
const MAX_EVENT_TEXT: usize = 4096;
const MAX_DESCRIPTION: usize = 131_072;
const CALENDAR_PATTERN: &str = r"^v1\.calendar\.(?:[0-9a-f]{2}){1,1024}$";
const EVENT_PATTERN: &str = r"^v1\.event\.(?:[0-9a-f]{2}){1,1024}$";
const FOLDER_PATTERN: &str = r"^v1\.folder\.(?:[0-9a-f]{2}){1,1024}$";
const SEARCH_TEXT_PATTERN: &str = r"^[^\u0000-\u001F\u007F]+$";

fn named_item(pattern: &str) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "name"],
        "properties": {
            "id": {"type": "string", "pattern": pattern},
            "name": {"type": "string", "maxLength": MAX_NAME}
        }
    })
}

fn page_size_schema() -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": MAX_RESULTS})
}

fn cursor_schema() -> Value {
    json!({
        "type": "string",
        "minLength": CURSOR_LEN,
        "maxLength": CURSOR_LEN,
        "pattern": r"^v1\.[0-9a-f]{8}\.[0-9a-f]{64}$"
    })
}

fn valid_shape(token: &str) -> bool {
    token.len() == CURSOR_LEN
        && token.starts_with("v1.")
        && token.bytes().enumerate().skip(3).all(|(i, b)| match i {
            11 => b == b'.',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn event_time_schema() -> Value {
    let interval = |kind: &str, endpoint: Value| {
        json!({
            "type":"object", "additionalProperties":false,
            "required":["kind","start","end"],
            "properties":{"kind":{"const":kind},"start":endpoint,"end":endpoint}
        })
    };
    json!({
        "oneOf":[
            interval("timed",json!({"type":"integer"})),
            interval("all_day",json!({"type":"string","format":"date","pattern":r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$"}))
        ]
    })
}

fn event_schema() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "required":["event_id","calendar_id","summary","location","description","time","truncated"],
        "properties":{
            "event_id":{"type":"string","pattern":EVENT_PATTERN},
            "calendar_id":{"type":"string","pattern":CALENDAR_PATTERN},
            "summary":{"type":"string","maxLength":MAX_EVENT_TEXT},
            "location":{"type":"string","maxLength":MAX_EVENT_TEXT},
            "description":{"type":"string","maxLength":MAX_DESCRIPTION},
            "time":event_time_schema(),
            "truncated":{"type":"boolean"}
        }
    })
}

fn calendar_search_item_schema() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "required":["event_id","calendar_id","summary","time"],
        "properties":{
            "event_id":{"type":"string","pattern":EVENT_PATTERN},
            "calendar_id":{"type":"string","pattern":CALENDAR_PATTERN},
            "summary":{"type":"string","maxLength":MAX_EVENT_TEXT},
            "time":event_time_schema()
        }
    })
}

fn mail_get_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["message_id", "subject", "from", "body", "truncated", "attachments"],
        "properties": {
            "message_id": {
                "type": "string",
                "pattern": MESSAGE_PATTERN
            },
            "subject": {"type": "string", "maxLength": MAX_SUBJECT},
            "from": {"type": "string", "maxLength": MAX_FROM},
            "body": {"type": "string", "maxLength": MAX_BODY},
            "truncated": {"type": "boolean"},
            "attachments": {
                "type": "array",
                "maxItems": MAX_ATTACHMENTS,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["filename", "media_type"],
                    "properties": {
                        "filename": {"type": "string", "maxLength": MAX_FILENAME},
                        "media_type": {"type": "string", "maxLength": MAX_MEDIA_TYPE}
                    }
                }
            }
        }
    })
}

fn search_text_schema() -> Value {
    json!({
        "type": "string",
        "minLength": 1,
        "maxLength": MAX_SEARCH_TEXT,
        "pattern": SEARCH_TEXT_PATTERN
    })
}

const MAX_SEARCH_SECONDS: i64 = 366 * 86400;
const MAX_ZONE: usize = 255;
const MAX_FREE_BUSY_BYTES: usize = 65_536;
const MAX_FREE_BUSY_CALENDARS: usize = 16;

fn instant_schema() -> Value {
    json!({"type":"integer", "minimum":i64::MIN, "maximum":i64::MAX})
}

fn timezone_schema() -> Value {
    json!({
        "type":"string","minLength":1,"maxLength":MAX_ZONE,
        "pattern": "^[A-Za-z0-9_][A-Za-z0-9_+-]*(?:/[A-Za-z0-9_][A-Za-z0-9_+-]*)*$"
    })
}

fn calendar_search_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["start", "end"],
        "properties": {
            "start": instant_schema(),
            "end": instant_schema(),
            "calendar_id": {"type":"string","pattern":CALENDAR_PATTERN},
            "timezone": timezone_schema(),
            "page_size": page_size_schema(),
            "cursor": cursor_schema()
        }
    })
}

fn integer_range_schema(minimum: i64, maximum: i64) -> Value {
    json!({"type": "integer", "minimum": minimum, "maximum": maximum})
}

fn calendar_selection_properties() -> Value {
    json!({
        "start": instant_schema(),
        "end": instant_schema(),
        "calendar_ids": {
            "type": "array",
            "minItems": 1,
            "maxItems": MAX_FREE_BUSY_CALENDARS,
            "uniqueItems": true,
            "items": {"type":"string","pattern":CALENDAR_PATTERN}
        },
        "timezone": timezone_schema()
    })
}

fn calendar_selection_schema(extra: Value, required: &[&str]) -> Value {
    let mut properties = calendar_selection_properties();
    if let (Value::Object(properties), Value::Object(extra)) = (&mut properties, extra) {
        properties.extend(extra);
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties
    })
}

fn calendar_free_busy_schema() -> Value {
    calendar_selection_schema(json!({}), &["start", "end"])
}

fn calendar_find_slots_schema() -> Value {
    calendar_selection_schema(
        json!({
            "duration_minutes": integer_range_schema(1, 1440),
            "interval_minutes": integer_range_schema(1, 1440),
            "buffer_before_minutes": integer_range_schema(0, 1440),
            "buffer_after_minutes": integer_range_schema(0, 1440),
            "working_hours": {
                "type": "array",
                "minItems": 1,
                "maxItems": 7,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["weekday", "start_minute", "end_minute"],
                    "properties": {
                        "weekday": integer_range_schema(1, 7),
                        "start_minute": integer_range_schema(0, 1439),
                        "end_minute": integer_range_schema(1, 1440)
                    }
                }
            }
        }),
        &[
            "start",
            "end",
            "duration_minutes",
            "interval_minutes",
            "buffer_before_minutes",
            "buffer_after_minutes",
            "working_hours",
        ],
    )
}

fn availability_output_schema(property: &str) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [property],
        "properties": {
            (property): {
                "type": "array",
                "maxItems": MAX_RESULTS,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["start", "end"],
                    "properties": {
                        "start": instant_schema(),
                        "end": instant_schema()
                    }
                }
            }
        }
    })
}

// Syntax only. Never use a supplied zone name as a filesystem path.
fn valid_zone_name(zone: &str) -> bool {
    zone.len() <= MAX_ZONE
        && zone.split('/').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
        })
}

fn validate_calendar_time(start: i64, end: i64, timezone: Option<&str>) -> Result<(), ToolError> {
    let span = end.checked_sub(start).ok_or(InvalidArguments)?;
    if !(1..=MAX_SEARCH_SECONDS).contains(&span)
        || timezone.is_some_and(|zone| !valid_zone_name(zone))
    {
        return Err(InvalidArguments);
    }
    Ok(())
}

fn validate_calendar_selection(
    start: i64,
    end: i64,
    timezone: Option<String>,
    calendar_ids: Option<Vec<String>>,
) -> Result<CalendarFreeBusyArguments, ToolError> {
    validate_calendar_time(start, end, timezone.as_deref())?;
    let calendars = match calendar_ids {
        None => None,
        Some(ids) => {
            if !(1..=MAX_FREE_BUSY_CALENDARS).contains(&ids.len()) {
                return Err(InvalidArguments);
            }
            let mut keys = Vec::with_capacity(ids.len());
            for id in ids {
                let key = ResourceKind::Calendar.decode(&id)?;
                if keys.contains(&key) {
                    return Err(InvalidArguments);
                }
                keys.push(key);
            }
            Some(keys)
        }
    };
    Ok(CalendarFreeBusyArguments {
        start,
        end,
        calendars,
        timezone,
    })
}

fn draft_address_schema() -> Value {
    json!({
        "type": "string",
        "maxLength": MAX_BARE_ADDRESS,
        "pattern": DRAFT_ADDRESS_PATTERN
    })
}

fn draft_recipients_schema(min_items: usize) -> Value {
    json!({
        "type": "array",
        "minItems": min_items,
        "maxItems": MAX_DRAFT_RECIPIENTS,
        "items": draft_address_schema()
    })
}

fn mail_create_draft_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["to", "subject", "body"],
        "properties": {
            "identity_id": {
                "type": "string",
                "pattern": r"^v1\.identity\.(?:[0-9a-f]{2}){1,1024}$"
            },
            "to": draft_recipients_schema(1),
            "cc": draft_recipients_schema(0),
            "bcc": draft_recipients_schema(0),
            "subject": {
                "type": "string",
                "maxLength": MAX_SUBJECT,
                "pattern": DRAFT_SUBJECT_PATTERN
            },
            "body": {
                "type": "string",
                "maxLength": MAX_BODY,
                "pattern": DRAFT_BODY_PATTERN
            }
        }
    })
}

fn mail_create_reply_draft_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["message_id", "body"],
        "properties": {
            "identity_id": {
                "type": "string",
                "pattern": r"^v1\.identity\.(?:[0-9a-f]{2}){1,1024}$"
            },
            "message_id": {
                "type": "string",
                "pattern": MESSAGE_PATTERN
            },
            "reply_all": {"type": "boolean"},
            "body": {
                "type": "string",
                "maxLength": MAX_BODY,
                "pattern": DRAFT_BODY_PATTERN
            }
        }
    })
}

fn mail_create_forward_draft_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["message_id", "to", "body"],
        "properties": {
            "message_id": {
                "type": "string",
                "pattern": MESSAGE_PATTERN
            },
            "identity_id": {
                "type": "string",
                "pattern": r"^v1\.identity\.(?:[0-9a-f]{2}){1,1024}$"
            },
            "to": draft_recipients_schema(1),
            "cc": draft_recipients_schema(0),
            "bcc": draft_recipients_schema(0),
            "include_attachments": {"type": "boolean"},
            "body": {
                "type": "string",
                "maxLength": MAX_BODY,
                "pattern": DRAFT_BODY_PATTERN
            }
        }
    })
}

fn mail_search_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "folder_id": {"type": "string", "pattern": FOLDER_PATTERN},
            "from": search_text_schema(),
            "to": search_text_schema(),
            "subject": search_text_schema(),
            "unread": {"type": "boolean"},
            "include_preview": {"type": "boolean"},
            "page_size": page_size_schema(),
            "cursor": cursor_schema()
        }
    })
}

fn mail_search_item_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["message_id", "from", "subject", "unread", "received_at"],
        "properties": {
            "message_id": {"type": "string", "pattern": MESSAGE_PATTERN},
            "from": {"type": "string", "maxLength": MAX_FROM},
            "subject": {"type": "string", "maxLength": MAX_SUBJECT},
            "unread": {"type": "boolean"},
            "received_at": {"type": "integer"},
            "preview": {"type": "string", "maxLength": MAX_PREVIEW}
        }
    })
}

fn draft_tool(name: &str) -> bool {
    matches!(
        name,
        "mail_create_draft" | "mail_create_reply_draft" | "mail_create_forward_draft"
    )
}

#[derive(Serialize)]
pub struct DraftResult {
    saved: bool,
}

#[must_use]
pub struct PreparedDraft(DraftResult);

pub enum DraftOutcome {
    Confirmed,
    Rejected,
    Unknown,
}

impl PreparedDraft {
    /// Resolve exactly one attempted APPEND without a second fallible budget check.
    pub fn resolve(self, outcome: DraftOutcome) -> Result<DraftResult, ToolError> {
        match outcome {
            DraftOutcome::Confirmed => Ok(self.0),
            DraftOutcome::Rejected => Err(ToolError::DraftRejected),
            DraftOutcome::Unknown => Err(ToolError::DraftStatusUnknown),
        }
    }
}

impl Capabilities {
    /// Budget success before APPEND. This does not authorize the sender or destination.
    pub fn prepare_draft_result(
        self,
        name: &str,
        outer_bytes: usize,
    ) -> Result<PreparedDraft, ToolError> {
        self.lookup(name)
            .filter(|tool| draft_tool(tool.name))
            .ok_or(ToolError::ToolUnavailable)?;
        bounded_result(DraftResult { saved: true }, outer_bytes).map(PreparedDraft)
    }

    /// None denotes an enabled tool without an input contract.
    pub fn input_schema(self, name: &str) -> Result<Option<Value>, ToolError> {
        if name == "mail_get" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["message_id"],
                "properties": {
                    "message_id": {
                        "type": "string",
                        "pattern": MESSAGE_PATTERN
                    }
                }
            })));
        }
        if name == "calendar_get_event" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["event_id"],
                "properties": {
                    "event_id": {
                        "type": "string",
                        "pattern": EVENT_PATTERN
                    }
                }
            })));
        }
        if name == "calendar_search_events" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(calendar_search_schema()));
        }
        if name == "calendar_free_busy" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(calendar_free_busy_schema()));
        }
        if name == "calendar_find_slots" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(calendar_find_slots_schema()));
        }
        if name == "mail_search" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_search_schema()));
        }
        if name == "mail_create_draft" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_create_draft_schema()));
        }
        if name == "mail_create_reply_draft" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_create_reply_draft_schema()));
        }
        if name == "mail_create_forward_draft" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_create_forward_draft_schema()));
        }
        Ok(self.has_list_contract(name)?.then(|| {
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "page_size": page_size_schema(),
                    "cursor": cursor_schema()
                }
            })
        }))
    }

    fn list_kind(self, name: &str) -> Result<Option<ResourceKind>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        Ok(match name {
            "mail_list_folders" => Some(ResourceKind::Folder),
            "mail_list_identities" => Some(ResourceKind::Identity),
            "calendar_list" => Some(ResourceKind::Calendar),
            _ => None,
        })
    }

    /// None denotes an enabled tool without a declared result contract.
    pub fn output_schema(self, name: &str) -> Result<Option<Value>, ToolError> {
        if draft_tool(name) {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(json!({
                "type":"object","additionalProperties":false,"required":["saved"],
                "properties":{"saved":{"type":"boolean","const":true}}
            })));
        }
        if name == "mail_get" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_get_schema()));
        }
        if name == "calendar_get_event" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(event_schema()));
        }
        if name == "calendar_free_busy" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(availability_output_schema("busy")));
        }
        if name == "calendar_find_slots" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(availability_output_schema("slots")));
        }
        let item = match self.list_kind(name)? {
            Some(ResourceKind::Folder) => named_item(FOLDER_PATTERN),
            Some(ResourceKind::Calendar) => named_item(CALENDAR_PATTERN),
            Some(ResourceKind::Identity) => json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["id", "address", "is_default"],
                "properties": {
                    "id": {"type": "string", "pattern": r"^v1\.identity\.(?:[0-9a-f]{2}){1,1024}$"},
                    "address": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_ADDRESS,
                        "pattern": r"^[^\u0000-\u001F\u007F]+$"
                    },
                    "is_default": {"type": "boolean"}
                }
            }),
            None if name == "mail_search" => mail_search_item_schema(),
            None if name == "calendar_search_events" => calendar_search_item_schema(),
            _ => return Ok(None),
        };
        let schema = json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["items", "truncated"],
            "properties": {
                "items": {
                    "type": "array",
                    "maxItems": MAX_RESULTS,
                    "items": item
                },
                "truncated": {"type": "boolean"},
                "next_cursor": cursor_schema()
            }
        });
        Ok(Some(schema))
    }

    pub fn decode_list(self, name: &str, raw: &[u8]) -> Result<Option<ListArguments>, ToolError> {
        if !self.has_list_contract(name)? {
            return Ok(None);
        }
        // Serde also accepts positional arrays for structs. Require an object.
        if raw.len() > 1024 || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: Input = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        ListArguments::new(input.page_size, input.cursor).map(Some)
    }

    pub fn decode_mail_get(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<UntrustedKey>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "mail_get" {
            return Ok(None);
        }
        if raw.len() > 4096 || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: MailGetInput = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let key = ResourceKind::Message.decode(&input.message_id)?;
        Ok(Some(key))
    }

    pub fn decode_calendar_get_event(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<UntrustedKey>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "calendar_get_event" {
            return Ok(None);
        }
        if raw.len() > 4096 || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: CalendarGetEventInput =
            serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let key = ResourceKind::Event.decode(&input.event_id)?;
        Ok(Some(key))
    }

    pub fn decode_calendar_search_events(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<CalendarSearchArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "calendar_search_events" {
            return Ok(None);
        }
        if raw.len() > 8192 || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: CalendarSearchInput =
            serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        validate_calendar_time(input.start, input.end, input.timezone.as_deref())?;
        let calendar = input
            .calendar_id
            .as_deref()
            .map(|id| ResourceKind::Calendar.decode(id))
            .transpose()?;
        Ok(Some(CalendarSearchArguments {
            start: input.start,
            end: input.end,
            calendar,
            timezone: input.timezone,
            page: ListArguments::new(input.page_size, input.cursor)?,
        }))
    }

    pub fn decode_calendar_free_busy(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<CalendarFreeBusyArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "calendar_free_busy" {
            return Ok(None);
        }
        if raw.len() > MAX_FREE_BUSY_BYTES || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: CalendarFreeBusyInput =
            serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        Ok(Some(validate_calendar_selection(
            input.start,
            input.end,
            input.timezone,
            input.calendar_ids,
        )?))
    }

    pub fn decode_calendar_find_slots(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<CalendarFindSlotsArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "calendar_find_slots" {
            return Ok(None);
        }
        if raw.len() > MAX_FREE_BUSY_BYTES || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: CalendarFindSlotsInput =
            serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let range = validate_calendar_selection(
            input.start,
            input.end,
            input.timezone,
            input.calendar_ids,
        )?;
        if !(1..=1440).contains(&input.duration_minutes)
            || !(1..=1440).contains(&input.interval_minutes)
            || !(0..=1440).contains(&input.buffer_before_minutes)
            || !(0..=1440).contains(&input.buffer_after_minutes)
            || !(1..=7).contains(&input.working_hours.len())
        {
            return Err(InvalidArguments);
        }
        let mut weekdays = 0i64;
        for hours in &input.working_hours {
            if !(1..=7).contains(&hours.weekday)
                || !(0..=1439).contains(&hours.start_minute)
                || !(1..=1440).contains(&hours.end_minute)
                || hours.end_minute <= hours.start_minute
            {
                return Err(InvalidArguments);
            }
            let bit = 1i64 << (hours.weekday - 1);
            if (weekdays & bit) != 0 {
                return Err(InvalidArguments);
            }
            weekdays |= bit;
        }
        Ok(Some(CalendarFindSlotsArguments {
            range,
            duration_minutes: input.duration_minutes,
            interval_minutes: input.interval_minutes,
            buffer_before_minutes: input.buffer_before_minutes,
            buffer_after_minutes: input.buffer_after_minutes,
            working_hours: input.working_hours,
        }))
    }

    pub fn decode_mail_search(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<MailSearchArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "mail_search" {
            return Ok(None);
        }
        if raw.len() > 8192 || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let input: MailSearchInput = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let folder = input
            .folder_id
            .as_deref()
            .map(|id| ResourceKind::Folder.decode(id))
            .transpose()?;
        for value in [&input.from, &input.to, &input.subject]
            .into_iter()
            .flatten()
        {
            validate_search_text(value)?;
        }
        let page = ListArguments::new(input.page_size, input.cursor)?;
        Ok(Some(MailSearchArguments {
            folder,
            from: input.from,
            to: input.to,
            subject: input.subject,
            unread: input.unread,
            include_preview: input.include_preview,
            page,
        }))
    }

    pub fn decode_mail_create_draft(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<DraftArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "mail_create_draft" {
            return Ok(None);
        }
        if raw.len() > MAX_DRAFT_BYTES || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let MailCreateDraftInput {
            identity_id,
            to,
            cc,
            bcc,
            subject,
            body,
        } = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let identity = identity_id
            .as_deref()
            .map(|id| ResourceKind::Identity.decode(id))
            .transpose()?;
        validate_draft_recipients(&to, &cc, &bcc)?;
        if !valid_draft_subject(&subject) || !valid_draft_body(&body) {
            return Err(InvalidArguments);
        }
        Ok(Some(DraftArguments {
            identity,
            to,
            cc,
            bcc,
            subject,
            body,
        }))
    }

    pub fn decode_mail_create_reply_draft(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<ReplyDraftArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "mail_create_reply_draft" {
            return Ok(None);
        }
        if raw.len() > MAX_DRAFT_BYTES || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let MailCreateReplyDraftInput {
            message_id,
            identity_id,
            reply_all,
            body,
        } = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let message = ResourceKind::Message.decode(&message_id)?;
        let identity = identity_id
            .as_deref()
            .map(|id| ResourceKind::Identity.decode(id))
            .transpose()?;
        if !valid_draft_body(&body) {
            return Err(InvalidArguments);
        }
        Ok(Some(ReplyDraftArguments {
            message,
            identity,
            reply_all,
            body,
        }))
    }

    pub fn decode_mail_create_forward_draft(
        self,
        name: &str,
        raw: &[u8],
    ) -> Result<Option<ForwardDraftArguments>, ToolError> {
        self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
        if name != "mail_create_forward_draft" {
            return Ok(None);
        }
        if raw.len() > MAX_DRAFT_BYTES || !raw.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidArguments);
        }
        let MailCreateForwardDraftInput {
            message_id,
            identity_id,
            to,
            cc,
            bcc,
            include_attachments,
            body,
        } = serde_json::from_slice(raw).map_err(|_| InvalidArguments)?;
        let message = ResourceKind::Message.decode(&message_id)?;
        let identity = identity_id
            .as_deref()
            .map(|id| ResourceKind::Identity.decode(id))
            .transpose()?;
        validate_draft_recipients(&to, &cc, &bcc)?;
        if !valid_draft_body(&body) {
            return Err(InvalidArguments);
        }
        Ok(Some(ForwardDraftArguments {
            message,
            identity,
            to,
            cc,
            bcc,
            include_attachments,
            body,
        }))
    }

    /// Validate message content and measure its compact JSON representation
    /// without allocating an unbounded serialized copy.
    pub fn mail_get_result<'a>(
        self,
        content: MailContent<'a>,
        outer_bytes: usize,
    ) -> Result<MailGetResult<'a>, ToolError> {
        self.lookup("mail_get").ok_or(ToolError::ToolUnavailable)?;
        ResourceKind::Message.decode(content.message_id)?;
        check_max_length(content.subject, MAX_SUBJECT)?;
        check_max_length(content.from, MAX_FROM)?;
        check_max_length(content.body, MAX_BODY)?;
        if content.attachments.len() > MAX_ATTACHMENTS {
            return Err(ToolError::LimitExceeded);
        }
        for attachment in content.attachments {
            check_max_length(attachment.filename, MAX_FILENAME)?;
            check_max_length(attachment.media_type, MAX_MEDIA_TYPE)?;
        }
        bounded_result(MailGetResult(content), outer_bytes)
    }

    /// Supply a single authorized occurrence after resolving timezone and policy.
    pub fn calendar_get_event_result<'a>(
        self,
        content: EventContent<'a>,
        outer_bytes: usize,
    ) -> Result<EventResult<'a>, ToolError> {
        self.lookup("calendar_get_event")
            .ok_or(ToolError::ToolUnavailable)?;
        ResourceKind::Event.decode(content.event_id)?;
        ResourceKind::Calendar.decode(content.calendar_id)?;
        check_max_length(content.summary, MAX_EVENT_TEXT)?;
        check_max_length(content.location, MAX_EVENT_TEXT)?;
        check_max_length(content.description, MAX_DESCRIPTION)?;
        validate_event_time(&content.time)?;
        bounded_result(EventResult(content), outer_bytes)
    }

    /// Validate and budget an authorized free/busy result.
    pub fn calendar_free_busy_result<'a>(
        self,
        args: &CalendarFreeBusyArguments,
        coverage: BusyCoverage<'a>,
        outer_bytes: usize,
    ) -> Result<CalendarFreeBusyResult<'a>, ToolError> {
        self.lookup("calendar_free_busy")
            .ok_or(ToolError::ToolUnavailable)?;
        validate_calendar_time(args.start, args.end, args.timezone.as_deref())?;
        let intervals = match coverage {
            BusyCoverage::Complete(intervals) => intervals,
            BusyCoverage::Incomplete => return Err(ToolError::ResourceUnavailable),
        };
        if intervals.len() > MAX_RESULTS {
            return Err(ToolError::LimitExceeded);
        }
        let mut previous_end = None;
        for interval in intervals {
            if interval.start >= interval.end
                || interval.start < args.start
                || interval.end > args.end
                || previous_end.is_some_and(|end| interval.start <= end)
            {
                return Err(InvalidArguments);
            }
            previous_end = Some(interval.end);
        }
        bounded_result(CalendarFreeBusyResult { busy: intervals }, outer_bytes)
    }

    /// Validate and budget authorized scheduling alternatives.
    /// The handler must first enforce working hours, start intervals and buffers.
    pub fn calendar_find_slots_result<'a>(
        self,
        args: &CalendarFindSlotsArguments,
        coverage: SlotCoverage<'a>,
        outer_bytes: usize,
    ) -> Result<CalendarFindSlotsResult<'a>, ToolError> {
        self.lookup("calendar_find_slots")
            .ok_or(ToolError::ToolUnavailable)?;
        validate_calendar_time(
            args.range.start,
            args.range.end,
            args.range.timezone.as_deref(),
        )?;
        if !(1..=1440).contains(&args.duration_minutes) {
            return Err(InvalidArguments);
        }
        let duration_seconds = args
            .duration_minutes
            .checked_mul(60)
            .ok_or(InvalidArguments)?;
        let slots = match coverage {
            SlotCoverage::Complete(slots) => slots,
            SlotCoverage::Incomplete => return Err(ToolError::ResourceUnavailable),
        };
        if slots.len() > MAX_RESULTS {
            return Err(ToolError::LimitExceeded);
        }
        let mut previous_start = None;
        for slot in slots {
            let elapsed = slot.end.checked_sub(slot.start).ok_or(InvalidArguments)?;
            if slot.start < args.range.start
                || slot.end > args.range.end
                || elapsed != duration_seconds
                || previous_start.is_some_and(|start| slot.start <= start)
            {
                return Err(InvalidArguments);
            }
            previous_start = Some(slot.start);
        }
        bounded_result(CalendarFindSlotsResult { slots }, outer_bytes)
    }
}

fn bounded_result<T: Serialize>(result: T, outer_bytes: usize) -> Result<T, ToolError> {
    let remaining = MAX_RESPONSE_BYTES
        .checked_sub(outer_bytes)
        .ok_or(ToolError::LimitExceeded)?;
    serde_json::to_writer(CappedWriter { remaining }, &result)
        .map_err(|_| ToolError::LimitExceeded)?;
    Ok(result)
}

fn validate_search_text(value: &str) -> Result<(), ToolError> {
    if value.is_empty()
        || value.chars().count() > MAX_SEARCH_TEXT
        || value.bytes().any(|b| b.is_ascii_control())
    {
        return Err(InvalidArguments);
    }
    Ok(())
}

fn valid_atext(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&byte)
}

fn valid_draft_address(address: &str) -> bool {
    if address.len() > MAX_BARE_ADDRESS || !address.is_ascii() {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    if !(1..=64).contains(&local.len()) || domain.is_empty() {
        return false;
    }
    if !local
        .split('.')
        .all(|segment| !segment.is_empty() && segment.bytes().all(valid_atext))
    {
        return false;
    }
    domain.split('.').all(|label| {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        let bytes = label.as_bytes();
        bytes.first().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.last().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    })
}

fn validate_draft_recipients(
    to: &[String],
    cc: &[String],
    bcc: &[String],
) -> Result<(), ToolError> {
    let recipients = to
        .len()
        .checked_add(cc.len())
        .and_then(|len| len.checked_add(bcc.len()))
        .ok_or(InvalidArguments)?;
    if to.is_empty() || recipients > MAX_DRAFT_RECIPIENTS {
        return Err(InvalidArguments);
    }
    if to
        .iter()
        .chain(cc)
        .chain(bcc)
        .any(|address| !valid_draft_address(address))
    {
        return Err(InvalidArguments);
    }
    Ok(())
}

fn valid_draft_subject(subject: &str) -> bool {
    subject.chars().count() <= MAX_SUBJECT
        && !subject
            .chars()
            .any(|c| c.is_control() || matches!(c as u32, 0x2028 | 0x2029))
}

fn valid_draft_body(body: &str) -> bool {
    body.chars().count() <= MAX_BODY && !body.as_bytes().contains(&0)
}

fn check_max_length(value: &str, max: usize) -> Result<(), ToolError> {
    if value.len() > max * 4 || value.chars().count() > max {
        return Err(ToolError::LimitExceeded);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct AttachmentMetadata<'a> {
    pub filename: &'a str,
    pub media_type: &'a str,
}

#[derive(Serialize)]
pub struct MailContent<'a> {
    pub message_id: &'a str,
    pub subject: &'a str,
    pub from: &'a str,
    pub body: &'a str,
    pub truncated: bool,
    pub attachments: &'a [AttachmentMetadata<'a>],
}

#[derive(Serialize)]
#[serde(transparent)]
pub struct MailGetResult<'a>(MailContent<'a>);

#[derive(Serialize)]
pub struct EventContent<'a> {
    pub event_id: &'a str,
    pub calendar_id: &'a str,
    pub summary: &'a str,
    pub location: &'a str,
    pub description: &'a str,
    pub time: EventTime<'a>,
    pub truncated: bool,
}

#[derive(Serialize)]
#[serde(transparent)]
pub struct EventResult<'a>(EventContent<'a>);

#[derive(Serialize)]
pub struct BusyInterval {
    pub start: i64,
    pub end: i64,
}

#[derive(Serialize)]
pub struct CalendarFreeBusyResult<'a> {
    busy: &'a [BusyInterval],
}

pub enum BusyCoverage<'a> {
    Complete(&'a [BusyInterval]),
    Incomplete,
}

#[derive(Serialize)]
pub struct SlotInterval {
    pub start: i64,
    pub end: i64,
}

#[derive(Serialize)]
pub struct CalendarFindSlotsResult<'a> {
    slots: &'a [SlotInterval],
}

pub enum SlotCoverage<'a> {
    Complete(&'a [SlotInterval]),
    Incomplete,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventTime<'a> {
    Timed { start: i64, end: i64 },
    AllDay { start: &'a str, end: &'a str },
}

fn validate_event_time(time: &EventTime<'_>) -> Result<(), ToolError> {
    let valid = match time {
        EventTime::Timed { start, end } => start <= end,
        EventTime::AllDay { start, end } => valid_date(start) && valid_date(end) && start < end,
    };
    if valid {
        Ok(())
    } else {
        Err(InvalidArguments)
    }
}

// Only compare dates lexically after checking the fixed-width Gregorian form.
fn valid_date(date: &str) -> bool {
    if date.len() != 10
        || !date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        date[..4].parse::<u16>(),
        date[5..7].parse::<u8>(),
        date[8..].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year > 0 && (1..=last).contains(&day)
}

struct CappedWriter {
    remaining: usize,
}

impl std::io::Write for CappedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.remaining = self
            .remaining
            .checked_sub(buf.len())
            .ok_or_else(|| std::io::Error::other("response limit exceeded"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize)]
pub struct ListItem<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

#[derive(Serialize)]
pub struct IdentityItem<'a> {
    pub id: &'a str,
    pub address: &'a str,
    pub is_default: bool,
}

#[derive(Serialize)]
pub struct MailSearchItem<'a> {
    pub message_id: &'a str,
    pub from: &'a str,
    pub subject: &'a str,
    pub unread: bool,
    pub received_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<&'a str>,
}

#[derive(Serialize)]
pub struct CalendarSearchItem<'a> {
    pub event_id: &'a str,
    pub calendar_id: &'a str,
    pub summary: &'a str,
    pub time: EventTime<'a>,
}

#[derive(Serialize)]
pub struct ListResult<'a, T = ListItem<'a>> {
    items: &'a [T],
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

impl Capabilities {
    /// Supply the verified offset, authorized candidates with one lookahead,
    /// and bytes reserved for the outer transport and MCP envelope.
    pub fn list_result<'a>(
        self,
        query: Query<'_>,
        cursors: &Cursors,
        offset: u32,
        size: PageSize,
        candidates: &'a [ListItem<'a>],
        outer_bytes: usize,
    ) -> Result<ListResult<'a>, ToolError> {
        use ToolError::LimitExceeded;
        let kind = self
            .list_kind(query.operation)?
            .ok_or(ToolError::ToolUnavailable)?;
        if kind == ResourceKind::Identity {
            return Err(ToolError::ToolUnavailable);
        }
        if candidates.len() > size.candidate_limit() {
            return Err(LimitExceeded);
        }
        for item in candidates {
            kind.decode(item.id)?;
            if item.name.len() > MAX_NAME * 4 || item.name.chars().count() > MAX_NAME {
                return Err(LimitExceeded);
            }
        }

        build_page(query, cursors, offset, size, candidates, outer_bytes)
    }

    /// Validate and page authorized mail-search candidates.
    pub fn mail_search_result<'a>(
        self,
        query: Query<'_>,
        cursors: &Cursors,
        offset: u32,
        args: &MailSearchArguments,
        candidates: &'a [MailSearchItem<'a>],
        outer_bytes: usize,
    ) -> Result<ListResult<'a, MailSearchItem<'a>>, ToolError> {
        use ToolError::{LimitExceeded, ToolUnavailable};
        self.lookup("mail_search").ok_or(ToolUnavailable)?;
        if query.operation != "mail_search" {
            return Err(ToolUnavailable);
        }
        if candidates.len() > args.page.page_size.candidate_limit() {
            return Err(LimitExceeded);
        }
        for item in candidates {
            ResourceKind::Message.decode(item.message_id)?;
            check_max_length(item.from, MAX_FROM)?;
            check_max_length(item.subject, MAX_SUBJECT)?;
            if let Some(preview) = item.preview {
                if !args.include_preview {
                    return Err(InvalidArguments);
                }
                check_max_length(preview, MAX_PREVIEW)?;
            }
        }
        build_page(
            query,
            cursors,
            offset,
            args.page.page_size,
            candidates,
            outer_bytes,
        )
    }

    /// Validate and page authorized calendar-search candidates.
    pub fn calendar_search_events_result<'a>(
        self,
        query: Query<'_>,
        cursors: &Cursors,
        offset: u32,
        args: &CalendarSearchArguments,
        candidates: &'a [CalendarSearchItem<'a>],
        outer_bytes: usize,
    ) -> Result<ListResult<'a, CalendarSearchItem<'a>>, ToolError> {
        use ToolError::{LimitExceeded, ToolUnavailable};
        self.lookup("calendar_search_events")
            .ok_or(ToolUnavailable)?;
        if query.operation != "calendar_search_events" {
            return Err(ToolUnavailable);
        }
        if candidates.len() > args.page.page_size.candidate_limit() {
            return Err(LimitExceeded);
        }
        for item in candidates {
            ResourceKind::Event.decode(item.event_id)?;
            let calendar = ResourceKind::Calendar.decode(item.calendar_id)?;
            if args
                .calendar
                .as_ref()
                .is_some_and(|expected| expected != &calendar)
            {
                return Err(InvalidArguments);
            }
            check_max_length(item.summary, MAX_EVENT_TEXT)?;
            validate_event_time(&item.time)?;
        }
        build_page(
            query,
            cursors,
            offset,
            args.page.page_size,
            candidates,
            outer_bytes,
        )
    }

    /// Only accept authorized configured identities in stable query order.
    pub fn identity_result<'a>(
        self,
        query: Query<'_>,
        cursors: &Cursors,
        offset: u32,
        size: PageSize,
        candidates: &'a [IdentityItem<'a>],
        outer_bytes: usize,
    ) -> Result<ListResult<'a, IdentityItem<'a>>, ToolError> {
        if self.list_kind(query.operation)? != Some(ResourceKind::Identity) {
            return Err(ToolError::ToolUnavailable);
        }
        if candidates.len() > size.candidate_limit() {
            return Err(ToolError::LimitExceeded);
        }
        for item in candidates {
            ResourceKind::Identity.decode(item.id)?;
            let address = item.address;
            if address.len() > MAX_ADDRESS * 4 || address.chars().count() > MAX_ADDRESS {
                return Err(ToolError::LimitExceeded);
            }
            if address.is_empty() || address.bytes().any(|b| b.is_ascii_control()) {
                return Err(InvalidArguments);
            }
        }
        build_page(query, cursors, offset, size, candidates, outer_bytes)
    }
}

fn build_page<'a, T: Serialize>(
    query: Query<'_>,
    cursors: &Cursors,
    offset: u32,
    size: PageSize,
    candidates: &'a [T],
    outer_bytes: usize,
) -> Result<ListResult<'a, T>, ToolError> {
    use ToolError::LimitExceeded;
    // Reserve a full continuation. A final page omits the cursor and
    // uses one more byte for false, so it always fits this reservation.
    let envelope = ListResult::<T> {
        items: &[],
        truncated: true,
        next_cursor: Some("0".repeat(CURSOR_LEN)),
    };
    let framing = Framing {
        envelope_bytes: outer_bytes
            .checked_add(
                serde_json::to_vec(&envelope)
                    .map_err(|_| LimitExceeded)?
                    .len(),
            )
            .ok_or(LimitExceeded)?,
        separator_bytes: 1,
    };
    let page = size.fit(candidates, framing, |item| {
        serde_json::to_vec(item).map_or(usize::MAX, |bytes| bytes.len())
    })?;
    let next_cursor = page
        .next_offset(offset)?
        .map(|next| cursors.issue(query, next))
        .transpose()?;
    Ok(ListResult {
        items: page.items,
        truncated: page.truncated,
        next_cursor,
    })
}
