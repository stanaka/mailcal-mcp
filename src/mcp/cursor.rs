use super::error::ToolError::{self, InvalidArguments};
use super::limits::MAX_CURSOR_OFFSET;

// Keep both key and query out of Debug output.
pub struct Cursors([u8; 32]);

#[derive(Clone, Copy)]
pub struct Query<'a> {
    pub operation: &'a str,
    pub account: &'a str,
    pub resource: &'a str,
    pub filters: &'a str,
    pub ordering: &'a str,
}

impl<'a> Query<'a> {
    fn fields(self) -> Result<[&'a str; 5], ToolError> {
        let fields = [
            self.operation,
            self.account,
            self.resource,
            self.filters,
            self.ordering,
        ];
        if fields
            .iter()
            .any(|field| !(1..=8192).contains(&field.len()))
        {
            return Err(InvalidArguments);
        }
        Ok(fields)
    }
}

impl Cursors {
    /// Create once at startup. Abort startup if the OS cannot supply a key.
    pub fn new() -> Result<Self, getrandom::Error> {
        let mut key = Self([0; 32]);
        getrandom::fill(&mut key.0)?;
        Ok(key)
    }

    fn tag(&self, fields: [&str; 5], offset: u32) -> Result<blake3::Hash, ToolError> {
        if !(1..=MAX_CURSOR_OFFSET).contains(&offset) {
            return Err(InvalidArguments);
        }
        let mut mac = blake3::Hasher::new_keyed(&self.0);
        mac.update(b"mailcal.cursor.v1");
        mac.update(&offset.to_be_bytes());
        for field in fields {
            mac.update(&(field.len() as u32).to_be_bytes());
            mac.update(field.as_bytes());
        }
        Ok(mac.finalize())
    }

    pub fn issue(&self, query: Query<'_>, offset: u32) -> Result<String, ToolError> {
        let tag = self.tag(query.fields()?, offset)?;
        Ok(format!("v1.{offset:08x}.{tag}"))
    }

    /// Check current access even on page one. Also filter each result before counting.
    pub fn position(
        &self,
        query: Query<'_>,
        cursor: Option<&str>,
        authorize: impl FnOnce(Query<'_>) -> Result<(), ToolError>,
    ) -> Result<u32, ToolError> {
        let fields = query.fields()?;
        authorize(query)?;
        let Some(cursor) = cursor else {
            return Ok(0);
        };
        if cursor.len() != 76 {
            return Err(InvalidArguments);
        }
        let payload = cursor.strip_prefix("v1.").ok_or(InvalidArguments)?;
        let (digits, tag) = payload.split_once('.').ok_or(InvalidArguments)?;
        if digits.len() != 8
            || !digits
                .bytes()
                .chain(tag.bytes())
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(InvalidArguments);
        }
        let offset = u32::from_str_radix(digits, 16).map_err(|_| InvalidArguments)?;
        let supplied = blake3::Hash::from_hex(tag).map_err(|_| InvalidArguments)?;
        // Hash equality uses constant-time comparison.
        if supplied != self.tag(fields, offset)? {
            return Err(InvalidArguments);
        }
        Ok(offset)
    }
}
