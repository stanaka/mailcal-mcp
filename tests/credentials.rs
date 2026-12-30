#[path = "../src/config/mod.rs"]
mod config;
#[allow(dead_code)]
#[path = "common/environment.rs"]
mod environment;
#[path = "../src/policy.rs"]
pub mod policy;
#[path = "common/redaction.rs"]
mod redaction;

use config::{load_credential, Credential, CredentialError};
use environment::Environment;
use redaction::{check_diagnostics, markers::*};
use std::{error::Error, fs, os::unix::fs::symlink, path::Path};

fn load(root: &Path) -> Result<Credential, CredentialError> {
    load_credential(root, &ACCOUNT.parse()?)
}

fn rejected(root: &Path, expected: CredentialError) {
    let err = load(root).unwrap_err();
    check_diagnostics(format!("{err} {err:?}").as_bytes()).unwrap();
    assert!(err.source().is_none());
    assert_eq!(err, expected);
}

#[test]
fn preserves_spaces_and_redacts_values() {
    let env = Environment::new().unwrap();
    let root = env.credentials().canonicalize().unwrap();
    for ending in ["", "\n", "\r\n"] {
        let value = format!(" {BEARER_TOKEN} ");
        fs::write(root.join(ACCOUNT), format!("{value}{ending}")).unwrap();
        let secret = load(&root).unwrap();
        check_diagnostics(format!("{secret:?}").as_bytes()).unwrap();
        assert!(secret.expose_secret() == value);
    }
}

#[test]
fn rejects_invalid_contents_and_bounds_raw_bytes() {
    let env = Environment::new().unwrap();
    let root = env.credentials().canonicalize().unwrap();
    let file = root.join(ACCOUNT);
    fs::write(&file, [b'x'; 4096]).unwrap();
    assert_eq!(load(&root).unwrap().expose_secret().len(), 4096);
    for bytes in [
        &b""[..],
        b"\n",
        b" \r\n",
        b"\xff",
        b"a\0b",
        b"a\rb",
        b"a\n\n",
        format!("{AUTHORIZATION}\n{BEARER_TOKEN}").as_bytes(),
        &[b'x'; 4097],
    ] {
        fs::write(&file, bytes).unwrap();
        rejected(&root, CredentialError::InvalidContents);
    }
}

#[test]
fn rejects_missing_nonregular_and_linked_files() {
    let env = Environment::new().unwrap();
    let root = env.credentials().canonicalize().unwrap();
    let file = root.join(ACCOUNT);
    let outside = root.parent().unwrap().join(ACCOUNT);
    fs::write(&outside, BEARER_TOKEN).unwrap();
    rejected(&root, CredentialError::Unavailable);
    fs::create_dir(&file).unwrap();
    rejected(&root, CredentialError::Unavailable);
    fs::remove_dir(&file).unwrap();
    rustix::fs::mkfifoat(rustix::fs::CWD, &file, rustix::fs::Mode::RUSR).unwrap();
    rejected(&root, CredentialError::Unavailable);
    fs::remove_file(&file).unwrap();
    fs::hard_link(&outside, &file).unwrap();
    rejected(&root, CredentialError::Unavailable);
    fs::remove_file(&file).unwrap();
    let inside = root.join("inside");
    fs::write(&inside, BEARER_TOKEN).unwrap();
    for target in [outside, inside] {
        symlink(target, &file).unwrap();
        rejected(&root, CredentialError::Unavailable);
        fs::remove_file(&file).unwrap();
    }
}

#[test]
fn rejects_symlinks_and_traversal_in_directory_path() {
    let env = Environment::new().unwrap();
    let root = env.credentials().canonicalize().unwrap();
    fs::write(root.join(ACCOUNT), BEARER_TOKEN).unwrap();
    let alias = root.join("alias");
    symlink(root.parent().unwrap(), &alias).unwrap();
    for path in [
        alias.join("credentials"),
        root.join("../credentials"),
        root.join("missing"),
    ] {
        rejected(&path, CredentialError::InvalidDirectory);
    }
    symlink(&root, root.join("link")).unwrap();
    rejected(&root.join("link/."), CredentialError::InvalidDirectory);
}
