use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fmt, io};

/// Test harness response cap, checked before parsing.
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// Synthetic MCP fixture constants.
pub const PROTOCOL_VERSION: &str = "2025-11-25";
pub const CLIENT_NAME: &str = "mailcal-mcp-test";
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const INITIALIZED_NOTIFICATION: &[u8] =
    br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

/// Fixed, payload-free errors from the test client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PingError {
    Transport,
    Exhausted,
    Encode,
    Oversized,
    InvalidResponse,
    IdMismatch,
    InvalidState,
    Unsupported,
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
            Self::InvalidState => "invalid session state",
            Self::Unsupported => "unsupported protocol version",
        })
    }
}

impl std::error::Error for PingError {}

struct Ids(Option<u64>);

impl Ids {
    fn with_first_id(first_id: u64) -> Self {
        assert!(first_id != 0, "request ids start at 1");
        Self(Some(first_id))
    }

    fn take(&mut self) -> Result<u64, PingError> {
        let id = self.0.ok_or(PingError::Exhausted)?;
        self.0 = id.checked_add(1);
        Ok(id)
    }
}

/// One synchronous client per connection or conversation.
///
/// The injected exchange closure sends one serialized request and returns one
/// unframed response body. The adapter owns bounded reads, deadlines and any
/// transport framing; this client only checks the response byte cap and
/// validates the JSON-RPC envelope. Ids start at 1 and are consumed on failure.
pub struct PingClient {
    ids: Ids,
}

impl PingClient {
    pub fn new() -> Self {
        Self::with_first_id(1)
    }

    /// Start at a nonzero id for exhaustion boundary tests.
    pub fn with_first_id(first_id: u64) -> Self {
        Self {
            ids: Ids::with_first_id(first_id),
        }
    }

    pub fn ping<F>(&mut self, mut exchange: F) -> Result<Map<String, Value>, PingError>
    where
        F: FnMut(&[u8]) -> io::Result<Vec<u8>>,
    {
        let id = self.ids.take()?;
        let request = serde_json::to_vec(&PingRequest {
            jsonrpc: "2.0",
            id,
            method: "ping",
        })
        .map_err(|_| PingError::Encode)?;
        let response = exchange(&request).map_err(|_| PingError::Transport)?;
        check_response(&response, id)
    }
}

/// Transport adapter owned by a [`Session`]. It owns framing, bounded reads,
/// deadlines and disconnect; both methods take or return raw unframed bytes.
pub trait Transport {
    fn request(&mut self, request: &[u8]) -> io::Result<Vec<u8>>;
    fn notify(&mut self, notification: &[u8]) -> io::Result<()>;
}

/// Synchronous MCP 2025-11-25 session over an owned transport adapter.
pub struct Session<T: Transport> {
    transport: T,
    client: PingClient,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Fresh,
    Ready,
    Closed,
}

impl<T: Transport> Session<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            client: PingClient::new(),
            state: State::Fresh,
        }
    }

    /// Validate `initialize`, send `notifications/initialized`, then become ready.
    /// Any handshake failure is terminal.
    pub fn initialize(&mut self) -> Result<(), PingError> {
        if self.state != State::Fresh {
            return Err(PingError::InvalidState);
        }
        self.state = State::Closed;
        self.handshake()?;
        self.state = State::Ready;
        Ok(())
    }

    fn handshake(&mut self) -> Result<(), PingError> {
        let id = self.client.ids.take()?;
        let request = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": CLIENT_NAME, "version": CLIENT_VERSION}
            }
        }))
        .map_err(|_| PingError::Encode)?;
        let response = self
            .transport
            .request(&request)
            .map_err(|_| PingError::Transport)?;
        let result = check_response(&response, id)?;
        validate_initialize(&result)?;
        self.transport
            .notify(INITIALIZED_NOTIFICATION)
            .map_err(|_| PingError::Transport)
    }

    pub fn ping(&mut self) -> Result<Map<String, Value>, PingError> {
        if self.state != State::Ready {
            return Err(PingError::InvalidState);
        }
        self.client.ping(|request| self.transport.request(request))
    }

    /// Close locally without sending an RPC.
    pub fn close(&mut self) {
        self.state = State::Closed;
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }
}

fn validate_initialize(result: &Map<String, Value>) -> Result<(), PingError> {
    match result.get("protocolVersion").and_then(Value::as_str) {
        Some(version) if version == PROTOCOL_VERSION => {}
        Some(_) => return Err(PingError::Unsupported),
        None => return Err(PingError::InvalidResponse),
    }
    let valid_server = result
        .get("serverInfo")
        .and_then(Value::as_object)
        .is_some_and(|info| {
            info.get("name").is_some_and(Value::is_string)
                && info.get("version").is_some_and(Value::is_string)
        });
    let valid_capabilities = result.get("capabilities").is_some_and(Value::is_object);
    if !valid_capabilities || !valid_server {
        return Err(PingError::InvalidResponse);
    }
    Ok(())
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

fn check_response(response: &[u8], id: u64) -> Result<Map<String, Value>, PingError> {
    if response.len() > MAX_RESPONSE_BYTES {
        return Err(PingError::Oversized);
    }
    parse_response(response, id)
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
