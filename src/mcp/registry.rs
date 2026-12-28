#[derive(Clone, Copy, Debug, Default)]
pub struct Capabilities {
    pub mail: bool,
    pub calendar: bool,
    pub draft_creation: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    NonIdempotentWrite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub access: Access,
}

#[derive(Clone, Copy)]
enum Requirement {
    Mail,
    Draft,
    Calendar,
}

use Requirement::{Calendar, Draft, Mail};

const TOOLS: &[(&str, Requirement)] = &[
    ("mail_list_folders", Mail),
    ("mail_search", Mail),
    ("mail_get", Mail),
    ("mail_list_identities", Mail),
    ("mail_create_draft", Draft),
    ("mail_create_reply_draft", Draft),
    ("mail_create_forward_draft", Draft),
    ("calendar_list", Calendar),
    ("calendar_search_events", Calendar),
    ("calendar_get_event", Calendar),
    ("calendar_free_busy", Calendar),
    ("calendar_find_slots", Calendar),
];

impl Capabilities {
    pub(super) fn has_list_contract(self, name: &str) -> Result<bool, super::error::ToolError> {
        let tool = self
            .lookup(name)
            .ok_or(super::error::ToolError::ToolUnavailable)?;
        Ok(matches!(
            tool.name,
            "mail_list_folders" | "mail_list_identities" | "calendar_list"
        ))
    }

    pub fn list(self) -> impl Iterator<Item = Tool> {
        TOOLS.iter().filter_map(move |&(name, requirement)| {
            let access = match requirement {
                Mail if self.mail => Access::ReadOnly,
                Draft if self.mail && self.draft_creation => Access::NonIdempotentWrite,
                Calendar if self.calendar => Access::ReadOnly,
                _ => return None,
            };
            Some(Tool { name, access })
        })
    }

    pub fn lookup(self, name: &str) -> Option<Tool> {
        self.list().find(|tool| tool.name == name)
    }
}
