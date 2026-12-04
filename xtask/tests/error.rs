//! The error chain is exposed through `std::error::Error::source`.

use std::{error::Error, io};

use xtask::XtaskError;

#[test]
fn spawn_error_exposes_io_cause() {
    let err = XtaskError::Spawn {
        args: "fmt".to_owned(),
        source: io::Error::from(io::ErrorKind::NotFound),
    };
    let cause = err.source().expect("spawn error must expose its io cause");
    assert_eq!(
        cause.to_string(),
        io::Error::from(io::ErrorKind::NotFound).to_string()
    );
}

#[test]
fn cargo_failure_has_no_cause() {
    let err = XtaskError::CargoFailed {
        args: "fmt".to_owned(),
    };
    assert!(
        err.source().is_none(),
        "a non-zero exit has no underlying cause"
    );
}

#[test]
fn io_error_exposes_io_cause() {
    let err = XtaskError::Io {
        path: "experiments".into(),
        source: io::Error::from(io::ErrorKind::NotADirectory),
    };
    let cause = err.source().expect("io error must expose its cause");
    assert_eq!(
        cause.to_string(),
        io::Error::from(io::ErrorKind::NotADirectory).to_string()
    );
}
