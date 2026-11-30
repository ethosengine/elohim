# elohim-epr changelog

## 0.2.1

Security release for RUSTSEC-2026-0620 (curve25519-dalek: wrong scalar multiplication in the
AVX-512 backend, affected 1.1.0 through 5.0.0, patched in 5.1.0).

- The signing library moves a major version, ed25519-dalek 2.2 to 3.0, with byte-identical
  signatures: every known-answer vector frozen on 2.2.0 before the upgrade passes unedited
  (`tests/signature_vectors.rs`, `tests/vector_roundtrip.rs`, and the real tracked records in
  `elohim-epr-rea` `tests/roster_signatures.rs` and `elohim-epr-cli` `tests/affiliation_signature.rs`).
- A direct floor, `curve25519-dalek >= 5.1`, keeps 5.0.x out of every build that depends on this
  crate: 5.0.x selects the affected path on stable rustc given an AVX-512 target feature, where 4.x
  needed nightly.
- `proof::verify` (the raw path: roster rows, actor records, channel heads, persistence
  declarations, affiliations, device consent) now verifies strictly. It previously accepted a
  small-order R where the equation held, the identity as a public key, and the all-zero public
  key; all three are now refused, as `SignatureEnvelope::check` and libsodium already refused them.
  It also refuses a public key whose y is not reduced mod p before decoding it, as libsodium's
  `ge25519_is_canonical` does (dalek decodes such bytes as the point y - p). No signature can
  verify under such a key without the discrete log of that point, so no answer that could be
  observed changes. No real tracked record is affected.
- New `proof::weak_public_key`, used where keys enter (roster append, record signatures, consent
  and enrollment signers) to refuse degenerate keys before anything is written. Where a roster is
  READ, a stored row naming such a key is set aside, never refused: it is no part of any chain,
  no reason to refuse one, and touches no one's standing; every read verb answers as it would
  without the row, warns once naming the file, the row's CID and its key ("remove the row"), and
  exits as it would. The one refusal on read is a binding whose authorizer's half verifies over a
  degenerate controller: that binding alone is refused and said so; the chain stands.
- A stated limit: request admission refuses a device key that is a small-order or
  non-canonically encoded point; bytes that decode to no point stay as before, since they can
  never verify a signature.

No type from ed25519-dalek crosses this crate's public API.
