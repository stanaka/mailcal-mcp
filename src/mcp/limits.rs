use super::error::ToolError;

pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
pub const MAX_RESULTS: usize = 100;
const DEFAULT_RESULTS: usize = 25;
pub(super) const MAX_CURSOR_OFFSET: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSize(usize);

#[derive(Clone, Copy, Debug)]
pub struct Framing {
    /// Reserve the envelope, metadata and any continuation before adding items.
    pub envelope_bytes: usize,
    pub separator_bytes: usize,
}

#[must_use]
pub struct Page<'a, T> {
    pub items: &'a [T],
    pub truncated: bool,
    pub budgeted_bytes: usize,
}

impl<T> Page<'_, T> {
    /// Return the cursor offset for the next page, or `None` on the final page.
    ///
    /// Truncated pages advance by the number of items returned. Returns
    /// `ToolError::LimitExceeded` on zero progress, overflow, or if the next
    /// offset exceeds `MAX_CURSOR_OFFSET`.
    pub fn next_offset(&self, current: u32) -> Result<Option<u32>, ToolError> {
        if !self.truncated {
            return Ok(None);
        }
        let count = u32::try_from(self.items.len()).map_err(|_| ToolError::LimitExceeded)?;
        if count == 0 {
            return Err(ToolError::LimitExceeded);
        }
        let next = current.checked_add(count).ok_or(ToolError::LimitExceeded)?;
        if next > MAX_CURSOR_OFFSET {
            return Err(ToolError::LimitExceeded);
        }
        Ok(Some(next))
    }
}

impl PageSize {
    pub fn new(requested: Option<i64>) -> Result<Self, ToolError> {
        let Some(value) = requested else {
            return Ok(Self(DEFAULT_RESULTS));
        };
        match usize::try_from(value) {
            Ok(size @ 1..=MAX_RESULTS) => Ok(Self(size)),
            _ => Err(ToolError::InvalidArguments),
        }
    }

    /// Include one extra candidate to detect truncation at the count limit.
    pub fn candidate_limit(self) -> usize {
        self.0 + 1 // Validated at construction to be at most 100.
    }

    /// Supply authorized candidates with one lookahead item if more exist.
    /// Measure complete encoded items, including escaping and wrappers.
    pub fn fit<T>(
        self,
        candidates: &[T],
        framing: Framing,
        mut encoded_len: impl FnMut(&T) -> usize,
    ) -> Result<Page<'_, T>, ToolError> {
        let mut bytes = framing.envelope_bytes;
        if bytes > MAX_RESPONSE_BYTES {
            return Err(ToolError::LimitExceeded);
        }
        let mut count = 0;
        for item in candidates.iter().take(self.0) {
            let separator = if count == 0 {
                0
            } else {
                framing.separator_bytes
            };
            let next = bytes
                .checked_add(separator)
                .and_then(|n| n.checked_add(encoded_len(item)))
                .ok_or(ToolError::LimitExceeded)?;
            if next > MAX_RESPONSE_BYTES {
                if count == 0 {
                    return Err(ToolError::LimitExceeded);
                }
                break;
            }
            bytes = next;
            count += 1;
        }
        Ok(Page {
            items: &candidates[..count],
            truncated: count < candidates.len(),
            budgeted_bytes: bytes,
        })
    }
}
