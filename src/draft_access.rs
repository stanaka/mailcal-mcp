//! Shared authorization and side-effect gate for draft creation.
//!
//! `save_draft` derives the exact tool and current capabilities, budgets the
//! success response before any adapter work, resolves reply and forward
//! sources through the existing current-policy check, validates a trusted
//! destination name and calls `prepare` before a single `append`. Source
//! reads always require authorization, even for the destination folder. This layer owns no
//! protocol client, sender configuration or MIME composition.

use crate::{
    config::{services::valid_identifier, startup::ReadyConfig},
    mcp::{
        contracts::{
            DraftArguments, DraftOutcome, DraftResult, ForwardDraftArguments, ReplyDraftArguments,
        },
        error::ToolError::{self, ResourceUnavailable},
        ids::UntrustedKey,
        registry::Capabilities,
    },
    references::Message,
};

/// A decoded draft request borrowing the caller's argument struct.
pub enum DraftRequest<'a> {
    New(&'a DraftArguments),
    Reply(&'a ReplyDraftArguments),
    Forward(&'a ForwardDraftArguments),
}

impl DraftRequest<'_> {
    fn tool(&self) -> &'static str {
        match self {
            Self::New(_) => "mail_create_draft",
            Self::Reply(_) => "mail_create_reply_draft",
            Self::Forward(_) => "mail_create_forward_draft",
        }
    }

    fn source_key(&self) -> Option<&UntrustedKey> {
        match self {
            Self::New(_) => None,
            Self::Reply(args) => Some(&args.message),
            Self::Forward(args) => Some(&args.message),
        }
    }
}

/// A trusted, unambiguous draft destination resolved by the adapter.
pub enum Destination {
    Configured(String),
    SpecialUse(String),
}

impl Destination {
    fn into_name(self) -> String {
        match self {
            Self::Configured(name) | Self::SpecialUse(name) => name,
        }
    }
}

/// Trusted upstream draft operations for the shared authorization gate.
///
/// Implementations must use fresh data on every call. `message` must return
/// current metadata only, without content before authorization, and `None`
/// when the source is missing, stale, ambiguous or unavailable. `destination`
/// must return `None` for missing or ambiguous resolution and otherwise only
/// an unambiguous configured or special-use Drafts target. `prepare` must
/// enforce current sender authorization, validate headers and compose the
/// draft before any write. Use only the authorized source handle for reads.
/// `append` performs one APPEND with the draft flag. Report uncertain
/// completion as `DraftOutcome::Unknown` without retrying.
pub trait DraftAdapter {
    type Source;
    type Prepared;

    fn message(&mut self, key: &UntrustedKey) -> Result<Option<Message<Self::Source>>, ToolError>;

    fn destination(&mut self) -> Option<Destination>;

    fn prepare(
        &mut self,
        request: DraftRequest<'_>,
        source: Option<Self::Source>,
    ) -> Result<Self::Prepared, ToolError>;

    fn append(&mut self, destination: &str, prepared: Self::Prepared) -> DraftOutcome;
}

impl ReadyConfig {
    /// Authorize and perform one draft creation attempt. All checks
    /// including sender and header validation must pass before APPEND.
    pub fn save_draft(
        &self,
        request: DraftRequest<'_>,
        now: i64,
        outer_bytes: usize,
        adapter: &mut impl DraftAdapter,
    ) -> Result<DraftResult, ToolError> {
        let capabilities = Capabilities {
            mail: self.mail.is_some(),
            calendar: self.calendar.is_some(),
            draft_creation: self.draft_creation,
        };
        let prepared_result = capabilities.prepare_draft_result(request.tool(), outer_bytes)?;

        let source = match request.source_key() {
            Some(key) => Some(self.resolve_message(key, now, |key| adapter.message(key))?),
            None => None,
        };

        let destination = adapter.destination().ok_or(ResourceUnavailable)?;
        let destination = destination.into_name();
        if !valid_identifier(&destination) {
            return Err(ResourceUnavailable);
        }

        let prepared = adapter.prepare(request, source)?;
        let outcome = adapter.append(&destination, prepared);
        prepared_result.resolve(outcome)
    }
}
