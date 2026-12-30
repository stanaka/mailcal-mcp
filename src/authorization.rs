//! Shared authorization over enabled services. Discovery checks cover canonical
//! identifiers only. Read checks intersect the current `ReadPolicy` and matching
//! `time_policy`. Mail uses the authoritative IMAP internal receipt time and
//! calendar uses each resolved individual occurrence. Apply the same checks to
//! stale references, reply/forward sources, and before filtering or aggregation.
//! Disabled services deny, drafts grant no bypass, and results are not cached.

use crate::config::startup::ReadyConfig;

impl ReadyConfig {
    /// Check a canonical folder identifier for discovery only.
    pub fn allows_folder(&self, folder: &str) -> bool {
        self.mail
            .as_ref()
            .is_some_and(|account| account.read_policy.allows(folder))
    }

    /// Check a canonical calendar collection identifier for discovery only.
    pub fn allows_calendar(&self, collection: &str) -> bool {
        self.calendar
            .as_ref()
            .is_some_and(|account| account.read_policy.allows(collection))
    }

    /// Check a canonical folder and authoritative IMAP internal receipt time.
    pub fn allows_message(&self, folder: &str, received_at: i64, now: i64) -> bool {
        self.mail.as_ref().is_some_and(|account| {
            account.read_policy.allows(folder)
                && account.time_policy.allows_receipt(now, received_at)
        })
    }

    /// Check a canonical collection and resolved individual occurrence.
    pub fn allows_occurrence(&self, collection: &str, start: i64, end: i64, now: i64) -> bool {
        self.calendar.as_ref().is_some_and(|account| {
            account.read_policy.allows(collection)
                && account.time_policy.allows_occurrence(now, start, end)
        })
    }
}
