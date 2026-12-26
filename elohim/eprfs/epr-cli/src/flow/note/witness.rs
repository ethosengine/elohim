//! Session witnesses use the ordinary observation author and one locked local
//! snapshot per repository. Only the stable close reason is a retry key.
use super::{note_with_claim_guard_with_runner, NoteActor, NoteKind};
use crate::flow::{
    ledger_view::{LocalFlowStore, LocalFlowTransaction},
    FlowResult,
};
use cid::Cid;
use elohim_epr_rea::{FlowRecord, FlowStore};
use std::{collections::BTreeMap, path::Path};

pub(super) enum WriteMode<'a> {
    Check,
    Append,
    Close(&'a mut LocalFlowTransaction, &'a [(Cid, FlowRecord)]),
}

pub(crate) struct CloseWitnesses {
    root: std::path::PathBuf,
    transaction: LocalFlowTransaction,
    records: Vec<(Cid, FlowRecord)>,
    prior: BTreeMap<String, String>,
}

impl CloseWitnesses {
    pub(crate) fn open(root: &Path) -> FlowResult<Self> {
        let transaction = LocalFlowStore::open(root)?.transaction()?;
        let records = transaction.records()?;
        let mut prior = BTreeMap::new();
        for (cid, record) in &records {
            if let FlowRecord::Event(event) = record {
                for slot in &event.classified_as {
                    if slot.starts_with("reason:session ") && slot.contains(" closed; opened ") {
                        prior.entry(slot.clone()).or_insert_with(|| cid.to_string());
                    }
                }
            }
        }
        Ok(Self {
            root: root.to_owned(),
            transaction,
            records,
            prior,
        })
    }

    pub(crate) fn witness(&mut self, reason: &str) -> FlowResult<String> {
        let key = format!("reason:{reason}");
        if let Some(cid) = self.prior.get(&key) {
            return Ok(cid.clone());
        }
        let result = note_with_claim_guard_with_runner(
            &self.root,
            ".epr-meta/manifest.md",
            NoteKind::Observation,
            reason,
            None,
            None,
            None,
            &NoteActor {
                as_ref: Some("agent:harness@device-runtime".into()),
                session: None,
            },
            &Default::default(),
            None,
            None,
            None,
            None,
            WriteMode::Close(&mut self.transaction, &self.records),
            |_| Ok(()),
        )?;
        self.prior.insert(key, result.record_cid.clone());
        Ok(result.record_cid)
    }
}
