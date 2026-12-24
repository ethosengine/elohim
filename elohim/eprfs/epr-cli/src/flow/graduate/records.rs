//! Which records are admitted, and which of them support the result (the contract's §3.3).
//!
//! A record that fails here is set aside by itself, with its reason, and stops nothing.

use std::collections::BTreeSet;

use elohim_epr::signature::{Multikey, SignatureCheck, SignatureEnvelope};
use elohim_epr_rea::standing::{Signer, Uncounted};
use eprfs_core::{
    BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprRef, MethodDescriptor, Witness,
};
use serde::Deserialize;

use super::frame::Raw;
use crate::derivation_note::{
    computed_by_names, hex, FrameEpoch, SignedNote, DERIVATION_DOMAIN, DERIVATION_EPOCH,
};

/// Why one record gives no voice. Closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SetAside {
    /// It is not a derivation note, or its body is not a record this reader may decide.
    Undecodable,
    /// An epoch this reader does not know. Named once, and otherwise as if it were absent.
    UnknownEpoch(u64),
    UnknownScheme(u16),
    SignatureInvalid,
    /// `computedBy` is not the key that signed.
    SignerDiffers,
    OtherDerivation,
    /// A whole read found no authentic descriptor of the method.
    MethodUndescribed,
    /// `deterministic` is not what the method's descriptor says.
    DeterminismDiffers,
    /// The signer's same body, under another frame.
    Repeated,
    /// Over a method that is not deterministic, agreement means nothing.
    NotDeterministic,
    OutputDiffers,
    /// A recomputation that did not match, or whose outputs do not all agree.
    RecomputationDiffers,
    /// A recomputation of a record that is not here, or of its own signer's.
    RecomputationUnresolved,
    UnknownBasis,
    /// Made under a grant: it shows whom its signer represents, and is no voice.
    UnderGrant,
    /// A collective's record beside a record of one of its own members.
    MemberCounted,
    /// The builder's, or someone's on the builder's side.
    BuildersSide,
    /// The signer counts as nobody.
    Uncounted(Uncounted),
}

impl SetAside {
    /// The reason as the bundle writes it.
    pub(super) fn reason(self) -> String {
        match self {
            SetAside::Undecodable => "undecodable".to_string(),
            SetAside::UnknownEpoch(epoch) => format!("unknown-epoch:{epoch}"),
            SetAside::UnknownScheme(scheme) => format!("unknown-scheme:{scheme}"),
            SetAside::SignatureInvalid => "signature-invalid".to_string(),
            SetAside::SignerDiffers => "signer-differs".to_string(),
            SetAside::OtherDerivation => "other-derivation".to_string(),
            SetAside::MethodUndescribed => "method-undescribed".to_string(),
            SetAside::DeterminismDiffers => "determinism-differs".to_string(),
            SetAside::Repeated => "repeated".to_string(),
            SetAside::NotDeterministic => "not-deterministic".to_string(),
            SetAside::OutputDiffers => "output-differs".to_string(),
            SetAside::RecomputationDiffers => "recomputation-differs".to_string(),
            SetAside::RecomputationUnresolved => "recomputation-unresolved".to_string(),
            SetAside::UnknownBasis => "unknown-basis".to_string(),
            SetAside::UnderGrant => "under-grant".to_string(),
            SetAside::MemberCounted => "member-counted".to_string(),
            SetAside::BuildersSide => "builders-side".to_string(),
            SetAside::Uncounted(reason) => reason.as_str().to_string(),
        }
    }
}

/// One authentic record of the requested derivation.
#[derive(Debug, Clone)]
pub(super) struct Admitted {
    /// The CID of the note as received.
    pub(super) id: BlobCid,
    pub(super) signer: Signer,
    pub(super) record: DerivationRecord,
    key: Multikey,
}

/// One record that gives no voice.
#[derive(Debug, Clone)]
pub(super) struct Aside {
    pub(super) id: BlobCid,
    /// Who signed it, where the signature was verified.
    pub(super) signer: Option<Signer>,
    pub(super) why: SetAside,
}

