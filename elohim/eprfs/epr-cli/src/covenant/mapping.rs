//! The covenant half of a station mapping (station-identity design
//! `genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md` §7.2).
//!
//! A registered agent claim is unsigned and establishes no authority to decide which records count
//! toward a station, so a mapping cites one exact covenant clause, and this module reads that
//! clause's OWN payload through Brit's verified CID lookup (`brit-build-ref covenant show --cid`).
//! It never reads `epr covenant show`, which exposes the write-set of the last honoured purpose
//! only. What a mapping may rest on is judged here; the flow module only records and reads.

use std::path::Path;

use chrono::{DateTime, FixedOffset, Utc};

use super::{Brit, Clause, CovResult, AFFIRMS, PURPOSE, REVOKES};

/// The ledger itself, as a write-set must name it: an exact entry. A glob such as
/// `.eprfs/status/**` covers the file but does not qualify (§7.2): a clause granted only to edit a
/// plan's prose does not authorize reconciliation.
pub(crate) const LEDGER_ENTRY: &str = crate::flow::plane::FLOWS_REL;

/// One affirmation of the clause's party in the clause's own session.
#[derive(Debug, Clone)]
pub(crate) struct Affirmation {
    pub valid_from: DateTime<FixedOffset>,
    pub valid_until: Option<DateTime<FixedOffset>>,
}

/// A clause as Brit verified it, with what the mapping rules need to judge it.
#[derive(Debug, Clone)]
pub(crate) struct MappingClause {
    pub cid: String,
    pub kind: String,
    pub party: String,
    pub session: String,
    pub write_set: Vec<String>,
    pub valid_from: DateTime<FixedOffset>,
    pub valid_until: Option<DateTime<FixedOffset>>,
    /// The party's affirmations in the clause's session, unrevoked; `Err` when the session's
    /// clauses could not all be verified.
    pub affirmations: Result<Vec<Affirmation>, String>,
    /// Who stands for the clause's session on this device, as the covenant reads it.
    pub standing: Result<Option<String>, String>,
    /// Why the party is not a steward of record of the collective, when it is not.
    pub steward_refusal: Result<Option<String>, String>,
    /// The revocation clause by the same party naming this clause, when one exists; `Err` when the
    /// revocation scan could not verify every clause (an incomplete scan is never "not revoked").
    pub revoked_by: Result<Option<String>, String>,
}

/// What Brit could establish about a clause CID.
#[derive(Debug, Clone)]
pub(crate) enum MappingClauseStatus {
    Verified(Box<MappingClause>),
    /// Brit verified no clause with that CID.
    Absent(String),
    /// Brit holds it but could not verify it.
    Unverifiable(String),
    /// Brit could not be asked.
    Unavailable(String),
}

/// How a mapping's authority reads at one instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Authority {
    /// The clause held at the admission instant and still holds now.
    Valid(String),
    /// The clause held at the admission instant and has since expired: the recorded instant can
    /// no longer be corroborated (`admitted-at:` is the verb's own statement), so the authority
    /// reads unmeasured. The mapping is still followed: it only joins history to a station and
    /// raises no record's standing.
    UnmeasuredAfter(String),
    /// The mapping does not rest on this clause; it is shown and not followed.
    Refused(String),
}

/// Read one clause through Brit's verified boundary, with the session's affirmations, its
/// revocations, and the party's standing.
pub(crate) fn mapping_clause(root: &Path, cid: &str) -> MappingClauseStatus {
    if cid.parse::<cid::Cid>().is_err() {
        return MappingClauseStatus::Unverifiable(format!(
            "clause `{cid}` is not a content identifier"
        ));
    }
    let brit = match Brit::resolve(root, "") {
        Ok(brit) => brit,
        Err(error) => return MappingClauseStatus::Unavailable(error),
    };
    let clause = match brit.show(cid) {
        Ok(clause) => clause,
        Err(error) if error.contains("unverifiable:") || error.contains("held:") => {
            return MappingClauseStatus::Unverifiable(error)
        }
        Err(error) if error.contains("no covenant clause with cid") => {
            return MappingClauseStatus::Absent(error)
        }
        Err(error) => return MappingClauseStatus::Unavailable(error),
    };
    if clause.cid != cid {
        return MappingClauseStatus::Unverifiable(format!(
            "brit answered clause {} when asked for {cid}",
            clause.cid
        ));
    }
    // A reader scans every verified clause of the clause's own session for revocations (§7.2);
    // an incomplete scan is never "not revoked".
    let session = session_clauses(root, &clause.session);
    let revoked_by = |target: &str, party: &str| -> Result<Option<String>, String> {
        match &session {
            Ok(rows) => Ok(rows
                .iter()
                .find(|c| {
                    c.kind == REVOKES && c.party == party && c.field("revokes") == Some(target)
                })
                .map(|c| c.cid.clone())),
            Err(error) => Err(error.clone()),
        }
    };
    let affirmations = session.clone().map(|rows| {
        rows.into_iter()
            .filter(|c| c.kind == AFFIRMS && c.party == clause.party)
            .filter(|c| matches!(revoked_by(&c.cid, &c.party), Ok(None)))
            .map(|c| Affirmation {
                valid_from: c.valid_from,
                valid_until: c.valid_until,
            })
            .collect()
    });
    let write_set = clause.strings("writeSet");
    MappingClauseStatus::Verified(Box::new(MappingClause {
        revoked_by: revoked_by(&clause.cid, &clause.party),
        affirmations,
        standing: standing_for(root, &clause.session),
        steward_refusal: crate::flow::memory::steward_of_record_refusal(root, &clause.party)
            .map_err(|error| format!("cannot read the collective: {error}")),
        cid: clause.cid,
        kind: clause.kind,
        party: clause.party,
        session: clause.session,
        write_set,
        valid_from: clause.valid_from,
        valid_until: clause.valid_until,
    }))
}

