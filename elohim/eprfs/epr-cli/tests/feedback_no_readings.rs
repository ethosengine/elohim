//! With the `feedback-readings` feature off, `epr feedback triage --readings` refuses in one plain
//! sentence and never falls through to the older triage output.
//!
//! No gate builds this crate's tests without default features, so this test runs only by hand:
//! `cargo test -p elohim-epr-cli --no-default-features --test feedback_no_readings`.
#![cfg(not(feature = "feedback-readings"))]

use std::process::Command;

const POLICY: &str = r#"{"id":"fixture@1","authority":"human:fixture","participant":"human:fixture",
"producers":["fixture"],"automaticCapture":true,"deliberateEvidence":true,"maxBytes":1000000,
"maxRecordBytes":65536,"response":"report","sharing":"separately-authorized"}"#;

#[test]
fn readings_is_refused_in_a_build_without_the_feature() {
    let dir = tempfile::tempdir().expect("fixture under TMPDIR");
    std::fs::create_dir(dir.path().join(".epr-meta")).expect("policy directory");
    std::fs::write(dir.path().join(".epr-meta/feedback-policy.json"), POLICY).expect("policy");
    for json in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args(["feedback", "triage", "--readings", "--root"])
            .arg(dir.path())
            .current_dir(dir.path())
            .env("EPR_SESSION_LAZY", "1");
        if json {
            command.arg("--json");
        }
        let output = command.output().expect("built epr");
        assert!(
            !output.status.success(),
            "a build without readings must refuse"
        );
        assert!(
            output.stdout.is_empty(),
            "no older triage output in its place"
        );
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(
            said.contains("built without the feedback-readings feature"),
            "{said}"
        );
    }
}
