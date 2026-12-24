//! Checks the attestation rows stored before the projection compared a named
//! issuer with the author of the action.
//!
//! A row does not record who authored its action, so the answer is read again from
//! this node's own conductor. A row whose action another agent authored is
//! withdrawn from this projection, which is a cache: the DHT entry is untouched. A
//! row whose action this node does not hold, or cannot verify, stays as it is and is
//! counted. A row for which the conductor gave no answer is asked about again a
//! bounded number of times. The tallies are rebuilt from the rows that are left.
//!
//! Rows with another provenance are left alone: gate decisions name the deciding
//! elohim, not the author, and statement votes and votes cast over HTTP name no
//! action.
//!
//! Category C (operational): a second run withdraws nothing new, so it may run on
//! every boot.

use std::{future::Future, sync::Arc, time::Duration};

use holochain_types::prelude::ActionHash;
use tracing::{debug, warn};

use super::{
    authenticated_record::{verify_record, RecordRequirements},
    conductor_writes, tally_projector,
};
use crate::{
    conductor_admission::AdmissionClass,
    db::{
        attestations::{self, IssuerOfRow},
        DbPool, PooledConn,
    },
    error::StorageError,
    hc_client::HcClient,
};

const PAGE: i64 = 256;
const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;
/// How often the rows without an answer are asked about again, and how long apart.
const RETRIES: usize = 5;
const RETRY_AFTER: Duration = Duration::from_secs(120);

/// What the conductor said about the author of one action.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthorRead {
    Author(String),
    /// The conductor does not hold the record, or the record does not verify.
    NotShown,
    /// The conductor did not answer; it may later.
    Unanswered,
}

/// Outcome counters for one run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RecheckReport {
    /// Rows whose action was read.
    pub checked: usize,
    /// Rows withdrawn because another agent authored the action.
    pub withdrawn: usize,
    /// Rows left as they are because this node holds no record that shows the author.
    pub unread: usize,
    /// Rows left as they are because they name no action, so that nothing shows who
    /// authored them.
    pub names_no_action: usize,
    /// Rows left as they are because the conductor never answered.
    pub unanswered: usize,
}

/// bounded-work: one local conductor read for each stored attestation, in sequence
/// and in the background class, and at most [`RETRIES`] more for a row without an
/// answer.
pub async fn run_once(hc: &Arc<HcClient>, pool: &DbPool) -> Result<RecheckReport, StorageError> {
    run_with_reader(pool, RETRY_AFTER, |action| {
        let hc = Arc::clone(hc);
        async move { author_of(&hc, &action).await }
    })
    .await
}

/// The agent that signed `action`, when this conductor holds its record.
async fn author_of(hc: &Arc<HcClient>, action: &ActionHash) -> AuthorRead {
    let carried = match conductor_writes::call_get_record_for_action_classed(
        hc,
        &action.to_string(),
        AdmissionClass::Background,
    )
    .await
    {
        Ok(Some(carried)) => carried,
        Ok(None) => return AuthorRead::NotShown,
        Err(error) => {
            debug!(%action, %error, "attestation author not answered");
            return AuthorRead::Unanswered;
        }
    };
    let verified = verify_record(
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
    );
    match verified {
        Ok(Some(record)) => AuthorRead::Author(record.action().author().to_string()),
        Ok(None) => AuthorRead::NotShown,
        Err(error) => {
            debug!(%action, %error, "attestation record does not verify");
            AuthorRead::NotShown
        }
    }
}

fn connect(pool: &DbPool) -> Result<PooledConn, StorageError> {
    pool.get()
        .map_err(|e| StorageError::Database(format!("attestation recheck pool: {e}")))
}

/// The action a stored anchor names. The hash parser panics on text that does not
/// begin with a one-byte character, such as the empty anchor of a statement vote.
fn named_action(anchor: &[u8]) -> Option<ActionHash> {
    std::str::from_utf8(anchor)
        .ok()
        .filter(|anchor| anchor.starts_with('u'))
        .and_then(|anchor| ActionHash::try_from(anchor).ok())
}

/// Compares one row with what the conductor said, and withdraws it when another
/// agent authored its action. `false` when there was no answer.
fn settle(
    pool: &DbPool,
    row: &IssuerOfRow,
    read: AuthorRead,
    report: &mut RecheckReport,
) -> Result<bool, StorageError> {
    let author = match read {
        AuthorRead::Author(author) => author,
        AuthorRead::NotShown => {
            report.unread += 1;
            return Ok(true);
        }
        AuthorRead::Unanswered => return Ok(false),
    };
    report.checked += 1;
    if author != row.issuer_cid && attestations::withdraw(&mut *connect(pool)?, row)? {
        warn!(id = %row.id, "attestation row withdrawn: its issuer did not author the action");
        report.withdrawn += 1;
    }
    Ok(true)
}

