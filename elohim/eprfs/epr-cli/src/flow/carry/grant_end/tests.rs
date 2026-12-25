use elohim_epr_rea::{atom_cid, AgentRef, Magnitude, ReaVerb};

use super::*;

const SIBLING: &str = "did:key:sibling";

fn cid(label: &str) -> Cid {
    atom_cid(&label.to_string()).unwrap()
}

fn grant() -> Cid {
    cid("grant")
}

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

/// A record of `kind` on `resource`, stating `times` in `env:at`, folded from `via`.
fn record(kind: &str, resource: Cid, times: &[&str], via: Option<&str>) -> (Cid, FlowRecord) {
    let mut classified_as = vec!["dev-landing:fixture".to_string(), String::new()];
    classified_as.extend([format!("reason:{kind}"), "measure:dev-landing@1".into()]);
    classified_as.extend(times.iter().map(|time| format!("env:at={time}")));
    classified_as.extend(via.map(|via| format!("via:{via}")));
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:fixture".into()),
        receiver: AgentRef("repo:fixture".into()),
        resource,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".into(),
        },
        process: None,
        in_scope_of: cid("repository"),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        // Not when it was written, so nothing may read it.
        occurred_at: "1999-01-01T00:00:00Z".into(),
        classified_as,
    });
    (record.cid().unwrap(), record)
}

fn end(times: &[&str], via: Option<&str>) -> (Cid, FlowRecord) {
    record(GRANT_END_KIND, grant(), times, via)
}

/// Something else this device wrote itself.
fn own(time: &str) -> (Cid, FlowRecord) {
    record("claim", cid("other"), &[time], None)
}

#[test]
fn the_earliest_end_from_any_device_counts() {
    assert_eq!(ended_at(&[own("100"), own("900")], &grant()), None);
    let log = [
        end(&["300.000"], None),
        end(&["200.500"], Some(SIBLING)),
        own("400"),
    ];
    let earliest = at(200) + chrono::TimeDelta::milliseconds(500);
    assert_eq!(ended_at(&log, &grant()), Some(earliest));
    assert_eq!(ended_at(&log, &cid("another grant")), None);
}

#[test]
fn an_end_counts_by_every_name_the_grant_has_here() {
    let folded = record(GRANT_KIND, grant(), &[], Some(SIBLING));
    let written = record(GRANT_KIND, grant(), &[], None).0;
    for name in [folded.0, written] {
        let log = [record(GRANT_END_KIND, name, &["200"], None), folded.clone()];
        assert_eq!(ended_at(&log, &grant()), Some(at(200)));
    }
    // What is only about the grant is no name of it.
    let claim = record("carry", grant(), &[], Some(SIBLING));
    let log = [
        record(GRANT_END_KIND, claim.0, &["200"], None),
        claim.clone(),
    ];
    assert_eq!(ended_at(&log, &grant()), None);
}

#[test]
fn an_end_that_states_no_one_time_counts_from_the_start() {
    for times in [&[][..], &["soon"], &["200", "300"]] {
        assert_eq!(
            ended_at(&[end(times, Some(SIBLING)), own("400")], &grant()),
            Some(DateTime::<Utc>::MIN_UTC),
            "{times:?}"
        );
    }
}

/// The sibling's clock says 9000 when this device's says about 210.
#[test]
fn an_end_stated_ahead_of_this_clock_counts_from_when_it_was_here() {
    let ahead = || end(&["9000"], Some(SIBLING));
    let siblings = || record("claim", cid("other"), &["150"], Some(SIBLING));
    let log = [own("200"), ahead(), siblings(), own("210"), own("220")];
    assert_eq!(ended_at(&log, &grant()), Some(at(210)));
    // A record that was not stamped when it was written says nothing of when the end came.
    let log = [own("200"), ahead(), own("50"), own("230")];
    assert_eq!(ended_at(&log, &grant()), Some(at(230)));
    // Nothing of this device's own is after it yet: it is here now, and not later.
    let far = (Utc::now().timestamp() + 86_400).to_string();
    let log = [own("200"), end(&[&far], Some(SIBLING))];
    assert!(ended_at(&log, &grant()).unwrap() <= Utc::now());
}

/// An own record can be stamped before the end and written after it.
#[test]
fn an_end_written_here_counts_from_its_own_time() {
    let log = [own("100"), end(&["200"], None), own("150")];
    assert_eq!(ended_at(&log, &grant()), Some(at(200)));
    // The clock was set back after it was written.
    let ahead = (Utc::now().timestamp() + 86_400).to_string();
    assert!(ended_at(&[end(&[&ahead], None)], &grant()).unwrap() <= Utc::now());
}
