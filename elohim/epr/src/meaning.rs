//! A comparison is a claim about two descriptions, never a decision about the work.
//! Only explicitly shared predicates can be compared. Labels are for people.
use crate::verdict::{Decision, ReferQuestion, ReferReason};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Definition {
    pub term: String,
    pub scope: String,
    pub source_cid: String,
    pub passage: String,
    /// Keys are CIDs of agreed predicate definitions. False means explicit exclusion.
    pub requires: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    Equivalent,
    Narrower,
    Broader,
    Overlapping,
    Incompatible,
    Unresolved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Reconciliation {
    pub purpose: String,
    pub collectives: [String; 2],
    pub left: Definition,
    pub right: Definition,
    /// Disclosure is explicit. The predicate text itself determines its address.
    pub predicates: BTreeMap<String, String>,
    pub evidence: BTreeSet<String>,
    pub counterexamples: BTreeSet<String>,
    pub supersedes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Correspondence {
    pub left_to_right: Relation,
    pub shared: BTreeMap<String, bool>,
    pub left_only: BTreeMap<String, bool>,
    pub right_only: BTreeMap<String, bool>,
    pub conflicts: BTreeSet<String>,
    /// Can this proposed reading be submitted for review? Never station acceptance.
    pub review: Decision,
}

pub fn predicate_id(text: &str) -> String {
    crate::cid::compute_raw_cid(text.as_bytes()).to_string()
}

fn valid_id(value: &str) -> bool {
    value
        .parse::<cid::Cid>()
        .is_ok_and(|c| c.to_string() == value)
}

impl Definition {
    pub fn validate(&self) -> Result<(), &'static str> {
        if [&self.scope, &self.term, &self.passage]
            .iter()
            .any(|s| s.trim().is_empty())
            || !valid_id(&self.source_cid)
            || self.requires.keys().any(|id| !valid_id(id))
        {
            return Err("expected a term, scope, passage and canonical source and predicate CIDs");
        }
        Ok(())
    }
}

fn refer(reason: ReferReason, note: &str) -> Decision {
    Decision::Refer(ReferQuestion {
        layer: "participating-collectives".into(),
        reason,
        note: Some(note.into()),
    })
}

impl Reconciliation {
    pub fn compare(&self) -> Result<Correspondence, &'static str> {
        self.left.validate()?;
        self.right.validate()?;
        if self.purpose.trim().is_empty()
            || self.collectives[0] >= self.collectives[1]
            || self
                .collectives
                .iter()
                .any(|c| c.is_empty() || c.trim() != c)
            || self
                .evidence
                .iter()
                .chain(&self.counterexamples)
                .chain(&self.supersedes)
                .any(|id| !valid_id(id))
        {
            return Err("expected purpose, two distinct sorted collective identifiers and canonical references");
        }
        let (a, b) = (&self.left.requires, &self.right.requires);
        if self.predicates.iter().any(|(id, text)| {
            text.trim().is_empty()
                || *id != predicate_id(text)
                || !(a.contains_key(id) || b.contains_key(id))
        }) || a
            .keys()
            .chain(b.keys())
            .any(|id| !self.predicates.contains_key(id))
        {
            return Err(
                "predicate dictionary must exactly cover both definitions and match its CIDs",
            );
        }
        let mut shared = BTreeMap::new();
        let mut left_only = BTreeMap::new();
        let mut right_only = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for (id, value) in a {
            match b.get(id) {
                None => {
                    left_only.insert(id.clone(), *value);
                }
                Some(v) if v == value => {
                    shared.insert(id.clone(), *value);
                }
                Some(_) => {
                    conflicts.insert(id.clone());
                }
            }
        }
        for (id, value) in b {
            if !a.contains_key(id) {
                right_only.insert(id.clone(), *value);
            }
        }
        let left_to_right = if !conflicts.is_empty() {
            Relation::Incompatible
        } else if shared.is_empty() {
            Relation::Unresolved
        } else {
            match (left_only.is_empty(), right_only.is_empty()) {
                (true, true) => Relation::Equivalent,
                (true, false) => Relation::Broader,
                (false, true) => Relation::Narrower,
                (false, false) => Relation::Overlapping,
            }
        };
        let review = if !conflicts.is_empty() || !self.counterexamples.is_empty() {
            refer(
                ReferReason::ContestedEvidence,
                "Resolve the conflicting conditions or counterexamples",
            )
        } else if shared.is_empty() || self.evidence.is_empty() {
            refer(
                ReferReason::NovelSituation,
                "No shared condition or no supporting reference",
            )
        } else {
            refer(
                ReferReason::InsufficientAuthority,
                "Only the participating collectives can ratify the shared conditions",
            )
        };
        Ok(Correspondence {
            left_to_right,
            shared,
            left_only,
            right_only,
            conflicts,
            review,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_and_contested() {
        let def = Definition {
            term: "member".into(),
            scope: "A".into(),
            source_cid: predicate_id("charter"),
            passage: "section 2".into(),
            requires: BTreeMap::new(),
        };
        let mut r = Reconciliation {
            purpose: "count reports".into(),
            collectives: ["a".into(), "b".into()],
            left: def.clone(),
            right: def,
            predicates: BTreeMap::new(),
            evidence: BTreeSet::new(),
            counterexamples: BTreeSet::new(),
            supersedes: None,
        };
        assert_eq!(r.compare().unwrap().left_to_right, Relation::Unresolved);
        for (text, expected) in [
            ("reported", Relation::Equivalent),
            ("accepted", Relation::Narrower),
            ("witnessed", Relation::Overlapping),
        ] {
            let id = predicate_id(text);
            r.predicates.insert(id.clone(), text.into());
            if text != "witnessed" {
                r.left.requires.insert(id.clone(), true);
            }
            if text != "accepted" {
                r.right.requires.insert(id, true);
            }
            assert_eq!(r.compare().unwrap().left_to_right, expected);
            if expected == Relation::Narrower {
                std::mem::swap(&mut r.left, &mut r.right);
                assert_eq!(r.compare().unwrap().left_to_right, Relation::Broader);
                std::mem::swap(&mut r.left, &mut r.right);
            }
        }
        r.right.requires.insert(predicate_id("reported"), false);
        assert_eq!(r.compare().unwrap().left_to_right, Relation::Incompatible);
        r.predicates
            .insert(predicate_id("accepted"), "changed".into());
        assert!(r.compare().is_err());
    }
}