/// Admit `candidates`, in the order given, against the requested derivation and its method's
/// authentic descriptor.
pub(super) fn admit(
    candidates: &[Raw],
    wanted: &DerivationKey,
    method: Option<&MethodDescriptor>,
) -> (Vec<Admitted>, Vec<Aside>) {
    let mut admitted = Vec::new();
    let mut aside = Vec::new();
    let mut bodies = BTreeSet::new();
    let mut epochs = BTreeSet::new();
    for Raw(bytes) in candidates {
        let id = BlobCid::compute(bytes);
        let mut signer = None;
        let judged = open(bytes, &id, &mut signer).and_then(|(key, record, body)| {
            if record.key != *wanted {
                return Err(SetAside::OtherDerivation);
            }
            let Some(method) = method else {
                return Err(SetAside::MethodUndescribed);
            };
            if record.deterministic != method.deterministic {
                return Err(SetAside::DeterminismDiffers);
            }
            if !bodies.insert((key.as_bytes().to_vec(), body)) {
                return Err(SetAside::Repeated);
            }
            Ok((key, record))
        });
        match judged {
            Ok((key, record)) => admitted.push(Admitted {
                id,
                signer: Signer::BritKey(hex(key.as_bytes())),
                record,
                key,
            }),
            Err(SetAside::UnknownEpoch(epoch)) if !epochs.insert(epoch) => {}
            Err(why) => aside.push(Aside { id, signer, why }),
        }
    }
    (admitted, aside)
}

/// The signer, the record and the exact body of one note, its signature verified over those bytes.
/// `verified` names the signer from there on, also when the record itself is then set aside.
fn open(
    bytes: &[u8],
    id: &BlobCid,
    verified: &mut Option<Signer>,
) -> Result<(Multikey, DerivationRecord, Vec<u8>), SetAside> {
    let epoch = elohim_epr::cbor::decode(bytes)
        .ok()
        .and_then(|frame| FrameEpoch::deserialize(frame).ok())
        .ok_or(SetAside::Undecodable)?
        .epoch;
    if epoch != u64::from(DERIVATION_EPOCH) {
        return Err(SetAside::UnknownEpoch(epoch));
    }
    let note = elohim_epr::cbor::decode_strict(bytes)
        .ok()
        .and_then(|frame| SignedNote::deserialize(frame).ok())
        .ok_or(SetAside::Undecodable)?;
    let envelope = SignatureEnvelope {
        scheme: note.scheme,
        key: note.key.0,
        sig: note.sig.0,
    };
    match envelope.check(DERIVATION_DOMAIN, note.epoch, &note.body.0) {
        SignatureCheck::Verified => {}
        SignatureCheck::Invalid => return Err(SetAside::SignatureInvalid),
        SignatureCheck::Held { scheme } => return Err(SetAside::UnknownScheme(scheme)),
    }
    let signer = envelope
        .multikey()
        .map_err(|_| SetAside::SignatureInvalid)?;
    *verified = Some(Signer::BritKey(hex(signer.as_bytes())));
    let witness = Witness::Attestation {
        epr: EprRef::new(format!("brit-derivation:{id}")),
    };
    let record = DerivationRecord::decode_known_epoch(&note.body.0, witness)
        .map_err(|_| SetAside::Undecodable)?
        .into_parts()
        .0;
    if !computed_by_names(&record.computed_by, &signer) {
        return Err(SetAside::SignerDiffers);
    }
    Ok((signer, record, note.body.0))
}

/// Every output that was made, under each name `against` may give its maker.
pub(super) struct Made(BTreeSet<(String, BlobCid)>);

impl Made {
    pub(super) fn by(admitted: &[Admitted]) -> Self {
        let names = |key: &Multikey| [hex(key.as_bytes()), hex(key.key_bytes())];
        let made = admitted
            .iter()
            .flat_map(|one| names(&one.key).map(|maker| (maker, one.record.output.clone())));
        Self(made.collect())
    }
}

/// Whether `one` supports `output`, among all the records `made` knows. A record under a grant is
/// judged by its grant and never comes here.
pub(super) fn supports(
    one: &Admitted,
    Made(made): &Made,
    output: &BlobCid,
) -> Result<(), SetAside> {
    if !one.record.deterministic {
        return Err(SetAside::NotDeterministic);
    }
    match &one.record.basis {
        DerivationBasis::Computed if one.record.output == *output => Ok(()),
        DerivationBasis::Computed => Err(SetAside::OutputDiffers),
        DerivationBasis::Recomputed {
            checked,
            against,
            matched,
        } => {
            if !matched || checked != output || one.record.output != *output {
                return Err(SetAside::RecomputationDiffers);
            }
            let checked = (against.to_ascii_lowercase(), checked.clone());
            if !computed_by_names(against, &one.key) && made.contains(&checked) {
                Ok(())
            } else {
                Err(SetAside::RecomputationUnresolved)
            }
        }
        _ => Err(SetAside::UnknownBasis),
    }
}
