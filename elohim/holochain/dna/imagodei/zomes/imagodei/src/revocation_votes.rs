//! Counting the votes on a key revocation.
//!
//! `content_store` proves which agent issued each vote and returns the content that
//! agent signed. This module picks the vote that speaks for each issuer and counts
//! approvals. The decision depends on `std` and `serde_json` alone, so it can be
//! tested without a conductor.

use std::collections::{BTreeMap, HashSet};

use hdk::prelude::*;

use crate::LAMAD_ROLE;

const REVOCATION_VOTE: &str = "attestation:revocation-vote";

/// The fields read here of `content_store::ProvenAttestation`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProvenVote {
    pub(crate) cid: String,
    pub(crate) attestation_kind: String,
    pub(crate) issuer_cid: String,
    pub(crate) metadata_json: String,
    /// Orders one issuer's votes.
    pub(crate) issued_seq: u32,
    /// The issuer deleted it. It is still its newest vote.
    pub(crate) withdrawn: bool,
    /// The issuer may have reported something later that was not read, which may replace
    /// or revoke this vote.
    pub(crate) newer_unread: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProvenVotes {
    attestations: Vec<ProvenVote>,
}

/// The newest vote of one issuer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IssuerVote {
    pub(crate) issuer: String,
    pub(crate) says: Says,
}

/// What an issuer's newest vote says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Says {
    Approve,
    /// It has another value.
    Other,
    /// Which vote is the newest, or whether it still stands, cannot be told.
    InDoubt,
}

/// Each issuer's newest vote on the revocation, unless the issuer revoked or withdrew
/// it.
///
/// This is the rule by which `content_store` lists the votes on an action. An older
/// vote never takes the place of a newest one that was revoked, withdrawn or put in
/// doubt.
pub(crate) fn newest_votes(read: &[ProvenVote], revocation_cid: &str) -> Vec<IssuerVote> {
    let mut by_issuer: BTreeMap<&str, Vec<(&ProvenVote, serde_json::Value)>> = BTreeMap::new();
    for vote in read {
        if vote.attestation_kind != REVOCATION_VOTE {
            continue;
        }
        let metadata = serde_json::from_str(&vote.metadata_json).unwrap_or_default();
        let votes = by_issuer.entry(vote.issuer_cid.as_str()).or_default();
        votes.push((vote, metadata));
    }
    by_issuer
        .into_iter()
        .filter_map(|(issuer, own)| {
            let says = newest_says(&own, revocation_cid)?;
            Some(IssuerVote {
                issuer: issuer.to_string(),
                says,
            })
        })
        .collect()
}

/// What the newest vote among one issuer's entries says. `None` when there is none, or
/// when the issuer revoked or withdrew it.
fn newest_says(own: &[(&ProvenVote, serde_json::Value)], revocation_cid: &str) -> Option<Says> {
    let votes = || {
        own.iter()
            .filter(|(_, metadata)| metadata["revocation"].is_null())
    };
    let (newest, metadata) = votes().max_by_key(|(vote, _)| vote.issued_seq)?;
    let shares_place =
        votes().any(|(vote, _)| vote.issued_seq == newest.issued_seq && vote.cid != newest.cid);
    // Every vote on this revocation names it. An entry that does not may be a revocation
    // by an older coordinator, which wrote no `revocation` block.
    let names_this = metadata["parent_governance_action_cid"].as_str() == Some(revocation_cid);
    if newest.newer_unread || shares_place || !names_this {
        return Some(Says::InDoubt);
    }
    if newest.withdrawn {
        return None;
    }
    let mut says = match metadata["vote_value"].as_str() {
        Some("approve") => Says::Approve,
        _ => Says::Other,
    };
    let revocations = own.iter().filter(|(entry, metadata)| {
        entry.issued_seq >= newest.issued_seq && !metadata["revocation"].is_null()
    });
    for (_, metadata) in revocations {
        match metadata["revocation"]["supersedes_cid"].as_str() {
            Some(cid) if cid == newest.cid => return None,
            Some(cid) if own.iter().any(|(entry, _)| entry.cid == cid) => {}
            // It revokes something that is not known here, or does not say what.
            _ => says = Says::InDoubt,
        }
    }
    Some(says)
}

/// How many people approve. `contact_of` names the emergency contact that an
/// issuer's key belongs to, or `None` when it belongs to no contact.
///
/// A vote in doubt is not counted, and one person's several devices count once.
pub(crate) fn count_approvals(
    votes: &[IssuerVote],
    mut contact_of: impl FnMut(&str) -> Option<String>,
) -> u32 {
    let approving: HashSet<String> = votes
        .iter()
        .filter(|vote| vote.says == Says::Approve)
        .filter_map(|vote| contact_of(&vote.issuer))
        .collect();
    u32::try_from(approving.len()).unwrap_or(u32::MAX)
}

