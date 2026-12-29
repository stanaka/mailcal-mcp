use super::{
    cursor::{Cursors, Query},
    error::ToolError::{self, InvalidArguments},
    ids::{ResourceKind, UntrustedKey},
    limits::{Framing, PageSize, MAX_RESULTS},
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
                        "pattern": r"^v1\.message\.(?:[0-9a-f]{2}){1,1024}$"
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
