use elohim_epr_rea::{atom_cid, Magnitude};

use super::super::grant_end::GRANT_END_KIND;
use super::*;

/// What is changed, in words, and the change.
type TermsChange = (&'static str, fn(&mut Terms));

const ISSUER: &str = "did:key:issuer";
const LANDER: &str = "did:key:lander";
const ME: &str = "did:key:me";
const DEV: &str = "refs/heads/dev";

fn cid(label: &str) -> Cid {
    atom_cid(&label.to_string()).unwrap()
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().unwrap()
}

fn terms() -> Terms {
    Terms {
        steward: "human:fixture".into(),
        repository: cid("repository"),
        issuer: ISSUER.into(),
        lander: LANDER.into(),
        git_ref: DEV.into(),
        valid_from: at("2026-01-01T00:00:00Z"),
        valid_until: at("2026-01-02T00:00:00Z"),
    }
}

/// One landing event on `resource` with these slots after its tag and subject.
fn event(resource: Cid, slots: Vec<String>) -> (Cid, FlowRecord) {
    let mut classified_as = vec!["dev-landing:fixture".to_string(), String::new()];
    classified_as.extend(slots);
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
        occurred_at: "2026-01-01T00:00:00Z".into(),
        classified_as,
    });
    (record.cid().unwrap(), record)
}

fn kind(kind: &str) -> Vec<String> {
    vec![format!("reason:{kind}"), "measure:dev-landing@1".into()]
}

/// The event that states `terms` for the Commitment `grant`, folded from `via`.
fn stating(terms: &Terms, grant: Cid, via: Option<&str>) -> (Cid, FlowRecord) {
    let mut slots = kind(LANDING_GRANT_KIND);
    slots.extend(
        terms
            .env()
            .into_iter()
            .map(|(key, value)| format!("env:{key}={value}")),
    );
    slots.extend(via.map(|via| format!("via:{via}")));
    event(grant, slots)
}

fn of(terms: &Terms) -> Cid {
    terms.commitment().cid().unwrap()
}

/// What a device that is `me` reads of `grant` in `records` for the lander, on dev, in the window.
fn asked(records: &[(Cid, FlowRecord)], grant: Cid, me: &str) -> Result<Terms, NoGrant> {
    asked_at(records, grant, me, "2026-01-01T12:00:00Z")
}

fn asked_at(
    records: &[(Cid, FlowRecord)],
    grant: Cid,
    me: &str,
    now: &str,
) -> Result<Terms, NoGrant> {
    answered(records, grant, me, now).map_err(|(reason, _)| reason)
}

/// The same with the check that did not hold.
fn answered(
    records: &[(Cid, FlowRecord)],
    grant: Cid,
    me: &str,
    now: &str,
) -> Result<Terms, (NoGrant, String)> {
    read(
        records,
        &Asked {
            grant: &grant,
            lander: LANDER,
            git_ref: DEV,
            me,
            steward: "human:fixture",
            repository: &cid("repository"),
            now: at(now),
        },
    )
}

#[test]
fn a_grant_holds_on_its_issuer_and_on_a_device_that_folded_it_from_there() {
    let terms = terms();
    let grant = of(&terms);
    let folded = stating(&terms, grant, Some(ISSUER));
    assert_eq!(asked(&[folded], grant, ME), Ok(terms.clone()));
    let own = stating(&terms, grant, None);
    assert_eq!(asked(&[own], grant, ISSUER), Ok(terms));
    assert_eq!(asked(&[], grant, ME), Err(NoGrant::Absent));
}

#[test]
fn a_grant_that_its_issuer_did_not_record_does_not_hold() {
    let terms = terms();
    let grant = of(&terms);
    let own = stating(&terms, grant, None);
    let lander = stating(&terms, grant, Some(LANDER));
    let issuer = stating(&terms, grant, Some(ISSUER));
    assert_eq!(
        asked(std::slice::from_ref(&own), grant, ME),
        Err(NoGrant::NotVerified),
        "written here, naming another issuer"
    );
    assert_eq!(
        asked(std::slice::from_ref(&lander), grant, ME),
        Err(NoGrant::NotVerified),
        "stated by the device that would use it"
    );
    // A restatement beside the issuer's own record takes nothing from it, in either order.
    assert!(asked(&[lander.clone(), issuer.clone()], grant, ME).is_ok());
    assert!(asked(&[issuer, own, lander], grant, ME).is_ok());
    let mut twice = kind(LANDING_GRANT_KIND);
    twice.extend(terms.env().into_iter().map(|(k, v)| format!("env:{k}={v}")));
    twice.extend([format!("via:{ISSUER}"), format!("via:{LANDER}")]);
    assert_eq!(
        asked(&[event(grant, twice)], grant, ME),
        Err(NoGrant::NotVerified),
        "folded from two"
    );
}