/// Rebuilds the tallies on a blocking thread.
async fn rebuild_tallies(pool: &DbPool) -> Result<(), StorageError> {
    let pool = pool.clone();
    tokio::task::spawn_blocking(move || tally_projector::rebuild_all(&mut *connect(&pool)?))
        .await
        .map_err(|e| StorageError::Internal(format!("tally rebuild did not finish: {e}")))??;
    Ok(())
}

async fn run_with_reader<F, Fut>(
    pool: &DbPool,
    retry_after: Duration,
    mut author_of: F,
) -> Result<RecheckReport, StorageError>
where
    F: FnMut(ActionHash) -> Fut,
    Fut: Future<Output = AuthorRead>,
{
    let mut report = RecheckReport::default();
    let mut unanswered = Vec::new();
    let mut after = String::new();
    loop {
        // No connection is held while the conductor answers.
        let page = attestations::issuers_page(&mut *connect(pool)?, &after, PAGE)?;
        let Some(last) = page.last() else {
            break;
        };
        after.clone_from(&last.id);
        for row in page {
            let Some(action) = named_action(&row.dht_anchor_hash) else {
                report.names_no_action += 1;
                continue;
            };
            let read = author_of(action.clone()).await;
            if !settle(pool, &row, read, &mut report)? {
                unanswered.push((row, action));
            }
        }
    }
    rebuild_tallies(pool).await?;

    for _ in 0..RETRIES {
        if unanswered.is_empty() {
            break;
        }
        tokio::time::sleep(retry_after).await;
        let withdrawn = report.withdrawn;
        for (row, action) in std::mem::take(&mut unanswered) {
            let read = author_of(action.clone()).await;
            if !settle(pool, &row, read, &mut report)? {
                unanswered.push((row, action));
            }
        }
        if report.withdrawn > withdrawn {
            rebuild_tallies(pool).await?;
        }
    }
    report.unanswered = unanswered.len();
    if report.unanswered > 0 {
        warn!(
            rows = report.unanswered,
            "the conductor did not say who authored some attestations; they stay counted until the next boot"
        );
    }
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
        ActionHash::from_raw_32(vec![n; 32])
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
            let report = run_with_reader(&pool, Duration::ZERO, |asked| async move {
                if [action(1), action(2)].contains(&asked) {
                    AuthorRead::Author("alice".to_string())
                } else {
                    AuthorRead::NotShown
                }
            })
            .await
            .unwrap();
            assert_eq!(report.withdrawn, withdrawn);
            assert_eq!((report.unread, report.unanswered), (1, 0));
            assert_eq!(report.names_no_action, 1);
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

    #[test]
    fn an_anchor_that_is_not_an_action_hash_names_none() {
        let hash = action(1).to_string();
        assert_eq!(named_action(hash.as_bytes()), Some(action(1)));
        for anchor in ["", "u", "é", "statement"] {
            assert_eq!(named_action(anchor.as_bytes()), None, "{anchor:?}");
        }
        assert_eq!(named_action(&[0xff; 39]), None);
    }

    /// Runs over one approval by `bob` whose action `alice` authored, with a
    /// conductor that is silent for the first `silent` reads. Returns the report,
    /// the number of reads and the approvals left in the tally.
    async fn recheck_after_silence(silent: usize) -> (RecheckReport, usize, i32) {
        let pool = test_pool();
        {
            let mut conn = pool.get().unwrap();
            governance_actions::upsert(&mut conn, &proposal()).unwrap();
            let row = vote("other", "bob", &action(1).to_string().into_bytes());
            attestations::upsert(&mut conn, &row).unwrap();
        }
        let reads = std::cell::Cell::new(0);
        let report = run_with_reader(&pool, Duration::ZERO, |_| {
            reads.set(reads.get() + 1);
            let answered = reads.get() > silent;
            async move {
                if answered {
                    AuthorRead::Author("alice".to_string())
                } else {
                    AuthorRead::Unanswered
                }
            }
        })
        .await
        .unwrap();
        let tally =
            governance_action_tally::get_by_parent_cid(&mut pool.get().unwrap(), "gov-1").unwrap();
        (report, reads.get(), tally.unwrap().current_approve_count)
    }

    #[tokio::test]
    async fn a_row_without_an_answer_is_asked_about_again_and_its_tally_follows() {
        let (report, reads, approvals) = recheck_after_silence(2).await;
        assert_eq!((report.withdrawn, report.unanswered), (1, 0));
        assert_eq!((reads, approvals), (3, 0));
    }

    #[tokio::test]
    async fn a_conductor_that_never_answers_is_asked_a_bounded_number_of_times() {
        let (report, reads, approvals) = recheck_after_silence(usize::MAX).await;
        assert_eq!((report.withdrawn, report.unanswered), (0, 1));
        assert_eq!((reads, approvals), (1 + RETRIES, 1));
    }
}
