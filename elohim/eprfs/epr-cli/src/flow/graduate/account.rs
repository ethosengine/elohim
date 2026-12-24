//! What an answer owes the people whose records it judged: which records gave no voice and why, and
//! which identities were read as one person and by which key (the contract's §3.4).

use eprfs_core::BlobCid;
use serde::Serialize;

use super::people::People;
use super::records::Aside;
use super::request::ActionHash;
use super::shown::{few, Shown};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub uncounted: Vec<NotCounted>,
    pub joined: Vec<Joined>,
}

/// One record that gave no voice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotCounted {
    pub record: BlobCid,
    /// Who signed it, where the signature was verified.
    pub signer: Option<Shown>,
    pub reason: Shown,
}

/// Several identities that have one voice at most.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Joined {
    pub identities: Vec<ActionHash>,
    /// The keys tied to more than one of them.
    pub keys: Vec<Shown>,
    /// Whether a rotation or a shared chain root also joins some of them.
    pub same_as: bool,
}

impl Account {
    pub(super) fn of(aside: &[Aside], people: &People) -> Self {
        let uncounted = aside.iter().map(|one| NotCounted {
            record: one.id.clone(),
            signer: one.signer.as_ref().map(|signer| signer.parts().1.into()),
            reason: one.why.reason().into(),
        });
        Self {
            uncounted: uncounted.collect(),
            joined: people.joined(),
        }
    }

    /// The account in lines, the first few of each list.
    pub(super) fn lines(&self) -> Vec<String> {
        let uncounted = self.uncounted.iter().map(|one| {
            let by = one.signer.as_ref();
            let by = by.map(|signer| format!(" by {signer}")).unwrap_or_default();
            format!("record {}{by} is not counted: {}", one.record, one.reason)
        });
        let joined = self.joined.iter().map(|one| {
            let identities = few(one.identities.iter().map(ToString::to_string)).join(", ");
            let mut by = few(one.keys.iter().map(|key| format!("the key {key}")));
            if one.same_as {
                by.push("a rotation or a shared chain root".to_string());
            }
            format!(
                "{identities} are read as one person, joined by {}",
                by.join(", ")
            )
        });
        let mut lines = few(uncounted);
        lines.extend(few(joined));
        lines
    }
}
