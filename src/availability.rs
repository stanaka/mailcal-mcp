//! Shared authorization gate for calendar availability queries.
//!
//! The gate validates the complete requested range and calendar selection
//! before asking an `AvailabilitySource` to confirm complete coverage. The
//! source is trusted to return fresh, bounded, exact metadata from its
//! upstream and to enforce per-occurrence policy. Denials are reported only as
//! `ResourceUnavailable`. Nothing is logged or partially returned.

use crate::{
    config::{services::valid_identifier, startup::ReadyConfig},
    mcp::{
        contracts::{CalendarFindSlotsArguments, CalendarFreeBusyArguments},
        error::ToolError::{self, ResourceUnavailable},
        ids::UntrustedKey,
    },
};
use std::collections::BTreeSet;

const MAX_FREE_BUSY_CALENDARS: usize = 16;
const MAX_SEARCH_SECONDS: i64 = 366 * 86_400;
const MAX_BUFFER_MINUTES: i64 = 1_440;

/// Trusted upstream metadata for the shared availability gate.
///
/// Implementations must use fresh data for every call and must never infer
/// authorization or availability from untrusted input, stale ids or missing
/// data.
///
/// * `resolve_calendar` resolves one explicit key to its canonical collection
///   name, or `None` when it is missing, unknown, ambiguous or unavailable.
/// * `discover_calendars` returns the complete, bounded list of canonical
///   collection names, or `None` when discovery is unavailable, incomplete or
///   truncated. It must not return a partial list.
/// * `covers` confirms complete coverage for one canonical collection over the
///   exact half-open range. It returns `false` for unavailable or truncated
///   coverage and whenever any overlapping occurrence is excluded by policy,
///   including occurrences that only touch the requested buffers.
pub trait AvailabilitySource {
    fn resolve_calendar(&mut self, key: &UntrustedKey) -> Option<String>;

    fn discover_calendars(&mut self) -> Option<Vec<String>>;

    fn covers(&mut self, collection: &str, start: i64, end: i64) -> bool;
}

impl ReadyConfig {
    /// Authorize a decoded free/busy request and return its authorized
    /// canonical collection names only after every collection is covered.
    pub fn authorize_free_busy(
        &self,
        args: &CalendarFreeBusyArguments,
        now: i64,
        source: &mut impl AvailabilitySource,
    ) -> Result<Vec<String>, ToolError> {
        let Some(calendar) = self.calendar.as_ref() else {
            return Err(ResourceUnavailable);
        };
        if !valid_range(args.start, args.end)
            || !calendar
                .time_policy
                .allows_occurrence(now, args.start, args.end)
        {
            return Err(ResourceUnavailable);
        }
        let names = self.authorized_calendars(args.calendars.as_deref(), source)?;
        require_coverage(&names, args.start, args.end, source)?;
        Ok(names)
    }

    /// Authorize a decoded slot request, expanding coverage by its buffers,
    /// and return authorized canonical collection names only on full success.
    pub fn authorize_slots(
        &self,
        args: &CalendarFindSlotsArguments,
        now: i64,
        source: &mut impl AvailabilitySource,
    ) -> Result<Vec<String>, ToolError> {
        let Some(calendar) = self.calendar.as_ref() else {
            return Err(ResourceUnavailable);
        };
        let range = &args.range;
        if !valid_range(range.start, range.end) {
            return Err(ResourceUnavailable);
        }
        let before = buffer_seconds(args.buffer_before_minutes).ok_or(ResourceUnavailable)?;
        let after = buffer_seconds(args.buffer_after_minutes).ok_or(ResourceUnavailable)?;
        let start = range.start.checked_sub(before).ok_or(ResourceUnavailable)?;
        let end = range.end.checked_add(after).ok_or(ResourceUnavailable)?;
        if !calendar.time_policy.allows_occurrence(now, start, end) {
            return Err(ResourceUnavailable);
        }
        let names = self.authorized_calendars(range.calendars.as_deref(), source)?;
        require_coverage(&names, start, end, source)?;
        Ok(names)
    }

    fn authorized_calendars(
        &self,
        calendars: Option<&[UntrustedKey]>,
        source: &mut impl AvailabilitySource,
    ) -> Result<Vec<String>, ToolError> {
        let Some(calendars) = calendars else {
            let discovered = source.discover_calendars().ok_or(ResourceUnavailable)?;
            let mut seen = BTreeSet::new();
            for name in &discovered {
                if !valid_identifier(name) || !seen.insert(name) {
                    return Err(ResourceUnavailable);
                }
            }
            let names: Vec<String> = discovered
                .into_iter()
                .filter(|name| self.allows_calendar(name))
                .collect();
            return if names.is_empty() {
                Err(ResourceUnavailable)
            } else {
                Ok(names)
            };
        };
        if !(1..=MAX_FREE_BUSY_CALENDARS).contains(&calendars.len()) {
            return Err(ResourceUnavailable);
        }
        let mut names = Vec::with_capacity(calendars.len());
        for key in calendars {
            let name = source.resolve_calendar(key).ok_or(ResourceUnavailable)?;
            if !self.allows_calendar(&name) || names.contains(&name) {
                return Err(ResourceUnavailable);
            }
            names.push(name);
        }
        Ok(names)
    }
}

fn valid_range(start: i64, end: i64) -> bool {
    end.checked_sub(start)
        .is_some_and(|span| (1..=MAX_SEARCH_SECONDS).contains(&span))
}

fn buffer_seconds(minutes: i64) -> Option<i64> {
    if (0..=MAX_BUFFER_MINUTES).contains(&minutes) {
        minutes.checked_mul(60)
    } else {
        None
    }
}

fn require_coverage(
    names: &[String],
    start: i64,
    end: i64,
    source: &mut impl AvailabilitySource,
) -> Result<(), ToolError> {
    for name in names {
        if !source.covers(name, start, end) {
            return Err(ResourceUnavailable);
        }
    }
    Ok(())
}
