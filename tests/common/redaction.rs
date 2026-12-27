#[path = "../fixtures/markers.rs"]
pub mod markers;

/// Return only static errors, even when the capture contains invalid UTF-8.
pub fn check_diagnostics(capture: &[u8]) -> Result<(), &'static str> {
    check_result(capture, &[])
}

/// Allow only the expected private fields of a successful tool result.
pub fn check_result(capture: &[u8], allowed: &[&str]) -> Result<(), &'static str> {
    for &marker in allowed {
        if !matches!(
            marker,
            markers::ADDRESS | markers::SUBJECT | markers::BODY | markers::CALENDAR
        ) || marker.is_empty()
        {
            return Err("invalid allowance");
        }
    }
    for &(category, marker) in markers::ALL {
        if !allowed.contains(&marker) && contains_marker(capture, marker)? {
            return Err(category);
        }
    }
    Ok(())
}

fn contains_marker(capture: &[u8], marker: &str) -> Result<bool, &'static str> {
    if marker.is_empty() {
        return Err("empty marker");
    }
    Ok(capture
        .windows(marker.len())
        .any(|w| w == marker.as_bytes()))
}

#[test]
fn empty_marker_fails_closed() {
    assert!(matches!(contains_marker(b"", ""), Err("empty marker")));
}
