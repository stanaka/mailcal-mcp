#[path = "../fixtures/markers.rs"]
pub mod markers;

/// Return only the category, even when the capture contains invalid UTF-8.
pub fn check_diagnostics(capture: &[u8]) -> Result<(), &'static str> {
    check_result(capture, &[])
}

/// Allow only the expected private fields of a successful tool result.
pub fn check_result(capture: &[u8], allowed: &[&str]) -> Result<(), &'static str> {
    for &(category, marker) in markers::ALL {
        let permitted = matches!(
            marker,
            markers::ADDRESS | markers::SUBJECT | markers::BODY | markers::CALENDAR
        ) && allowed.contains(&marker);
        if !permitted
            && capture
                .windows(marker.len())
                .any(|w| w == marker.as_bytes())
        {
            return Err(category);
        }
    }
    Ok(())
}
