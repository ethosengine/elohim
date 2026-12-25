//! A steward's standing permission for one of their devices to land on one branch of this repository,
//! and the one reading of it.
//!
//! The device that records a permission is not the device that may use it: that is what shows a second
//! device's assent. It is a native `Commitment` beside one `landing-grant` event. A Commitment does not
//! cross, so the event states every term, and a reader builds the Commitment again from those terms and
//! compares its CID with the one the event is about. The event counts only as its issuer's own record:
//! folded from the issuer, or in the log of the issuer itself.
//!
//! A `grant-end` ends one for good. It may name the Commitment or the event that carried it, it counts
//! from any device and however malformed, because an end only narrows, and nothing lifts it.
//!
//! This is not a carry grant ([`super::grant`]), which lasts a day at most and never reaches `dev`.
//! Neither is ever read as the other.
//!
//! What a permission does not show: that a person typed it. It shows that another admitted device
//! recorded it.

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowEvent, FlowRecord, ReaVerb, ResourceSpec,
};
use eprfs_peer::{slots, LANDING_MEASURE, VIA_SLOT};

use super::admit::env_values;
use super::halt::original_cid;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::is_crossing_envelope;
use crate::flow::FlowResult;

/// The `dev-landing@1` kind that states a permission.
pub(crate) const LANDING_GRANT_KIND: &str = super::halt::LANDING_GRANT;
/// The kind that ends one ([`eprfs_peer::LANDING_STOP_KINDS`]).
const GRANT_END_KIND: &str = "grant-end";
const CLASS: &str = "landing-grant@1";

/// The branch this whole path is for.
pub(crate) const DEV_REF: &str = "refs/heads/dev";
pub(crate) const TRIAL_REFS: &str = "refs/trial/";

/// Whether a permission may name this ref: `dev`, or one plainly spelled name under `refs/trial/`,
/// which nothing builds or serves from. The spelling is narrower than Git's on purpose.
pub(crate) fn landable_ref(name: &str) -> bool {
    name == DEV_REF
        || name.strip_prefix(TRIAL_REFS).is_some_and(|name| {
            name.starts_with(|first: char| first.is_ascii_alphanumeric())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        })
}

/// The longest a permission for `git_ref` may last, and the same in words. Whoever records one and
/// whoever reads one ask here, so an older `epr` cannot hand out more: a longer one is refused whole and
/// not shortened. Only a trial ref, which nothing builds or serves from, may have the long limit.
fn longest(git_ref: &str) -> (Duration, &'static str) {
    if git_ref.starts_with(TRIAL_REFS) {
        (Duration::days(31), "31 days")
    } else {
        (Duration::hours(24), "24 hours")
    }
}