/// Who stands for a clause's session here: read under the label as written, then under the
/// session it normalizes to (`<id>/generations/N` is the session `<id>`).
fn standing_for(root: &Path, session: &str) -> Result<Option<String>, String> {
    let written = super::standing_subject(root, session)?;
    if written.is_some() {
        return Ok(written);
    }
    match crate::session_envelope::covenant_envelope_id(session) {
        Some(id) if id != session => super::standing_subject(root, id),
        _ => Ok(None),
    }
}

/// Every clause of one session, each verified; an unverifiable one fails the whole read.
fn session_clauses(root: &Path, session: &str) -> CovResult<Vec<Clause>> {
    let brit = Brit::resolve(root, session)?;
    let value = brit.strict_call(&["list", "--session", session, "--output-json"])?;
    value
        .as_array()
        .ok_or_else(|| "brit-build-ref covenant list did not return an array".to_string())?
        .iter()
        .map(Clause::parse)
        .collect()
}

impl MappingClause {
    /// Judge the clause for one mapping.
    ///
    /// `mapper_session` is the session that made (or makes) the mapping, `plan` the path of the
    /// plan that declared the destination at admission, `at` the admission instant and `now` the
    /// reading instant. At admission `at == now`, and an expired clause refuses; on a later read an
    /// expired clause reads [`Authority::UnmeasuredAfter`].
    pub(crate) fn judge(
        &self,
        mapper_session: &str,
        plan: &str,
        at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Authority {
        let refuse = |why: String| Authority::Refused(format!("clause {}: {why}", self.cid));
        if self.kind != PURPOSE {
            return refuse(format!("it is {}, not declaresPurpose", self.kind));
        }
        if !crate::session_envelope::same_session(&self.session, mapper_session) {
            return refuse(format!(
                "it belongs to session `{}`, and the mapper is session `{mapper_session}`",
                self.session
            ));
        }
        if !self.write_set.iter().any(|entry| entry == LEDGER_ENTRY) {
            return refuse(format!(
                "its write-set does not list the ledger `{LEDGER_ENTRY}` as an exact entry, so it \
                 does not authorize reconciliation"
            ));
        }
        if !super::covers(&self.write_set, plan) {
            return refuse(format!("its write-set does not cover the plan `{plan}`"));
        }
        match &self.revoked_by {
            Ok(Some(by)) => return refuse(format!("authority revoked by clause {by}")),
            Ok(None) => {}
            Err(error) => {
                return refuse(format!(
                    "authority unmeasured: the revocation scan could not verify every clause \
                     ({error})"
                ))
            }
        }
        let within = self.valid_from.with_timezone(&Utc) <= at
            && self
                .valid_until
                .is_none_or(|until| at <= until.with_timezone(&Utc));
        if !within {
            return refuse(format!(
                "the admission instant {} lies outside its validity ({} to {})",
                at.to_rfc3339(),
                self.valid_from.to_rfc3339(),
                self.valid_until
                    .map_or_else(|| "open".to_string(), |until| until.to_rfc3339())
            ));
        }
        if let Err(why) = self.steward_at(at) {
            return refuse(why);
        }
        match self.valid_until {
            Some(until) if now > until.with_timezone(&Utc) => {
                Authority::UnmeasuredAfter(until.to_rfc3339())
            }
            Some(until) => Authority::Valid(format!("valid until {}", until.to_rfc3339())),
            None => Authority::Valid("valid, with no end".into()),
        }
    }

    /// The party is the steward of record: an unrevoked affirmation by it in the clause's session
    /// that held at `at`, its standing for that session on this device, and the collective's
    /// steward-of-record rule.
    fn steward_at(&self, at: DateTime<Utc>) -> Result<(), String> {
        let affirmations = self.affirmations.as_ref().map_err(|error| {
            format!("the steward of record is unmeasured: its session could not be read ({error})")
        })?;
        let held = affirmations.iter().any(|a| {
            a.valid_from.with_timezone(&Utc) <= at
                && a.valid_until
                    .is_none_or(|until| at <= until.with_timezone(&Utc))
        });
        if !held {
            return Err(format!(
                "{} holds no unrevoked steward-of-record affirmation in session `{}` at {}",
                self.party,
                self.session,
                at.to_rfc3339()
            ));
        }
        match &self.standing {
            Ok(Some(standing)) if *standing == self.party => {}
            Ok(standing) => {
                return Err(format!(
                    "{} has no standing for session `{}` on this device (standing: {})",
                    self.party,
                    self.session,
                    standing.as_deref().unwrap_or("none")
                ))
            }
            Err(error) => return Err(format!("standing is unmeasured: {error}")),
        }
        match &self.steward_refusal {
            Ok(None) => Ok(()),
            Ok(Some(reason)) => Err(reason.clone()),
            Err(error) => Err(error.clone()),
        }
    }
}
