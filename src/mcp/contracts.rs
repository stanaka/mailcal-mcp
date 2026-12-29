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

// Only omission selects the default. Explicit null must fail.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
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
const MESSAGE_PATTERN: &str = r"^v1\.message\.(?:[0-9a-f]{2}){1,1024}$";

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

impl Capabilities {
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
        Ok(self.has_list_contract(name)?.then(|| {
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "page_size": {"type": "integer", "minimum": 1, "maximum": MAX_RESULTS},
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
        if name == "mail_get" {
            self.lookup(name).ok_or(ToolError::ToolUnavailable)?;
            return Ok(Some(mail_get_schema()));
        }
        let item = match self.list_kind(name)? {
            Some(ResourceKind::Folder) => named_item(r"^v1\.folder\.(?:[0-9a-f]{2}){1,1024}$"),
            Some(ResourceKind::Calendar) => named_item(r"^v1\.calendar\.(?:[0-9a-f]{2}){1,1024}$"),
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
        if input.cursor.as_deref().is_some_and(|s| !valid_shape(s)) {
            return Err(InvalidArguments);
        }
        Ok(Some(ListArguments {
            page_size: PageSize::new(input.page_size)?,
            cursor: input.cursor,
        }))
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
        let limit = MAX_RESPONSE_BYTES
            .checked_sub(outer_bytes)
            .ok_or(ToolError::LimitExceeded)?;
        let result = MailGetResult(content);
        let mut writer = CappedWriter { remaining: limit };
        serde_json::to_writer(&mut writer, &result).map_err(|_| ToolError::LimitExceeded)?;
        Ok(result)
    }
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
