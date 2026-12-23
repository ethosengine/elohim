//! The release ceremony publishes the manifest as a signed Content version.
//! Its action hash is the release CID. The version signer is the accountable
//! builder here, even when a different agent later declares the earned head.
//! This does not identify an off-chain compiler or authenticate a build label.

use super::{AdoptionDiscipline, ChannelAdoptionDiscipline};
use crate::services::authenticated_record::{verify_record, RecordRequirements};
use crate::services::conductor_writes::ContentHeadWire;
use crate::services::release_adoption::RefusalReason;
use holochain_types::prelude::{ActionHash, Entry, EntryHash};

impl ChannelAdoptionDiscipline {
    pub(crate) fn for_signed_release(
        &self,
        channel: &str,
        head: &ContentHeadWire,
        bytes: &[u8],
    ) -> Result<AdoptionDiscipline, RefusalReason> {
        let (signer, label) =
            signed_version(channel, head, bytes).ok_or(RefusalReason::ThresholdUnchecked)?;
        // Older packagers wrote user@host. Such labels grant no authority.
        // An explicit Holochain agent key is a checkable claim.
        if label.trim().starts_with("uhCAk") && label != signer {
            return Err(RefusalReason::Builder);
        }
        Ok(self.for_release(head.head_action_hash.as_str(), signer))
    }
}

