//! Shared access gates for untrusted references and paged queries.
//!
//! Resolvers must verify protocol fields, account and resource binding,
//! freshness and identity against the current upstream. They return metadata
//! only and never fetch or return content before access is allowed.

use crate::{
    config::startup::ReadyConfig,
    mcp::{
        cursor::{Cursors, Query},
        error::ToolError::{self, ResourceUnavailable},
        ids::UntrustedKey,
    },
};

/// Upstream message metadata used to authorize a decoded message key.
pub struct Message<T> {
    pub resource: String,
    pub received_at: i64,
    pub value: T,
}

/// Upstream occurrence metadata used to authorize a decoded event key.
pub struct Occurrence<T> {
    pub resource: String,
    pub start: i64,
    pub end: i64,
    pub value: T,
}

impl ReadyConfig {
    /// Resolve a message key to metadata, then return its value only if the
    /// current policy still allows its canonical folder and receipt time.
    pub fn resolve_message<T>(
        &self,
        key: &UntrustedKey,
        now: i64,
        resolve: impl FnOnce(&UntrustedKey) -> Result<Option<Message<T>>, ToolError>,
    ) -> Result<T, ToolError> {
        if self.mail.is_none() {
            return Err(ResourceUnavailable);
        }
        let Some(message) = resolve(key)? else {
            return Err(ResourceUnavailable);
        };
        if self.allows_message(&message.resource, message.received_at, now) {
            Ok(message.value)
        } else {
            Err(ResourceUnavailable)
        }
    }

    /// Resolve an event key to occurrence metadata, then return its value only
    /// if the current policy still allows its canonical calendar and interval.
    pub fn resolve_occurrence<T>(
        &self,
        key: &UntrustedKey,
        now: i64,
        resolve: impl FnOnce(&UntrustedKey) -> Result<Option<Occurrence<T>>, ToolError>,
    ) -> Result<T, ToolError> {
        if self.calendar.is_none() {
            return Err(ResourceUnavailable);
        }
        let Some(occurrence) = resolve(key)? else {
            return Err(ResourceUnavailable);
        };
        if self.allows_occurrence(&occurrence.resource, occurrence.start, occurrence.end, now) {
            Ok(occurrence.value)
        } else {
            Err(ResourceUnavailable)
        }
    }

    /// Resolve the current folder from the full query on every page.
    pub fn folder_position(
        &self,
        cursors: &Cursors,
        query: Query<'_>,
        cursor: Option<&str>,
        resolve: impl FnOnce(Query<'_>) -> Result<Option<String>, ToolError>,
    ) -> Result<u32, ToolError> {
        cursors.position(query, cursor, |query| {
            if self.mail.is_none() {
                return Err(ResourceUnavailable);
            }
            if resolve(query)?.is_some_and(|folder| self.allows_folder(&folder)) {
                Ok(())
            } else {
                Err(ResourceUnavailable)
            }
        })
    }

    /// Resolve the current calendar from the full query on every page.
    pub fn calendar_position(
        &self,
        cursors: &Cursors,
        query: Query<'_>,
        cursor: Option<&str>,
        resolve: impl FnOnce(Query<'_>) -> Result<Option<String>, ToolError>,
    ) -> Result<u32, ToolError> {
        cursors.position(query, cursor, |query| {
            if self.calendar.is_none() {
                return Err(ResourceUnavailable);
            }
            if resolve(query)?.is_some_and(|calendar| self.allows_calendar(&calendar)) {
                Ok(())
            } else {
                Err(ResourceUnavailable)
            }
        })
    }
}
