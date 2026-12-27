use super::registry::Access;
use std::{fmt, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryGuidance {
    DoNotRetry,
    RetryLater,
    CheckDraftsFirst,
}

/// Only fixed classifications cross the tool boundary. Never retain a raw cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolError {
    InvalidArguments,
    ToolUnavailable,
    ResourceUnavailable,
    LimitExceeded,
    ReadTimeout,
    UpstreamFailure,
    DraftRejected,
    DraftStatusUnknown,
}

impl ToolError {
    /// For I/O during the operation itself. For drafts this means APPEND may
    /// have begun and no definitive response has been received.
    pub fn in_flight_io(access: Access, cause: &io::Error) -> Self {
        match access {
            Access::NonIdempotentWrite => Self::DraftStatusUnknown,
            Access::ReadOnly if cause.kind() == io::ErrorKind::TimedOut => Self::ReadTimeout,
            Access::ReadOnly => Self::UpstreamFailure,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidArguments => "invalid_arguments",
            Self::ToolUnavailable => "tool_unavailable",
            Self::ResourceUnavailable => "resource_unavailable",
            Self::LimitExceeded => "limit_exceeded",
            Self::ReadTimeout => "read_timeout",
            Self::UpstreamFailure => "upstream_failure",
            Self::DraftRejected => "draft_rejected",
            Self::DraftStatusUnknown => "draft_status_unknown",
        }
    }

    pub fn retry(self) -> RetryGuidance {
        match self {
            Self::ReadTimeout => RetryGuidance::RetryLater,
            Self::DraftStatusUnknown => RetryGuidance::CheckDraftsFirst,
            _ => RetryGuidance::DoNotRetry,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidArguments => "Check the tool arguments.",
            Self::ToolUnavailable => "Choose a tool from the current tool list.",
            Self::ResourceUnavailable => "Choose a resource from the accessible list.",
            Self::LimitExceeded => "Reduce the size or scope of the request.",
            Self::ReadTimeout => "The read timed out. Try again later.",
            Self::UpstreamFailure => "Check service status and account settings.",
            Self::DraftRejected => "Draft rejected. Check the draft and account settings.",
            Self::DraftStatusUnknown => {
                "The draft may have been saved. Check Drafts in your mail client before resubmitting."
            }
        }
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for ToolError {}