/// Everything a permission says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Terms {
    /// `human:<handle>`, for whom the issuer stands.
    pub steward: String,
    /// The repository's scope.
    pub repository: Cid,
    /// The device that recorded it.
    pub issuer: String,
    /// The device that may land.
    pub lander: String,
    /// The one full ref it may move.
    pub git_ref: String,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Terms {
    /// The Commitment these terms make: the same bytes on the device that writes it and on any that
    /// reads it back from the event.
    pub(crate) fn commitment(&self) -> FlowRecord {
        FlowRecord::Commitment(Commitment {
            action: ReaVerb::Use,
            provider: AgentRef(self.steward.clone()),
            receiver: AgentRef(self.lander.clone()),
            resource_spec: ResourceSpec {
                quantity: None,
                classified_as: vec![
                    CLASS.to_string(),
                    format!("issuer:{}", self.issuer),
                    format!("lander:{}", self.lander),
                    format!("ref:{}", self.git_ref),
                ],
            },
            in_scope_of: self.repository,
            valid_from: Some(stamp(self.valid_from)),
            valid_until: Some(stamp(self.valid_until)),
            state: CommitmentState::Active,
            satisfies: Vec::new(),
            bound: None,
        })
    }

    /// The `env:` fields of the event that carries them.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        [
            ("steward", self.steward.clone()),
            ("repository", self.repository.to_string()),
            ("issuer", self.issuer.clone()),
            ("lander", self.lander.clone()),
            ("ref", self.git_ref.clone()),
            ("valid_from", stamp(self.valid_from)),
            ("valid_until", stamp(self.valid_until)),
        ]
        .map(|(key, value)| (key.to_string(), value))
        .into()
    }

    /// The terms `event` states, each exactly once.
    fn of(event: &FlowEvent) -> Result<Self, String> {
        let one = |name: &str| match env_values(event, name).as_slice() {
            [value] => Ok((*value).to_string()),
            _ => Err(format!("the grant states {name} exactly once")),
        };
        let time = |name: &str| {
            DateTime::parse_from_rfc3339(&one(name)?)
                .map(|at| at.with_timezone(&Utc))
                .map_err(|_| format!("the grant's {name} is RFC3339"))
        };
        Ok(Self {
            steward: one("steward")?,
            repository: one("repository")?
                .parse()
                .map_err(|_| "the grant's repository is a content identifier".to_string())?,
            issuer: one("issuer")?,
            lander: one("lander")?,
            git_ref: one("ref")?,
            valid_from: time("valid_from")?,
            valid_until: time("valid_until")?,
        })
    }
}

/// Why a permission does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoGrant {
    /// No record here states it.
    Absent,
    /// It is stated, and not by its issuer, or not for this question.
    NotVerified,
    /// A `grant-end` names it.
    Ended,
    /// Now is before it starts, or at or after its end.
    OutsideWindow,
}

/// The landing a permission is asked about.
pub(crate) struct Asked<'a> {
    pub grant: &'a Cid,
    pub lander: &'a str,
    pub git_ref: &'a str,
    /// This device.
    pub me: &'a str,
    /// Whom this device stands for on its pinned roster.
    pub steward: &'a str,
    pub repository: &'a Cid,
    pub now: DateTime<Utc>,
}

/// The terms of the permission `asked` names, when it holds for that landing now. Whether issuer and
/// lander are admitted is the caller's question: it needs a roster, and this needs only records.
pub(crate) fn read(
    records: &[(Cid, FlowRecord)],
    asked: &Asked<'_>,
) -> Result<Terms, (NoGrant, String)> {
    let events = || {
        records.iter().filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => Some((cid, event)),
            _ => None,
        })
    };
    let stated: Vec<_> = events()
        .filter(|(_, event)| event.resource == *asked.grant && states_a_grant(event))
        .collect();
    // An end is looked for first and by every name the grant has here, so nothing else that is wrong
    // with the grant can hide that it was ended.
    let mut names = vec![*asked.grant];
    names.extend(stated.iter().map(|(cid, event)| original_cid(cid, event)));
    if events().any(|(_, event)| ends_a_grant(event) && names.contains(&event.resource)) {
        return Err((NoGrant::Ended, "a grant-end names the grant".into()));
    }
    if stated.is_empty() {
        return Err((
            NoGrant::Absent,
            "a landing-grant event here states the grant".into(),
        ));
    }
    let mut why = None;
    for (_, event) in stated {
        match issued(event, asked) {
            Ok(terms) => return in_window(terms, asked.now),
            Err(cause) => why = why.or(Some(cause)),
        }
    }
    Err((NoGrant::NotVerified, why.unwrap_or_default()))
}

