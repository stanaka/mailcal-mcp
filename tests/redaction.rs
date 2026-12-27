#[path = "common/redaction.rs"]
mod redaction;

use redaction::{check_diagnostics, check_result, markers::*};

#[test]
fn authorized_subject_is_still_a_leak_in_diagnostics() {
    let result = format!(r#"{{"subject":"{SUBJECT}"}}"#);
    check_result(result.as_bytes(), &[SUBJECT]).unwrap();
    check_diagnostics(b"mail_get succeeded\n").unwrap();

    let leaked = format!("mail_get returned {result}\n");
    // Use a boolean assertion so even a broken checker cannot print its payload.
    assert!(matches!(
        check_diagnostics(leaked.as_bytes()),
        Err("message subject")
    ));
}

#[test]
fn detects_each_marker_in_binary_diagnostics() {
    for &(category, marker) in ALL {
        let capture = [b"\xff".as_slice(), marker.as_bytes(), b"\0"].concat();
        assert!(check_diagnostics(&capture) == Err(category));
    }
}

#[test]
fn success_permissions_are_narrow() {
    for marker in [ADDRESS, SUBJECT, BODY, CALENDAR] {
        check_result(marker.as_bytes(), &[marker]).unwrap();
        assert!(check_result(marker.as_bytes(), &[]).is_err());
    }
    for marker in [BEARER_TOKEN, AUTHORIZATION, ACCOUNT, PROTOCOL_ERROR] {
        assert!(check_result(marker.as_bytes(), &[marker]).is_err());
    }
    let extra = format!("{SUBJECT} {BODY}");
    assert!(matches!(
        check_result(extra.as_bytes(), &[SUBJECT]),
        Err("message body")
    ));
}

#[test]
fn parallel_checks_do_not_share_permissions() {
    std::thread::scope(|scope| {
        for marker in [ADDRESS, SUBJECT, BODY, CALENDAR] {
            scope.spawn(move || {
                check_result(marker.as_bytes(), &[marker]).unwrap();
                assert!(check_diagnostics(marker.as_bytes()).is_err());
            });
        }
    });
}

#[test]
fn markers_are_nonempty_and_never_contain_another_marker() {
    for (i, &(_, marker)) in ALL.iter().enumerate() {
        assert!(!marker.is_empty());
        for (j, &(_, other)) in ALL.iter().enumerate() {
            assert!(i == j || !marker.contains(other));
        }
    }
}

#[test]
fn invalid_allowances_fail_even_without_output() {
    for invalid in [
        BEARER_TOKEN,
        AUTHORIZATION,
        ACCOUNT,
        PROTOCOL_ERROR,
        "",
        "unknown",
    ] {
        assert!(matches!(
            check_result(b"", &[SUBJECT, invalid]),
            Err("invalid allowance")
        ));
    }
}