/// The event is about a Commitment nobody here holds, so each term must be the one its CID was made of.
#[test]
fn an_event_that_changes_one_term_does_not_make_the_commitment_it_names() {
    let written = terms();
    let grant = of(&written);
    let changed: [TermsChange; 3] = [
        ("steward", |t| t.steward = "human:other".into()),
        // Later, because an earlier one would make a grant that lasts too long.
        ("start", |t| t.valid_from = at("2026-01-01T01:00:00Z")),
        ("end", |t| t.valid_until = at("2026-01-01T23:00:00Z")),
    ];
    for (name, change) in changed {
        let mut terms = written.clone();
        change(&mut terms);
        let stated = [stating(&terms, grant, Some(ISSUER))];
        assert_eq!(
            answered(&stated, grant, ME, "2026-01-01T12:00:00Z"),
            Err((
                NoGrant::NotVerified,
                "the stated terms make the Commitment the grant names".into()
            )),
            "{name}"
        );
    }
}

#[test]
fn a_true_grant_for_another_question_does_not_hold() {
    let changed: [TermsChange; 7] = [
        ("another lander", |t| t.lander = "did:key:third".into()),
        ("another ref", |t| t.git_ref = "refs/heads/main".into()),
        ("a pattern", |t| t.git_ref = "refs/heads/*".into()),
        ("another repository", |t| t.repository = cid("elsewhere")),
        ("another steward", |t| t.steward = "human:other".into()),
        ("over 24 hours", |t| {
            t.valid_until = t.valid_from + Duration::hours(24) + Duration::milliseconds(1);
        }),
        ("no time at all", |t| t.valid_until = t.valid_from),
    ];
    for (name, change) in changed {
        let mut terms = terms();
        change(&mut terms);
        let grant = of(&terms);
        assert_eq!(
            asked(&[stating(&terms, grant, Some(ISSUER))], grant, ME),
            Err(NoGrant::NotVerified),
            "{name}"
        );
    }
    let mut to_itself = terms();
    to_itself.issuer = LANDER.into();
    let grant = of(&to_itself);
    assert_eq!(
        asked(&[stating(&to_itself, grant, Some(LANDER))], grant, ME),
        Err(NoGrant::NotVerified),
        "its own issuer"
    );
}

#[test]
fn a_missing_or_doubled_term_refuses() {
    let terms = terms();
    let grant = of(&terms);
    let env: Vec<String> = terms
        .env()
        .into_iter()
        .map(|(key, value)| format!("env:{key}={value}"))
        .collect();
    for index in 0..env.len() {
        for doubled in [false, true] {
            let mut fields = env.clone();
            if doubled {
                fields.push(env[index].clone());
            } else {
                fields.remove(index);
            }
            let mut slots = kind(LANDING_GRANT_KIND);
            slots.extend(fields);
            slots.push(format!("via:{ISSUER}"));
            assert_eq!(
                asked(&[event(grant, slots)], grant, ME),
                Err(NoGrant::NotVerified),
                "{} doubled: {doubled}",
                env[index]
            );
        }
    }
}

#[test]
fn a_grant_holds_from_its_first_moment_until_just_before_its_last() {
    let terms = terms();
    let grant = of(&terms);
    let log = [stating(&terms, grant, Some(ISSUER))];
    for (now, held) in [
        ("2025-12-31T23:59:59.999Z", false),
        ("2026-01-01T00:00:00Z", true),
        ("2026-01-01T23:59:59.999Z", true),
        ("2026-01-02T00:00:00Z", false),
    ] {
        let want = if held {
            Ok(terms.clone())
        } else {
            Err(NoGrant::OutsideWindow)
        };
        assert_eq!(asked_at(&log, grant, ME, now), want, "{now}");
    }
}

/// An end counts from any device, by each name the grant has here, in any order, and however malformed.
#[test]
fn an_end_ends_the_grant_for_good() {
    let terms = terms();
    let grant = of(&terms);
    let folded = stating(&terms, grant, Some(ISSUER));
    // The name the event has on its issuer, before the fold here added `via:`.
    let issuance = stating(&terms, grant, None).0;
    assert_ne!(folded.0, issuance);
    for (name, on) in [
        ("the Commitment", grant),
        ("the issuance", issuance),
        ("the copy here", folded.0),
    ] {
        for via in [None, Some(LANDER), Some("did:key:stranger")] {
            let mut slots = kind(GRANT_END_KIND);
            slots.extend(via.map(|via| format!("via:{via}")));
            let end = event(on, slots);
            for log in [[folded.clone(), end.clone()], [end, folded.clone()]] {
                assert_eq!(
                    asked(&log, grant, ME),
                    Err(NoGrant::Ended),
                    "{name} {via:?}"
                );
            }
        }
    }
    let mut malformed = kind(GRANT_END_KIND);
    malformed.push("reason:unhalt".into());
    assert_eq!(
        asked(&[folded.clone(), event(grant, malformed)], grant, ME),
        Err(NoGrant::Ended)
    );
    // Nor does the shape of another kind of record hide it, though a grant in that shape is none.
    for shape in ["measure:station-record@1", "measure:feedback-claim@1"] {
        let mut slots = kind(GRANT_END_KIND);
        slots.push(shape.into());
        assert_eq!(
            asked(&[folded.clone(), event(grant, slots)], grant, ME),
            Err(NoGrant::Ended),
            "{shape}"
        );
    }
    // It is said also of a grant that would refuse for another cause.
    let end = event(grant, kind(GRANT_END_KIND));
    assert_eq!(
        asked_at(&[folded.clone(), end], grant, ME, "2027-01-01T00:00:00Z"),
        Err(NoGrant::Ended)
    );
    let other = event(cid("another grant"), kind(GRANT_END_KIND));
    assert!(asked(&[folded.clone(), other], grant, ME).is_ok());
    // No unhalt lifts an end, and a halt is another question.
    let halt = event(grant, kind("halt"));
    assert!(asked(&[folded, halt], grant, ME).is_ok());
}

