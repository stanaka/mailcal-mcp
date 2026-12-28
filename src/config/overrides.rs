use super::services::ConfigError::{self, InvalidFields, InvalidOverride};
use toml::{Table, Value};

pub(super) fn apply(table: &mut Table, entries: &[(&str, &str)]) -> Result<(), ConfigError> {
    if entries.len() > 6 {
        return Err(InvalidOverride);
    }
    for (index, &(name, raw)) in entries.iter().enumerate() {
        if entries[..index].iter().any(|&(seen, _)| seen == name) {
            return Err(InvalidOverride);
        }
        let (service, field) = match name {
            "MAILCAL_MAIL_USERNAME" => (Some("mail"), "username"),
            "MAILCAL_MAIL_CREDENTIAL" => (Some("mail"), "credential"),
            "MAILCAL_CALENDAR_USERNAME" => (Some("calendar"), "username"),
            "MAILCAL_CALENDAR_CREDENTIAL" => (Some("calendar"), "credential"),
            "MAILCAL_HTTP_BEARER_CREDENTIAL" => (None, "http_bearer_credential"),
            "MAILCAL_DRAFT_CREATION" => (None, "draft_creation"),
            _ => return Err(InvalidOverride),
        };
        let target = match service {
            Some(key) => table
                .entry(key)
                .or_insert_with(|| Value::Table(Table::new()))
                .as_table_mut()
                .ok_or(InvalidFields)?,
            None => &mut *table,
        };
        let value = if field == "draft_creation" {
            Value::Boolean(raw.parse().map_err(|_| InvalidOverride)?)
        } else {
            if raw.len() > 1024 {
                return Err(ConfigError::TooLarge);
            }
            Value::String(raw.to_owned())
        };
        if target.get(field).is_some_and(|old| !old.same_type(&value)) {
            return Err(InvalidFields);
        }
        target.insert(field.into(), value);
    }
    Ok(())
}
