// Keep values distinct so one match cannot mask a missing category.
pub const BEARER_TOKEN: &str = "synthetic-bearer-01";
pub const AUTHORIZATION: &str = "synthetic-header-02";
pub const ACCOUNT: &str = "synthetic-account-03";
pub const ADDRESS: &str = "synthetic-address-04@example.invalid";
pub const SUBJECT: &str = "synthetic-subject-05";
pub const BODY: &str = "synthetic-body-06";
pub const CALENDAR: &str = "synthetic-event-07";
pub const PROTOCOL_ERROR: &str = "synthetic-upstream-08";

pub const ALL: &[(&str, &str)] = &[
    ("bearer token", BEARER_TOKEN),
    ("authorization header", AUTHORIZATION),
    ("account name", ACCOUNT),
    ("address", ADDRESS),
    ("message subject", SUBJECT),
    ("message body", BODY),
    ("calendar details", CALENDAR),
    ("raw protocol error", PROTOCOL_ERROR),
];