#[test]
fn neither_kind_of_grant_is_read_as_the_other() {
    let terms = terms();
    let grant = of(&terms);
    let mut carry = kind("grant");
    carry.extend(terms.env().into_iter().map(|(k, v)| format!("env:{k}={v}")));
    carry.push(format!("via:{ISSUER}"));
    assert_eq!(
        asked(&[event(grant, carry)], grant, ME),
        Err(NoGrant::Absent)
    );
}

/// What `ISSUER` may record now for `lander` on `git_ref`.
fn made(lander: &str, git_ref: &str, lasts: Duration) -> FlowResult<Terms> {
    terms_from_now(
        "human:fixture",
        cid("repository"),
        ISSUER,
        lander,
        git_ref,
        lasts,
        at("2026-01-01T00:00:00Z"),
    )
}

/// The writer and the reader hold a grant to the same limit, and a branch has a shorter one than a
/// trial ref.
#[test]
fn a_grant_lasts_a_day_on_dev_and_31_days_on_a_trial_ref() {
    assert!(made(ISSUER, DEV, Duration::hours(6)).is_err());
    let trial = "refs/trial/one";
    for (git_ref, longest, said) in [
        (DEV, Duration::hours(24), "24 hours"),
        (trial, Duration::days(31), "31 days"),
    ] {
        for lasts in [
            Duration::days(-1),
            Duration::minutes(59),
            longest + Duration::milliseconds(1),
        ] {
            let why = made(LANDER, git_ref, lasts).unwrap_err().to_string();
            assert!(why.contains(git_ref) && why.contains(said), "{why}");
        }
        let written = made(LANDER, git_ref, longest).unwrap();
        let read_back = |terms: &Terms| {
            let grant = of(terms);
            read(
                &[stating(terms, grant, Some(ISSUER))],
                &Asked {
                    grant: &grant,
                    lander: LANDER,
                    git_ref,
                    me: ME,
                    steward: "human:fixture",
                    repository: &cid("repository"),
                    now: at("2026-01-01T12:00:00Z"),
                },
            )
        };
        assert_eq!(read_back(&written).unwrap(), written, "{git_ref}");
        // One from a writer that knew no such limit is refused whole, also inside its first hours.
        let mut longer = written;
        longer.valid_until += Duration::milliseconds(1);
        let (reason, check) = read_back(&longer).unwrap_err();
        assert_eq!(reason, NoGrant::NotVerified, "{git_ref}");
        assert!(check.contains(said), "{check}");
    }
}

/// No branch but `dev` may be granted today. One that may be some day starts with the short limit.
#[test]
fn every_branch_has_the_short_limit() {
    for branch in [DEV, "refs/heads/main", "refs/heads/feature/x"] {
        assert_eq!(longest(branch).0, Duration::hours(24), "{branch}");
    }
}

#[test]
fn a_grant_is_for_dev_or_one_trial_ref_and_never_for_the_other() {
    for name in [DEV, "refs/trial/one", "refs/trial/2026-01_a"] {
        assert!(landable_ref(name), "{name}");
    }
    for name in [
        "",
        "dev",
        "refs/heads/main",
        "refs/heads/Dev",
        "refs/heads/dev/x",
        "refs/trial/",
        "refs/trial/*",
        "refs/trial/-x",
        "refs/trial/a/b",
        "refs/trial/../heads/dev",
        "refs/trial/a.lock",
        "refs/trial/a b",
        "refs/trial/one\n",
    ] {
        assert!(!landable_ref(name), "{name:?}");
    }
    let mut trial = terms();
    trial.git_ref = "refs/trial/one".into();
    let grant = of(&trial);
    assert_eq!(
        asked(&[stating(&trial, grant, Some(ISSUER))], grant, ME),
        Err(NoGrant::NotVerified)
    );
}

/// Not even for the ref it names, so a record written around the command opens nothing else.
#[test]
fn a_grant_for_any_other_ref_does_not_hold_for_that_ref() {
    let mut main = terms();
    main.git_ref = "refs/heads/main".into();
    let grant = of(&main);
    let answer = read(
        &[stating(&main, grant, Some(ISSUER))],
        &Asked {
            grant: &grant,
            lander: LANDER,
            git_ref: "refs/heads/main",
            me: ME,
            steward: "human:fixture",
            repository: &cid("repository"),
            now: at("2026-01-01T12:00:00Z"),
        },
    );
    assert_eq!(answer.unwrap_err().0, NoGrant::NotVerified);
}