fn signed_version(channel: &str, head: &ContentHeadWire, bytes: &[u8]) -> Option<(String, String)> {
    let action = ActionHash::try_from(head.head_action_hash.0.as_str()).ok()?;
    let entry = EntryHash::try_from(head.entry_hash.as_ref()?.0.as_str()).ok()?;
    let record = verify_record(
        bytes,
        RecordRequirements {
            action_hash: &action,
            entry_hash: Some(&entry),
            author: None,
            // lamad dna.yaml and content_store_integrity::EntryTypes::Content
            zome_index: 0,
            entry_index: 0,
            allow_update: true,
            max_bytes: 4 * 1024 * 1024,
        },
    )
    .ok()??;
    let signer = record.action().author().to_string();
    let Entry::App(app) = record.entry().as_option()? else {
        return None;
    };
    let content: crate::rea_projection::ContentEntry = rmp_serde::from_slice(app.bytes()).ok()?;
    if head.author.as_ref()?.0 != signer
        || head.content_id != channel
        || head.content.id != channel
        || content.id != channel
        || content.metadata_json != head.content.metadata_json
    {
        return None;
    }
    let envelope: serde_json::Value = serde_json::from_str(&content.metadata_json).ok()?;
    let manifest = envelope.get("manifest")?;
    if envelope.get("kind")?.as_str()? != "release-manifest"
        || !manifest.is_object()
        || [&envelope, manifest]
            .iter()
            .any(|body| !body["revocation"].is_null() || !body["revokedAt"].is_null())
    {
        return None;
    }
    let label = manifest.get("provenance")?.get("builderAgent")?.as_str()?;
    Some((signer, label.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use holochain_types::prelude::*;
    use serde_json::json;

    fn fixture(label: &str, revoked: bool, forged: bool) -> (ContentHeadWire, Vec<u8>) {
        let key = SigningKey::from_bytes(&[3; 32]);
        let author = AgentPubKey::from_raw_32(key.verifying_key().as_bytes().to_vec());
        let mut envelope = json!({"kind":"release-manifest",
            "manifest":{"provenance":{"builderAgent":label}}});
        if revoked {
            envelope["revocation"] = json!({"reason":"withdrawn"});
        }
        let content = json!({"id":"channel","content_type":"concept","title":"t",
            "description":"d","content_format":"markdown","reach":"commons",
            "metadata_json":envelope.to_string()});
        let entry = Entry::App(
            AppEntryBytes::try_from(SerializedBytes::from(UnsafeBytes::from(
                rmp_serde::to_vec_named(&content).unwrap(),
            )))
            .unwrap(),
        );
        let entry_hash = EntryHash::with_data_sync(&entry);
        let action = Action {
            header: ActionHeader {
                author: author.clone(),
                timestamp: Timestamp::from_micros(123),
                action_seq: 4,
                prev_action: Some(ActionHash::from_raw_32(vec![9; 32])),
            },
            data: ActionData::Update(UpdateData {
                original_action_address: ActionHash::from_raw_32(vec![1; 32]),
                original_entry_address: EntryHash::from_raw_32(vec![2; 32]),
                entry_type: EntryType::App(AppEntryDef::new(
                    EntryDefIndex(0),
                    ZomeIndex(0),
                    EntryVisibility::Public,
                )),
                entry_hash: entry_hash.clone(),
            }),
        };
        let bytes = SerializedBytes::try_from(action.clone()).unwrap();
        let mut signature = key.sign(bytes.bytes()).to_bytes();
        if forged {
            signature[0] ^= 1;
        }
        let signed = SignedActionHashed::new_unchecked(action, Signature(signature));
        let head = serde_json::from_value(json!({
            "content_id":"channel","head_action_hash":signed.as_hash().to_string(),
            "author":author.to_string(),"entry_hash":entry_hash.to_string(),
            "declared_at":123,"canonical":true,"content":content,
        }))
        .unwrap();
        let record = Record::new(signed, RecordEntry::Present(entry));
        (head, rmp_serde::to_vec_named(&record).unwrap())
    }

    fn discipline() -> ChannelAdoptionDiscipline {
        ChannelAdoptionDiscipline {
            soak_secs: 1,
            attestation_threshold: 2,
            canary_order: vec![],
            path: None,
        }
    }

    #[test]
    fn legacy_label_cannot_make_the_signer_independent() {
        use super::super::{
            attestation_content_id, classify, ResolvedEntry, RIDDEN_ATTESTATION_KIND,
            SOAK_DISCRIMINATOR,
        };
        let (head, bytes) = fixture("user@host", false, false);
        let bound = discipline()
            .for_signed_release("channel", &head, &bytes)
            .unwrap();
        let signer = head.author.unwrap().0;
        let cid = head.head_action_hash.0;
        let vote = |agent: &str| {
            classify(
                &ResolvedEntry {
                    id: attestation_content_id(RIDDEN_ATTESTATION_KIND, agent, &cid),
                    kind: RIDDEN_ATTESTATION_KIND.into(),
                    issuer: agent.to_owned(),
                    subject_cid: cid.clone(),
                    release_cid: Some(cid.clone()),
                    discriminator: Some(SOAK_DISCRIMINATOR.into()),
                    outcome: Some("pass".into()),
                    window_secs: Some(1),
                    ..Default::default()
                },
                &cid,
                &bound,
            )
        };
        assert_eq!(
            bound.builder(),
            super::super::Signer::HolochainAgent(signer.clone())
        );
        let short = bound.tally(vec![vote(&signer), vote("peer"), vote("peer")]);
        assert_eq!(short.builder_excluded, 1);
        assert!(!short.threshold_met());
        assert!(bound
            .tally(vec![vote("peer"), vote("decoy")])
            .threshold_met());
    }

    #[test]
    fn an_explicit_agent_key_must_match_the_signed_version() {
        let other = AgentPubKey::from_raw_32(vec![7; 32]).to_string();
        let (head, bytes) = fixture(&other, false, false);
        assert_eq!(
            discipline().for_signed_release("channel", &head, &bytes),
            Err(RefusalReason::Builder)
        );
        let author = head.author.unwrap().0;
        let (head, bytes) = fixture(&author, false, false);
        let bound = discipline()
            .for_signed_release("channel", &head, &bytes)
            .unwrap();
        assert_eq!(bound.excluded_agents(), &[author]);
        assert_eq!(bound.release_cid, head.head_action_hash.0);
    }

    #[test]
    fn no_discipline_for_revoked_forged_or_unbound_records() {
        let check = |head: &ContentHeadWire, bytes: &[u8]| {
            assert!(discipline()
                .for_signed_release("channel", head, bytes)
                .is_err());
        };
        for (head, bytes) in [
            fixture("user@host", true, false),
            fixture("user@host", false, true),
        ] {
            check(&head, &bytes);
        }
        let (head, bytes) = fixture("user@host", false, false);
        check(&head, &[]);
        assert!(discipline()
            .for_signed_release("other", &head, &bytes)
            .is_err());
        let mut wrong = head.clone();
        wrong.author = None;
        check(&wrong, &bytes);
        wrong.author = Some(crate::signals::HoloHashB64("decoy".into()));
        check(&wrong, &bytes);
        let mut wrong = head.clone();
        wrong.head_action_hash.0 = ActionHash::from_raw_32(vec![8; 32]).to_string();
        check(&wrong, &bytes);
        let mut wrong = head.clone();
        wrong.entry_hash = None;
        check(&wrong, &bytes);
        let mut wrong = head;
        wrong.content.metadata_json.push(' ');
        check(&wrong, &bytes);
    }
}
