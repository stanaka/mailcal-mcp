use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fmt, io};

/// Test harness response cap, checked before parsing.
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// Fixed, payload-free errors from the test client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PingError {
    Transport,
    Exhausted,
    Encode,
    Oversized,
    InvalidResponse,
    IdMismatch,
}

impl fmt::Display for PingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Transport => "transport failed",
            Self::Exhausted => "request id exhausted",
            Self::Encode => "request encoding failed",
            Self::Oversized => "response limit exceeded",
            Self::InvalidResponse => "invalid response envelope",
            Self::IdMismatch => "response id mismatch",
        })
    }
}

impl std::error::Error for PingError {}

/// One synchronous client per connection or conversation.
///
/// The injected exchange closure sends one serialized request and returns one
/// unframed response body. The adapter owns bounded reads, deadlines and any
/// transport framing; this client only checks the response byte cap and
/// validates the JSON-RPC envelope. Ids start at 1 and are consumed on failure.
pub struct PingClient {
    next_id: Option<u64>,
}

impl PingClient {
    pub fn new() -> Self {
        Self::with_first_id(1)
    }

    /// Start at a nonzero id for exhaustion boundary tests.
    pub fn with_first_id(first_id: u64) -> Self {
        assert!(first_id != 0, "request ids start at 1");
        Self {
            next_id: Some(first_id),
        }
    }

    pub fn ping<F>(&mut self, mut exchange: F) -> Result<Map<String, Value>, PingError>
    where
        F: FnMut(&[u8]) -> io::Result<Vec<u8>>,
    {
        let id = self.next_id.ok_or(PingError::Exhausted)?;
        self.next_id = id.checked_add(1);
        let request = serde_json::to_vec(&PingRequest {
            jsonrpc: "2.0",
            id,
            method: "ping",
        })
        .map_err(|_| PingError::Encode)?;
        let response = exchange(&request).map_err(|_| PingError::Transport)?;
        if response.len() > MAX_RESPONSE_BYTES {
            return Err(PingError::Oversized);
        }
        parse_response(&response, id)
    }
}

#[derive(Serialize)]
struct PingRequest<'a> {
    jsonrpc: &'a str,
    id: u64,
    method: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PingResponse {
    jsonrpc: String,
    id: Value,
    result: Map<String, Value>,
}

fn parse_response(bytes: &[u8], id: u64) -> Result<Map<String, Value>, PingError> {
    // Serde also accepts positional arrays for structs. Require a JSON object.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(PingError::InvalidResponse);
    }
    let response: PingResponse =
        serde_json::from_slice(bytes).map_err(|_| PingError::InvalidResponse)?;
    if response.jsonrpc != "2.0" {
        return Err(PingError::InvalidResponse);
    }
    if response.id.as_u64() != Some(id) {
        return Err(PingError::IdMismatch);
    }
    Ok(response.result)
}
