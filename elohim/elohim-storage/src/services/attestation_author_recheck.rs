//! Checks the attestation rows stored before the projection compared a named
//! issuer with the author of the action.
//!
//! A row does not record who authored its action, so the answer is read again from
//! this node's own conductor. A row whose action another agent authored is
//! withdrawn from this projection, which is a cache: the DHT entry is untouched. A
//! row whose action cannot be read stays as it is, and is counted. The tallies are
//! then rebuilt from the rows that are left.
//!
//! Rows with another provenance are left alone: gate decisions name the deciding
//! elohim, not the author, and statement votes and votes cast over HTTP name no
//! action.
//!
//! Category C (operational): a second run withdraws nothing new, so it may run on
//! every boot.

use std::{future::Future, sync::Arc};

use holochain_types::prelude::ActionHash;
use tracing::{debug, warn};

use super::{
    authenticated_record::{verify_record, RecordRequirements},
    conductor_writes, tally_projector,
};
use crate::{
    conductor_admission::AdmissionClass,
    db::{attestations, DbPool},
    error::StorageError,
    hc_client::HcClient,
};

const PAGE: i64 = 256;
const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

/// Outcome counters for one run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RecheckReport {
    /// Rows whose action was read.
    pub checked: usize,
    /// Rows withdrawn because another agent authored the action.
    pub withdrawn: usize,
    /// Rows left as they are because the action could not be read.
    pub unread: usize,
}

/// bounded-work: one local conductor read for each stored attestation, in sequence
/// and in the background class.
pub async fn run_once(hc: &Arc<HcClient>, pool: &DbPool) -> Result<RecheckReport, StorageError> {
    run_with_reader(pool, |action| {
        let hc = Arc::clone(hc);
        async move { author_of(&hc, &action).await }
    })
    .await
}

/// The agent that signed `action`, when this conductor holds its record.
async fn author_of(hc: &Arc<HcClient>, action: &ActionHash) -> Option<String> {
    let read = conductor_writes::call_get_record_for_action_classed(
        hc,
        &action.to_string(),
        AdmissionClass::Background,
    )
    .await
    .and_then(|carried| {
        let Some(carried) = carried else {
            return Ok(None);
        };
        verify_record(
            &carried.record,
            RecordRequirements {
                action_hash: action,
                entry_hash: None,
                author: None,
                // lamad dna.yaml and content_store_integrity::EntryTypes::Content
                zome_index: 0,
                entry_index: 0,
                allow_update: true,
                max_bytes: MAX_RECORD_BYTES,
            },
        )
    });
    match read {
        Ok(record) => record.map(|record| record.action().author().to_string()),
        Err(error) => {
            debug!(%action, %error, "attestation author not read");
            None
        }
    }
}

async fn run_with_reader<F, Fut>(
    pool: &DbPool,
    mut author_of: F,
) -> Result<RecheckReport, StorageError>
where
    F: FnMut(ActionHash) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let connect = || {
        pool.get()
            .map_err(|e| StorageError::Database(format!("attestation recheck pool: {e}")))
    };
    let mut report = RecheckReport::default();
    let mut after = String::new();
    loop {
        // No connection is held while the conductor answers.
        let page = {
            let mut conn = connect()?;
            attestations::issuers_page(&mut conn, &after, PAGE)?
        };
        let Some(last) = page.last() else {
            break;
        };
        after.clone_from(&last.id);
        for row in page {
            let Some(action) = std::str::from_utf8(&row.dht_anchor_hash)
                .ok()
                .and_then(|anchor| ActionHash::try_from(anchor).ok())
            else {
                continue;
            };
            let Some(author) = author_of(action).await else {
                report.unread += 1;
                continue;
            };
            report.checked += 1;
            if author == row.issuer_cid {
                continue;
            }
            let mut conn = connect()?;
            if attestations::withdraw(&mut conn, &row)? {
                warn!(id = %row.id, "attestation row withdrawn: its issuer did not author the action");
                report.withdrawn += 1;
            }
        }
    }
    let mut conn = connect()?;
    tally_projector::rebuild_all(&mut conn)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{
        governance_action_tally, governance_actions,
        models::{AttestationRow, GovernanceActionRow},
    };
    use crate::test_util::test_pool;

    fn action(n: u8) -> ActionHash {
        ActionHash::from_raw_36(vec![n; 36])
    }

    fn vote(id: &str, issuer: &str, anchor: &[u8]) -> AttestationRow {
        AttestationRow {
            dht_anchor_hash: anchor.to_vec(),
            attestation_kind: "attestation:proposal-vote".to_string(),
            parent_governance_action_cid: Some("gov-1".to_string()),
            vote_value: Some("approve".to_string()),
            ..attestations::attestation_row_from_statement_vote(
                id,
                issuer,
                "approve",
                "2026-05-12T10:01:00Z",
            )
        }
    }

    fn proposal() -> GovernanceActionRow {
        GovernanceActionRow {
            id: "gov-1".to_string(),
            dht_anchor_hash: Vec::new(),
            governance_kind: "governance-action:proposal".to_string(),
            subject_cid: "subject".to_string(),
            proposer_cid: "proposer".to_string(),
            threshold_json: r#"{"m":2}"#.to_string(),
            eligibility_predicate_json: None,
            ballot_format: "approve-reject".to_string(),
            closes_at: "2099-01-01T00:00:00Z".to_string(),
            parameters_json: None,
            title: "Proposal".to_string(),
            description: None,
            created_at: "2026-05-12T10:00:00Z".to_string(),
        }
    }

    #[tokio::test]
    async fn only_a_row_whose_action_another_agent_authored_is_withdrawn() {
        let pool = test_pool();
        let anchored = |n| action(n).to_string().into_bytes();
        let own = vote("own", "alice", &anchored(1));
        let other = vote("other", "bob", &anchored(2));
        let unread = vote("unread", "carol", &anchored(3));
        let unanchored = vote("unanchored", "dan", &[]);
        let gate = AttestationRow {
            attestation_kind: attestations::GATE_DECISION_KIND.to_string(),
            parent_governance_action_cid: None,
            ..vote("gate", "elohim", &anchored(2))
        };
        {
            let mut conn = pool.get().unwrap();
            governance_actions::upsert(&mut conn, &proposal()).unwrap();
            for row in [&own, &other, &unread, &unanchored, &gate] {
                attestations::upsert(&mut conn, row).unwrap();
            }
            let before = tally_projector::recompute(&mut conn, "gov-1").unwrap();
            assert_eq!(before.current_approve_count, 4);
        }

        for withdrawn in [1, 0] {
            let report = run_with_reader(&pool, |asked| async move {
                [action(1), action(2)]
                    .contains(&asked)
                    .then(|| "alice".to_string())
            })
            .await
            .unwrap();
            assert_eq!(report.withdrawn, withdrawn);
            assert_eq!(report.unread, 1);
        }

        let mut conn = pool.get().unwrap();
        for row in [&own, &unread, &unanchored, &gate] {
            assert!(attestations::get_by_id(&mut conn, &row.id)
                .unwrap()
                .is_some());
        }
        assert!(attestations::get_by_id(&mut conn, &other.id)
            .unwrap()
            .is_none());
        let tally = governance_action_tally::get_by_parent_cid(&mut conn, "gov-1")
            .unwrap()
            .unwrap();
        assert_eq!(tally.current_approve_count, 3);
    }
}
