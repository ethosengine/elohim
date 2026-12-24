//! The frame of a brit derivation note: the canonical DAG-CBOR map `{epoch, scheme, key, sig, body}`
//! whose `body` is a `DerivationRecord` in the epoch the frame names.
//!
//! Two readers open it: `epr peer verdicts` (a sibling device's gate result) and
//! `epr flow graduate` (the records behind a graduation). What each accepts is its own; the frame
//! is read here once.

use elohim_epr::signature::Multikey;
use serde::Deserialize;

/// The signature domain brit signs a derivation note body under.
pub(crate) const DERIVATION_DOMAIN: &[u8] = b"brit:derivation@2:";
/// The only note epoch this reader knows.
pub(crate) const DERIVATION_EPOCH: u16 = 2;

/// A CBOR byte string, refusing any other major type.
pub(crate) struct NoteBytes(pub(crate) Vec<u8>);

impl<'de> Deserialize<'de> for NoteBytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = NoteBytes;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a byte string")
            }
            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<NoteBytes, E> {
                Ok(NoteBytes(v.to_vec()))
            }
            fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<NoteBytes, E> {
                Ok(NoteBytes(v))
            }
        }
        deserializer.deserialize_byte_buf(Visitor)
    }
}

/// A note frame read for its epoch alone, whatever else it carries: a newer writer's frame may
/// carry fields this reader does not know, and is held for that epoch, never refused as invalid.
#[derive(Deserialize)]
pub(crate) struct FrameEpoch {
    pub(crate) epoch: u64,
}

/// The stored derivation note at the current epoch. Unknown fields are refused: a field this
/// reader cannot see may narrow what the note means, and the frame is outside the signature, so it
/// has no `ext` namespace (a frame-level `ext` is refused too).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignedNote {
    pub(crate) epoch: u16,
    pub(crate) scheme: u16,
    pub(crate) key: NoteBytes,
    pub(crate) sig: NoteBytes,
    pub(crate) body: NoteBytes,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// ark's `signed_by`: `computedBy` names the signer as its multikey hex (`ed01` + key) or as the
/// bare public key hex, case ignored.
pub(crate) fn computed_by_names(computed_by: &str, signer: &Multikey) -> bool {
    let agent = computed_by.to_ascii_lowercase();
    agent == hex(signer.as_bytes()) || agent == hex(signer.key_bytes())
}
