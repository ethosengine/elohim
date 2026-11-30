//! Ed25519 signing and verification.
//!
//! Conforms to RFC 8032. Uses ed25519-dalek's SigningKey/VerifyingKey.
//! AgentKeypair wraps a SigningKey and exposes the public key bytes
//! for verification paths.

use crate::error::{EprError, Result};
use ed25519_dalek::{Signature as EdSig, Signer, SigningKey, VerifyingKey};
use rand_core::{CryptoRng, RngCore};

pub struct AgentKeypair(SigningKey);

impl AgentKeypair {
    /// Generate a fresh random keypair using the provided CSPRNG.
    pub fn generate<R: CryptoRng + RngCore>(rng: &mut R) -> Self {
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        AgentKeypair(SigningKey::from_bytes(&seed))
    }

    /// Construct a keypair from a 32-byte secret seed.
    pub fn from_secret(secret: &[u8]) -> Result<Self> {
        if secret.len() != 32 {
            return Err(EprError::Signature(format!(
                "ed25519 secret must be 32 bytes, got {}",
                secret.len()
            )));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(secret);
        Ok(AgentKeypair(SigningKey::from_bytes(&arr)))
    }

    /// Return the raw 32-byte public key.
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    /// The signing key, for the envelope signer in [`crate::signature`].
    pub(crate) fn signing_key(&self) -> &SigningKey {
        &self.0
    }

    /// Return the raw 32-byte secret seed.
    pub fn secret_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }
}

/// Sign `message` with the given keypair. Returns 64 raw bytes.
pub fn sign(kp: &AgentKeypair, message: &[u8]) -> Vec<u8> {
    kp.0.sign(message).to_bytes().to_vec()
}

/// Verify a detached signature, strictly.
///
/// ed25519-dalek's `verify_strict`: besides RFC 8032's checks (canonical S, R and A decode), it
/// refuses a small-order R and a small-order public key, so a signature under a degenerate key
/// (the identity, the all-zero key, any point of order dividing 8) never verifies here. That is
/// what libsodium's `crypto_sign_verify_detached` refuses too (ref10 `open.c`, default build),
/// so this path and the conductor agree on every degenerate class (RUSTSEC-2026-0620 follow-up;
/// before it this was plain `verify`, which admitted three of them).
///
/// A public key whose y is not reduced mod p (the sign bit masked, y >= p) is refused before it
/// is decoded, as libsodium's `ge25519_is_canonical` pre-check refuses it (`open.c`). dalek
/// decodes such bytes as the point y - p, so without this check the two disagree on the
/// non-canonical encodings of the points y = 2..18 that lie on the curve (none of small order);
/// p and p + 1 encode small-order points and were refused already.
pub fn verify(public_key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    if !canonical_y(public_key) {
        return false;
    }
    let Ok(vk) = VerifyingKey::from_bytes(public_key) else {
        return false;
    };
    let Ok(sig) = EdSig::from_slice(signature) else {
        return false;
    };
    vk.verify_strict(message, &sig).is_ok()
}

/// Whether `public_key` cannot be used to sign safely, so a place where keys ENTER (a roster
/// row, an enrollment, an agent key) must refuse it before any signature is checked:
///
/// - the 32 bytes do not decode to a curve point;
/// - they are not the canonical encoding of that point (y not reduced mod p, as libsodium's
///   `ge25519_is_canonical` reads it);
/// - the point is of small order ([`VerifyingKey::is_weak`]): the identity, the all-zero key
///   (y = 0, order 4) and every other point whose order divides 8. Under such a key a
///   signature can be forged without the secret.
///
/// An honestly generated key is never weak: its point is a clamped scalar times the base point.
pub fn weak_public_key(public_key: &[u8; 32]) -> bool {
    if public_key == &[0u8; 32] || !canonical_y(public_key) {
        return true;
    }
    match VerifyingKey::from_bytes(public_key) {
        Ok(vk) => vk.is_weak(),
        Err(_) => true,
    }
}

/// Whether the y coordinate of an encoded point (the sign bit masked) is below p = 2^255 - 19:
/// libsodium's `ge25519_is_canonical`, byte for byte.
fn canonical_y(encoded: &[u8; 32]) -> bool {
    let top_is_max = encoded[31] & 0x7f == 0x7f && encoded[1..31].iter().all(|b| *b == 0xff);
    !(top_is_max && encoded[0] >= 0xed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex32(text: &str) -> [u8; 32] {
        hex::decode(text).unwrap().try_into().unwrap()
    }

    #[test]
    fn small_order_zero_and_non_canonical_keys_are_weak() {
        // The eight small-order points, as libsodium's blocklist names their encodings (the
        // sign bit is the only difference within each pair), plus the two non-canonical
        // encodings of y = 0 and y = 1 (p and p + 1).
        for (what, key) in [
            ("all-zero (y = 0, order 4)", [0u8; 32]),
            ("y = 0 with the sign bit (order 4)", {
                let mut k = [0u8; 32];
                k[31] = 0x80;
                k
            }),
            ("identity (order 1)", {
                let mut k = [0u8; 32];
                k[0] = 1;
                k
            }),
            (
                "y = p - 1 (order 2)",
                hex32("ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
            ),
            (
                "order 8",
                hex32("26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05"),
            ),
            (
                "order 8, sign bit set",
                hex32("26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc85"),
            ),
            (
                "order 8, the other y",
                hex32("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a"),
            ),
            (
                "y = p (non-canonical 0)",
                hex32("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
            ),
            (
                "y = p + 1 (non-canonical identity)",
                hex32("eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
            ),
        ] {
            assert!(weak_public_key(&key), "{what} is weak");
        }
    }

    #[test]
    fn bytes_that_are_no_point_are_weak() {
        let not_a_point = (2u8..=255)
            .map(|b| {
                let mut k = [0u8; 32];
                k[0] = b;
                k
            })
            .find(|k| VerifyingKey::from_bytes(k).is_err())
            .expect("some small y is not on the curve");
        assert!(weak_public_key(&not_a_point));
    }

    #[test]
    fn honest_keys_are_not_weak() {
        for seed in [[7u8; 32], [0u8; 32], [0xffu8; 32]] {
            let kp = AgentKeypair::from_secret(&seed).unwrap();
            assert!(!weak_public_key(&kp.public_key_bytes()));
        }
        // RFC 8032 7.1 test 1.
        assert!(!weak_public_key(&hex32(
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        )));
    }
}