/// Reads the votes on a revocation that their named issuers reported.
pub(crate) fn read_votes(revocation_cid: &str) -> ExternResult<Vec<ProvenVote>> {
    let response = call(
        CallTargetCell::OtherRole(LAMAD_ROLE.into()),
        ZomeName::from("content_store"),
        FunctionName::from("get_proven_attestations_for_subject"),
        None,
        revocation_cid.to_string(),
    )?;
    let result = match response {
        ZomeCallResponse::Ok(result) => result,
        other => {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "bridge call to elohim::get_proven_attestations_for_subject failed: {other:?}"
            ))))
        }
    };
    let votes: ProvenVotes = result.decode().map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "bridge decode (elohim::get_proven_attestations_for_subject): {e}"
        )))
    })?;
    Ok(votes.attestations)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVOCATION: &str = "uhCEkRevocation";

    fn vote(issuer: &str, seq: u32, value: &str) -> ProvenVote {
        ProvenVote {
            cid: format!("{issuer}-{seq}"),
            attestation_kind: REVOCATION_VOTE.to_string(),
            issuer_cid: issuer.to_string(),
            metadata_json: serde_json::json!({
                "parent_governance_action_cid": REVOCATION,
                "vote_value": value,
            })
            .to_string(),
            issued_seq: seq,
            withdrawn: false,
            newer_unread: false,
        }
    }

    fn says(read: &[ProvenVote]) -> Vec<Says> {
        newest_votes(read, REVOCATION)
            .into_iter()
            .map(|vote| vote.says)
            .collect()
    }

    fn revokes(issuer: &str, seq: u32, revoked: &ProvenVote) -> ProvenVote {
        ProvenVote {
            metadata_json: serde_json::json!({
                "revocation": { "supersedes_cid": revoked.cid },
            })
            .to_string(),
            ..vote(issuer, seq, "")
        }
    }

    /// Counts when every issuer is a contact of the same name.
    fn approvals(read: &[ProvenVote]) -> u32 {
        count_approvals(&newest_votes(read, REVOCATION), |issuer| {
            Some(issuer.to_string())
        })
    }

    #[test]
    fn approvals_by_two_issuers_count_two() {
        assert_eq!(
            approvals(&[vote("a", 1, "approve"), vote("b", 1, "approve")]),
            2
        );
    }

    #[test]
    fn several_approvals_by_one_issuer_count_once() {
        assert_eq!(
            approvals(&[vote("a", 1, "approve"), vote("a", 2, "approve")]),
            1
        );
    }

    #[test]
    fn an_issuers_newest_vote_speaks_for_it() {
        for read in [
            [vote("a", 1, "approve"), vote("a", 2, "reject")],
            [vote("a", 2, "reject"), vote("a", 1, "approve")],
        ] {
            assert_eq!(approvals(&read), 0);
        }
    }

    #[test]
    fn a_vote_its_issuer_revoked_or_withdrew_is_not_counted() {
        let earlier = vote("a", 1, "approve");
        let cast = vote("a", 2, "approve");
        let revocation = revokes("a", 3, &cast);
        // The earlier one does not take its place.
        assert!(says(&[earlier.clone(), cast.clone(), revocation.clone()]).is_empty());
        let withdrawn = ProvenVote {
            withdrawn: true,
            ..cast.clone()
        };
        assert!(says(&[earlier, withdrawn]).is_empty());
        // The issuer may then vote again.
        let again = vote("a", 4, "approve");
        assert_eq!(approvals(&[cast, revocation, again]), 1);
    }

    #[test]
    fn a_revocation_of_an_earlier_vote_leaves_the_newest() {
        let earlier = vote("a", 1, "reject");
        let revocation = revokes("a", 3, &earlier);
        assert_eq!(
            says(&[earlier, vote("a", 2, "approve"), revocation]),
            [Says::Approve]
        );
    }

    #[test]
    fn a_revocation_by_another_issuer_changes_nothing() {
        let cast = vote("a", 1, "approve");
        let revocation = revokes("b", 2, &cast);
        assert_eq!(approvals(&[cast, revocation]), 1);
    }

    #[test]
    fn a_vote_in_doubt_is_not_counted_as_cast() {
        let cast = vote("a", 1, "approve");
        let unread = ProvenVote {
            newer_unread: true,
            ..cast.clone()
        };
        let same_place = ProvenVote {
            cid: "another".to_string(),
            ..cast.clone()
        };
        let unknown = revokes("a", 2, &vote("a", 9, "approve"));
        let unnamed = ProvenVote {
            metadata_json: r#"{"revocation":{}}"#.to_string(),
            ..vote("a", 2, "")
        };
        // What an older coordinator wrote to revoke a vote.
        let without_block = ProvenVote {
            metadata_json: "{}".to_string(),
            ..vote("a", 2, "")
        };
        for read in [
            vec![unread],
            vec![cast.clone(), same_place],
            vec![cast.clone(), unknown],
            vec![cast.clone(), unnamed],
            vec![cast, without_block],
        ] {
            assert_eq!(says(&read), [Says::InDoubt], "{read:?}");
            assert_eq!(approvals(&read), 0);
        }
    }

    #[test]
    fn another_kind_or_another_revocation_is_not_an_approval_here() {
        let other_kind = ProvenVote {
            attestation_kind: "attestation:humanness".to_string(),
            ..vote("a", 1, "approve")
        };
        assert!(says(&[other_kind]).is_empty());
        let elsewhere = newest_votes(&[vote("a", 1, "approve")], "uhCEkOther");
        assert_eq!(
            count_approvals(&elsewhere, |issuer| Some(issuer.to_string())),
            0
        );
    }

    #[test]
    fn only_contacts_count_and_each_person_once() {
        let read = ["phone", "tablet", "stranger"].map(|issuer| vote(issuer, 1, "approve"));
        let counted = count_approvals(&newest_votes(&read, REVOCATION), |issuer| {
            (issuer != "stranger").then(|| "jessica".to_string())
        });
        assert_eq!(counted, 1);
    }
}
