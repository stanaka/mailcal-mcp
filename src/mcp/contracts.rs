use super::{
    error::ToolError::{self, InvalidArguments},
    limits::{PageSize, MAX_RESULTS},
    registry::Capabilities,
};
use serde::{Deserialize, Deserializer};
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

// Only omission selects the default. Explicit null must fail.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

const CURSOR_LEN: usize = 76;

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

    /// None denotes an enabled tool without a declared result contract.
    pub fn output_schema(self, name: &str) -> Result<Option<Value>, ToolError> {
        if !self.has_list_contract(name)? {
            return Ok(None);
        }
        let pattern = match name {
            "mail_list_folders" => r"^v1\.folder\.(?:[0-9a-f]{2}){1,1024}$",
            "calendar_list" => r"^v1\.calendar\.(?:[0-9a-f]{2}){1,1024}$",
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
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["id", "name"],
                        "properties": {
                            "id": {"type": "string", "pattern": pattern},
                            "name": {"type": "string", "maxLength": 4096}
                        }
                    }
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
}
