//! In-memory POST exchange for the JSON subset of Streamable HTTP.
//! The fixture supplies parsed fields and a bounded, synchronous exchange.
use super::mcp_client::{Transport, MAX_RESPONSE_BYTES, PROTOCOL_VERSION};
use std::io;

pub struct Post<'a> {
    pub content_type: &'static str,
    pub accept: &'static str,
    pub protocol_version: Option<&'static str>,
    pub session_id: Option<&'a str>,
    pub body: &'a [u8],
}

pub struct Response {
    pub status: u16,
    pub content_type: Option<&'static str>,
    pub session_id: Option<String>,
    pub body: Vec<u8>,
}

pub struct HttpTransport<F> {
    exchange: F,
    initialized: bool,
    session_id: Option<String>,
    failed: bool,
}

impl<F: FnMut(Post<'_>) -> io::Result<Response>> HttpTransport<F> {
    pub fn new(exchange: F) -> Self {
        Self {
            exchange,
            initialized: false,
            session_id: None,
            failed: false,
        }
    }

    fn post(&mut self, body: &[u8], notification: bool) -> io::Result<Vec<u8>> {
        let invalid = || io::Error::other("invalid HTTP exchange");
        if self.failed || (notification && !self.initialized) {
            return Err(invalid());
        }
        // Only a valid response permits another POST, even after session expiry.
        self.failed = true;
        let response = (self.exchange)(Post {
            content_type: "application/json",
            accept: "application/json, text/event-stream",
            protocol_version: self.initialized.then_some(PROTOCOL_VERSION),
            session_id: self.session_id.as_deref(),
            body,
        })
        .map_err(|_| invalid())?;
        if notification {
            if response.status != 202 || !response.body.is_empty() {
                return Err(invalid());
            }
        } else if response.status != 200
            || !response
                .content_type
                .is_some_and(|s| s.eq_ignore_ascii_case("application/json"))
            || response.body.len() > MAX_RESPONSE_BYTES
        {
            return Err(invalid());
        }
        if let Some(id) = response.session_id {
            if id.is_empty() || id.len() > 256 || !id.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(invalid());
            }
            if !self.initialized {
                self.session_id = Some(id);
            } else if self.session_id.as_ref() != Some(&id) {
                return Err(invalid());
            }
        }
        self.initialized = true;
        self.failed = false;
        Ok(response.body)
    }
}

impl<F: FnMut(Post<'_>) -> io::Result<Response>> Transport for HttpTransport<F> {
    fn request(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.post(request, false)
    }

    fn notify(&mut self, notification: &[u8]) -> io::Result<()> {
        self.post(notification, true).map(drop)
    }
}
