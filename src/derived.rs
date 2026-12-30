//! Authorization-filtered counts and page candidates for fresh metadata slices.
//!
//! Supply complete, bounded, ordered metadata for the exact current query.
//! Propagate upstream errors before calling. Never fetch content before
//! authorization. Use the same request time for counts and page selection.

use crate::{
    config::startup::ReadyConfig,
    mcp::limits::PageSize,
    references::{Message, Occurrence},
};

impl ReadyConfig {
    fn allowed_messages<'s, 'a: 's, T>(
        &'s self,
        messages: &'a [Message<T>],
        now: i64,
    ) -> impl Iterator<Item = &'a T> + 's {
        messages
            .iter()
            .filter(move |m| self.allows_message(&m.resource, m.received_at, now))
            .map(|m| &m.value)
    }

    fn allowed_occurrences<'s, 'a: 's, T>(
        &'s self,
        occurrences: &'a [Occurrence<T>],
        now: i64,
    ) -> impl Iterator<Item = &'a T> + 's {
        occurrences
            .iter()
            .filter(move |o| self.allows_occurrence(&o.resource, o.start, o.end, now))
            .map(|o| &o.value)
    }

    /// Count messages currently allowed.
    pub fn message_count<T>(&self, messages: &[Message<T>], now: i64) -> usize {
        self.allowed_messages(messages, now).count()
    }

    /// Count occurrences currently allowed.
    pub fn occurrence_count<T>(&self, occurrences: &[Occurrence<T>], now: i64) -> usize {
        self.allowed_occurrences(occurrences, now).count()
    }

    /// Return allowed message values after the verified `offset`, with one
    /// authorized lookahead, for existing page builders.
    pub fn message_candidates<'a, T>(
        &self,
        messages: &'a [Message<T>],
        now: i64,
        offset: u32,
        size: PageSize,
    ) -> Vec<&'a T> {
        self.allowed_messages(messages, now)
            .skip(offset as usize)
            .take(size.candidate_limit())
            .collect()
    }

    /// Return allowed occurrence values after the verified `offset`, with one
    /// authorized lookahead, for existing page builders.
    pub fn occurrence_candidates<'a, T>(
        &self,
        occurrences: &'a [Occurrence<T>],
        now: i64,
        offset: u32,
        size: PageSize,
    ) -> Vec<&'a T> {
        self.allowed_occurrences(occurrences, now)
            .skip(offset as usize)
            .take(size.candidate_limit())
            .collect()
    }
}
