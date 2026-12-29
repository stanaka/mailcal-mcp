#[path = "../src/mcp/mod.rs"]
pub mod mcp;
#[path = "common/redaction.rs"]
mod redaction;

use mcp::error::{RetryGuidance, ToolError};
use mcp::ids::ResourceKind::{self, *};

const KINDS: [(ResourceKind, &str); 5] = [
    (Folder, "v1.folder.000aff"),
    (Message, "v1.message.000aff"),
    (Identity, "v1.identity.000aff"),
    (Calendar, "v1.calendar.000aff"),
    (Event, "v1.event.000aff"),
];

#[test]
fn canonical_ids_only_round_trip_for_the_expected_kind() {
    let key = [0, 10, 255];
    for (kind, id) in KINDS {
        assert_eq!(kind.encode(&key).unwrap(), id);
        for (expected, _) in KINDS {
            if expected == kind {
                assert_eq!(expected.decode(id).unwrap().as_bytes(), key);
            } else {
                assert_eq!(expected.decode(id), Err(ToolError::InvalidArguments));
            }
        }
    }
}

#[test]
fn both_directions_enforce_key_size_in_bytes() {
    let max: Vec<u8> = (0..=255).cycle().take(1024).collect();
    for (kind, _) in KINDS {
        for key in [&max[..1], &max[..]] {
            let id = kind.encode(key).unwrap();
            assert_eq!(kind.decode(&id).unwrap().as_bytes(), key);
        }
        let id = kind.encode(&max).unwrap();
        assert_eq!(kind.decode(&(id + "00")), Err(ToolError::InvalidArguments));
        assert_eq!(kind.encode(&[]), Err(ToolError::InvalidArguments));
        assert_eq!(kind.encode(&[0; 1025]), Err(ToolError::InvalidArguments));
    }
}

#[test]
fn malformed_and_unsupported_ids_fail_without_normalization() {
    for id in [
        "",
        "00",
        "v2.event.00",
        "v01.event.00",
        "V1.event.00",
        "v1.unknown.00",
        "v1.Event.00",
        "v1.event",
        "v1.event.",
        "v1.event.0",
        "v1.event.Af",
        "v1.event.0g",
        "v1.event.é",
        "v1.event.00.0",
        "v1.event.00\r\n",
        " v1.event.00",
        "v1.event.00  ",
        "v1.event.0\0",
        "v1.event.+1",
    ] {
        assert_eq!(Event.decode(id), Err(ToolError::InvalidArguments));
    }
}

#[test]
fn diagnostics_omit_raw_and_encoded_keys() {
    for &(_, marker) in redaction::markers::ALL {
        for (kind, _) in KINDS {
            let id = kind.encode(marker.as_bytes()).unwrap();
            let key = kind.decode(&id).unwrap();
            assert_eq!(format!("{key:?}"), "UntrustedKey([redacted])");
            let error = kind.decode(&format!("{id}{marker}")).unwrap_err();
            assert_eq!(error, ToolError::InvalidArguments);
            assert_eq!(error.retry(), RetryGuidance::DoNotRetry);
            let diagnostics = format!("{error:?} {error}");
            redaction::check_diagnostics(diagnostics.as_bytes()).unwrap();
            assert!(!diagnostics.contains(&id));
        }
    }
}
