//! In-memory POST exchange for the JSON and text/event-stream subset of Streamable HTTP.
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
    expired: bool,
}

impl<F: FnMut(Post<'_>) -> io::Result<Response>> HttpTransport<F> {
    pub fn new(exchange: F) -> Self {
        Self {
            exchange,
            initialized: false,
            session_id: None,
            failed: false,
            expired: false,
        }
    }

    /// Whether a request carrying a session ID received HTTP 404.
    pub fn session_expired(&self) -> bool {
        self.expired
    }

    fn post(&mut self, body: &[u8], notification: bool) -> io::Result<Vec<u8>> {
        let invalid = || io::Error::other("invalid HTTP exchange");
        if self.failed || (notification && !self.initialized) {
            return Err(invalid());
        }
        // Only a valid response permits another POST, even after session expiry.
        self.failed = true;
        let had_session_id = self.session_id.is_some();
        let response = (self.exchange)(Post {
            content_type: "application/json",
            accept: "application/json, text/event-stream",
            protocol_version: self.initialized.then_some(PROTOCOL_VERSION),
            session_id: self.session_id.as_deref(),
            body,
        })
        .map_err(|_| invalid())?;
        let Response {
            status,
            content_type,
            session_id,
            body: raw_body,
        } = response;
        if status == 404 && had_session_id {
            self.session_id = None;
            self.expired = true;
            return Err(invalid());
        }
        let body = if notification {
            if status != 202 || !raw_body.is_empty() {
                return Err(invalid());
            }
            Vec::new()
        } else if status != 200 || raw_body.len() > MAX_RESPONSE_BYTES {
            return Err(invalid());
        } else if content_type.is_some_and(|s| s.eq_ignore_ascii_case("application/json")) {
            raw_body
        } else if content_type.is_some_and(|s| s.eq_ignore_ascii_case("text/event-stream")) {
            decode_event_stream(&raw_body).ok_or_else(invalid)?
        } else {
            return Err(invalid());
        };
        if let Some(id) = session_id {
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
        Ok(body)
    }
}

fn decode_event_stream(body: &[u8]) -> Option<Vec<u8>> {
    let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
    let text = std::str::from_utf8(body).ok()?;
    let mut response = None;
    let mut event = "";
    let mut data = String::new();
    let mut data_fields = 0usize;
    let mut rest = text;
    while !rest.is_empty() {
        let (line, next) = match rest.find(['\r', '\n']) {
            Some(i) => {
                let next =
                    if rest.as_bytes()[i] == b'\r' && rest.as_bytes().get(i + 1) == Some(&b'\n') {
                        i + 2
                    } else {
                        i + 1
                    };
                (&rest[..i], Some(&rest[next..]))
            }
            None => (rest, None),
        };
        if line.is_empty() {
            if data_fields > 0 {
                if !(event.is_empty() || event == "message") || response.is_some() {
                    return None;
                }
                if !data.is_empty() {
                    response = Some(data.as_bytes().to_vec());
                }
            }
            event = "";
            data.clear();
            data_fields = 0;
        } else if !line.starts_with(':') {
            let (field, value) = match line.find(':') {
                Some(i) => {
                    let value = &line[i + 1..];
                    (&line[..i], value.strip_prefix(' ').unwrap_or(value))
                }
                None => (line, ""),
            };
            match field {
                "event" => event = value,
                "data" => {
                    if data_fields > 0 {
                        data.push('\n');
                    }
                    data.push_str(value);
                    data_fields += 1;
                }
                _ => {}
            }
        }
        match next {
            Some(remainder) => rest = remainder,
            None => break,
        }
    }
    if data_fields > 0 || response.is_none() {
        return None;
    }
    response
}

impl<F: FnMut(Post<'_>) -> io::Result<Response>> Transport for HttpTransport<F> {
    fn request(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.post(request, false)
    }

    fn notify(&mut self, notification: &[u8]) -> io::Result<()> {
        self.post(notification, true).map(drop)
    }
}