/// The terms of one event, when it is its issuer's own record and covers the question.
fn issued(event: &FlowEvent, asked: &Asked<'_>) -> Result<Terms, String> {
    let terms = Terms::of(event)?;
    let holds = |held: bool, check: &str| held.then_some(()).ok_or_else(|| check.to_string());
    let from: Vec<&str> = values(event, VIA_SLOT);
    let recorded_by = match from.as_slice() {
        [] => Some(asked.me),
        [device] => Some(*device),
        _ => None,
    };
    holds(
        recorded_by == Some(terms.issuer.as_str()),
        "the grant's issuer itself recorded it",
    )?;
    holds(
        terms
            .commitment()
            .cid()
            .is_ok_and(|cid| cid == *asked.grant),
        "the stated terms make the Commitment the grant names",
    )?;
    holds(
        terms.issuer != terms.lander,
        "the grant's issuer is another device than its lander",
    )?;
    holds(
        terms.lander == asked.lander,
        "the grant is for the device that lands",
    )?;
    holds(
        landable_ref(&terms.git_ref) && terms.git_ref == asked.git_ref,
        "the grant is for the ref that moves",
    )?;
    holds(
        terms.repository == *asked.repository && event.in_scope_of == *asked.repository,
        "the grant is for this repository",
    )?;
    holds(
        terms.steward == asked.steward,
        "the grant is the steward's this device stands for",
    )?;
    let (most, said) = longest(&terms.git_ref);
    holds(
        terms.valid_from < terms.valid_until && terms.valid_until - terms.valid_from <= most,
        &format!(
            "a grant for {} lasts more than nothing and at most {said}",
            terms.git_ref
        ),
    )?;
    Ok(terms)
}

fn in_window(terms: Terms, now: DateTime<Utc>) -> Result<Terms, (NoGrant, String)> {
    if (terms.valid_from..terms.valid_until).contains(&now) {
        Ok(terms)
    } else {
        Err((
            NoGrant::OutsideWindow,
            format!(
                "it is {} now, and the grant holds from {} until {}",
                stamp(now),
                stamp(terms.valid_from),
                stamp(terms.valid_until)
            ),
        ))
    }
}

/// Every value of the slots of `event` that start with `prefix`.
fn values<'a>(event: &'a FlowEvent, prefix: &str) -> Vec<&'a str> {
    slots(event)
        .filter_map(|slot| slot.strip_prefix(prefix))
        .collect()
}

/// Exactly the measure and the kind, once each.
fn states_a_grant(event: &FlowEvent) -> bool {
    event.action == ReaVerb::Cite
        && !is_crossing_envelope(event)
        && values(event, MEASURE_SLOT_PREFIX) == [LANDING_MEASURE]
        && values(event, REASON_SLOT_PREFIX) == [LANDING_GRANT_KIND]
}

/// Whatever names the measure and the kind, as a halt is read.
fn ends_a_grant(event: &FlowEvent) -> bool {
    values(event, MEASURE_SLOT_PREFIX).contains(&LANDING_MEASURE)
        && values(event, REASON_SLOT_PREFIX).contains(&GRANT_END_KIND)
}

/// Terms for a permission recorded now by `issuer`, or why it may not record them.
pub(crate) fn terms_from_now(
    steward: &str,
    repository: Cid,
    issuer: &str,
    lander: &str,
    git_ref: &str,
    lasts: Duration,
    now: DateTime<Utc>,
) -> FlowResult<Terms> {
    let refuse = |why: &str| {
        Err(crate::flow::FlowError::InvalidArguments(format!(
            "nothing was recorded: {why}"
        )))
    };
    if issuer == lander {
        return refuse("a device cannot give itself permission to land; record it on another one");
    }
    if !landable_ref(git_ref) {
        return refuse("--ref is refs/heads/dev or one plain name under refs/trial/");
    }
    let (most, said) = longest(git_ref);
    if lasts < Duration::hours(1) || lasts > most {
        return refuse(&format!(
            "a permission for {git_ref} lasts from 1 hour to {said}"
        ));
    }
    Ok(Terms {
        steward: steward.to_string(),
        repository,
        issuer: issuer.to_string(),
        lander: lander.to_string(),
        git_ref: git_ref.to_string(),
        valid_from: now,
        valid_until: now + lasts,
    })
}

#[cfg(test)]
mod tests;
