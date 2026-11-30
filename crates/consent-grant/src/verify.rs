//! What a terminal checks before it uses what it collected.
//!
//! A terminal redeems its code at an approving node it may never have spoken to before.
//! Before it signs anything of its own over what came back, it checks that the
//! consent is the one it asked for and that every signature on it is real:
//!
//! - the record hashes to its stated address;
//! - the record was made for this terminal's request: same device, client,
//!   networks, acts asked and PKCE challenge, and nothing agreed beyond them;
//! - at least one controller signed, and every signature verifies by the key
//!   that claims it over the consent message;
//! - when enrolling was agreed, the enrollment is the one the record agreed to
//!   and every controller proof on it verifies over its intent's bytes.
//!
//! A valid signature says the key that claims it signed. Whether that key is
//! one of the identity's controllers is the network's to say: the zome checks
//! it when the device submits its binding.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

use crate::act::RequestedAct;
use crate::ceremony::Delivered;
use crate::consent::{consent_message, SignerRole};
use crate::enrollment::EnrollmentIntent;
use crate::hash_shape::{agent_key_degenerate, agent_public_key};
use crate::request::GrantRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveredRefusal {
    /// The record does not hash to its stated address.
    AddressBroken,
    /// The record was made for some other request.
    NotThisRequest,
    /// The record says more was agreed than was asked.
    AgreedBeyondRequest,
    /// No controller signed it.
    ControllerUnsigned,
    /// A signature on the consent does not verify.
    SignatureInvalid,
    /// Enrolling was agreed but no matching enrollment came with it, or one
    /// came that the record did not agree to.
    EnrollmentMismatch,
    /// A controller proof on the enrollment does not verify.
    EnrollmentSignatureInvalid,
    /// The approving node the device expected (declared, or proven over the
    /// carrier) did not sign: some other key approved.
    NotTheExpectedApprover,
    /// A signer of the consent or an approver of the enrollment names a key
    /// that cannot be used to sign safely (small-order, all-zero, or no
    /// canonical curve point): refused before any signature is checked, since
    /// a signature under such a key can be made without its secret.
    SignerKeyDegenerate,
}

impl DeliveredRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::AddressBroken => "delivered_address_broken",
            Self::NotThisRequest => "delivered_not_this_request",
            Self::AgreedBeyondRequest => "delivered_agreed_beyond_request",
            Self::ControllerUnsigned => "delivered_controller_unsigned",
            Self::SignatureInvalid => "delivered_signature_invalid",
            Self::EnrollmentMismatch => "delivered_enrollment_mismatch",
            Self::EnrollmentSignatureInvalid => "delivered_enrollment_signature_invalid",
            Self::NotTheExpectedApprover => "delivered_not_the_expected_approver",
            Self::SignerKeyDegenerate => "delivered_signer_key_degenerate",
        }
    }
}

fn verifies(signer: &str, message: &[u8], signature: &str) -> bool {
    let (Some(key), Ok(raw)) = (agent_public_key(signer), URL_SAFE_NO_PAD.decode(signature)) else {
        return false;
    };
    elohim_epr::proof::verify(&key, message, &raw)
}

/// Check what was collected for `asked` before anything is signed over it.
/// `approver` is the key the device expects to have approved, when it knows
/// one: the one it declared, or the one whose proof came with the code over
/// the carrier. That key must then be among the consent's controller signers
/// and the enrollment's approvers (adversarial review, high 3: a rogue node
/// on the network cannot hand back a consent of its own making).
pub fn check_delivered(
    delivered: &Delivered,
    asked: &GrantRequest,
    approver: Option<&str>,
) -> Result<(), DeliveredRefusal> {
    use DeliveredRefusal as R;

    let consent = &delivered.consent;
    if !consent.address_holds() {
        return Err(R::AddressBroken);
    }
    let r = &consent.record;
    if r.request_binding != asked.code_challenge
        || r.device_key != asked.device_key
        || r.client_id != asked.client_id
        || r.network_dna != asked.network_dna
        || r.content_dna != asked.content_dna
        || r.asked_acts != asked.acts
    {
        return Err(R::NotThisRequest);
    }
    if !r.agreed_acts.iter().all(|a| asked.acts.contains(a)) {
        return Err(R::AgreedBeyondRequest);
    }
    let binds_root = r.agreed_acts.contains(&RequestedAct::BindDeviceRoot);
    if binds_root && r.device_root_key != asked.device_root_key
        || !binds_root && r.device_root_key.is_some()
    {
        return Err(R::NotThisRequest);
    }
    if !consent.controller_signed() {
        return Err(R::ControllerUnsigned);
    }
    // Every key that signs anything here is admitted only if it can sign
    // safely, before a single signature is checked.
    let signer_keys = consent.signatures.iter().map(|s| s.signer.as_str()).chain(
        delivered
            .enrollment
            .iter()
            .flat_map(|e| e.controllers.iter().map(|p| p.agent.as_str())),
    );
    if signer_keys.into_iter().any(agent_key_degenerate) {
        return Err(R::SignerKeyDegenerate);
    }
    let message = consent_message(&consent.cid);
    if !consent
        .signatures
        .iter()
        .all(|s| verifies(&s.signer, &message, &s.signature))
    {
        return Err(R::SignatureInvalid);
    }
    if let Some(expected) = approver {
        let signed_consent = consent
            .signatures
            .iter()
            .any(|s| s.role == SignerRole::Controller && s.signer == expected);
        let signed_enrollment = delivered
            .enrollment
            .as_ref()
            .is_none_or(|e| e.controllers.iter().any(|p| p.agent == expected));
        if !signed_consent || !signed_enrollment {
            return Err(R::NotTheExpectedApprover);
        }
    }
    match (&delivered.enrollment, EnrollmentIntent::agreed_in(r)) {
        (None, None) => Ok(()),
        (Some(enrollment), Some(_)) if enrollment.is_agreed_in(r) => {
            let bytes = enrollment
                .intent
                .signed_bytes()
                .ok_or(R::EnrollmentMismatch)?;
            if enrollment
                .controllers
                .iter()
                .all(|p| verifies(&p.agent, &bytes, &p.signature))
            {
                Ok(())
            } else {
                Err(R::EnrollmentSignatureInvalid)
            }
        }
        _ => Err(R::EnrollmentMismatch),
    }
}

/// The signer roles a delivered consent carries, for a terminal to report.
pub fn signers(delivered: &Delivered, role: SignerRole) -> Vec<&str> {
    delivered
        .consent
        .signatures
        .iter()
        .filter(|s| s.role == role)
        .map(|s| s.signer.as_str())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::consent::tests::AT;
    use crate::consent::{ConsentRecord, ConsentSignature, SignedConsent};
    use crate::enrollment::{ControllerProof, Enrollment};
    use crate::request::admit_request;
    use crate::request::tests::{peer_request, policy};
    use elohim_epr::proof::{sign, AgentKeypair};

    /// An agent key whose ed25519 key is `keypair`'s.
    pub(crate) fn agent_key(keypair: &AgentKeypair) -> String {
        let mut bytes = vec![0x84, 0x20, 0x24];
        bytes.extend_from_slice(&keypair.public_key_bytes());
        bytes.extend_from_slice(&[0; 4]);
        format!("u{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    fn controller() -> AgentKeypair {
        AgentKeypair::from_secret(&[9; 32]).unwrap()
    }

    /// What an honest approving node hands back for `peer_request`.
    fn delivered() -> Delivered {
        let admitted = admit_request(&peer_request(), &policy()).unwrap();
        let acts = admitted.request().acts.clone();
        let record =
            ConsentRecord::agree(&admitted, crate::consent::tests::agreement(acts)).unwrap();
        let key = controller();
        let signer = agent_key(&key);
        let consent = SignedConsent::new(record.clone()).unwrap();
        let consent = consent.clone().with_signature(ConsentSignature {
            role: SignerRole::Controller,
            signer: signer.clone(),
            signature: URL_SAFE_NO_PAD.encode(sign(&key, &consent.message())),
        });
        let intent = EnrollmentIntent::agreed_in(&record).unwrap();
        let proof = sign(&key, &intent.signed_bytes().unwrap());
        Delivered {
            consent,
            enrollment: Some(Enrollment {
                intent,
                controllers: vec![ControllerProof {
                    agent: signer,
                    signature: URL_SAFE_NO_PAD.encode(proof),
                }],
                approved_via: vec![],
            }),
        }
    }

    #[test]
    fn an_honest_delivery_checks() {
        assert_eq!(check_delivered(&delivered(), &peer_request(), None), Ok(()));
        assert_eq!(signers(&delivered(), SignerRole::Controller).len(), 1);
        assert_eq!(delivered().consent.record.agreed_at_micros, AT);
    }

    #[test]
    fn each_way_a_delivery_can_be_wrong_is_refused_by_name() {
        use DeliveredRefusal as R;
        let refused = |change: &dyn Fn(&mut Delivered)| {
            let mut d = delivered();
            change(&mut d);
            check_delivered(&d, &peer_request(), None).unwrap_err()
        };
        assert_eq!(
            refused(&|d| d.consent.record.agreed_at_micros += 1),
            R::AddressBroken
        );
        assert_eq!(
            refused(&|d| d.consent.signatures[0].signature = "AAAA".into()),
            R::SignatureInvalid
        );
        assert_eq!(
            refused(&|d| d.consent.signatures.clear()),
            R::ControllerUnsigned
        );
        assert_eq!(refused(&|d| d.enrollment = None), R::EnrollmentMismatch);
        assert_eq!(
            refused(&|d| {
                let e = d.enrollment.as_mut().unwrap();
                e.controllers[0].signature = e.controllers[0].signature.chars().rev().collect();
            }),
            R::EnrollmentSignatureInvalid
        );

        // A consent signature cannot stand in for an enrollment proof.
        let mut swapped = delivered();
        let consent_sig = swapped.consent.signatures[0].signature.clone();
        swapped.enrollment.as_mut().unwrap().controllers[0].signature = consent_sig;
        assert_eq!(
            check_delivered(&swapped, &peer_request(), None),
            Err(R::EnrollmentSignatureInvalid)
        );

        // Adversarial review, high 3: the device expected another approver; a
        // consent this key made is not that one's.
        let signer = delivered().consent.signatures[0].signer.clone();
        assert_eq!(
            check_delivered(&delivered(), &peer_request(), Some(&signer)),
            Ok(())
        );
        let (_, rogue) = crate::pending::tests::keypair(77);
        assert_eq!(
            check_delivered(&delivered(), &peer_request(), Some(&rogue)),
            Err(R::NotTheExpectedApprover)
        );

        // Another terminal's request.
        let mut other = peer_request();
        other.code_challenge = crate::pkce::challenge(&"v".repeat(43));
        assert_eq!(
            check_delivered(&delivered(), &other, None),
            Err(R::NotThisRequest)
        );
    }

    /// RUSTSEC-2026-0620 follow-up: a consent signer or enrollment approver
    /// whose key cannot sign safely is refused by name, before any signature.
    #[test]
    fn a_degenerate_signer_key_is_refused_before_any_signature() {
        use crate::hash_shape::agent_key_of;
        let mut identity = [0u8; 32];
        identity[0] = 1;
        for key in [[0u8; 32], identity] {
            let degenerate = agent_key_of(key);
            let mut consent_signer = delivered();
            consent_signer.consent.signatures[0].signer = degenerate.clone();
            assert_eq!(
                check_delivered(&consent_signer, &peer_request(), None),
                Err(DeliveredRefusal::SignerKeyDegenerate)
            );
            let mut approver = delivered();
            approver.enrollment.as_mut().unwrap().controllers[0].agent = degenerate;
            assert_eq!(
                check_delivered(&approver, &peer_request(), None),
                Err(DeliveredRefusal::SignerKeyDegenerate)
            );
        }
        assert_eq!(
            DeliveredRefusal::SignerKeyDegenerate.code(),
            "delivered_signer_key_degenerate"
        );
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    // ── storage and conductor agree (RUSTSEC-2026-0620 follow-up) ─────────────
    //
    // The conductor verifies with libsodium's `crypto_sign_verify_detached`:
    // libsodium-stable, src/libsodium/crypto_sign/ed25519/ref10/open.c, as
    // bundled by libsodium-sys-stable 1.24.5 (its LATEST.tar.gz, read from
    // /opt/rust/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/). In the
    // default build (no ED25519_COMPAT), open.c lines 33-38 refuse, before any
    // curve arithmetic:
    //     if (sc25519_is_canonical(sig + 32) == 0 ||
    //         ge25519_has_small_order(sig) != 0) { return -1; }
    //     if (ge25519_is_canonical(pk) == 0 ||
    //         ge25519_has_small_order(pk) != 0) { return -1; }
    // with the helpers in crypto_core/ed25519/ref10/ed25519_ref10.c:
    // `ge25519_has_small_order` compares (sign bit masked) against a blocklist
    // of seven encodings: 0, 1, the two order-8 y values, p-1, p and p+1;
    // `ge25519_is_canonical` refuses y >= p; `sc25519_is_canonical` refuses
    // S >= L. Then (lines 42-56) it decodes A, computes [S]B - [k]A with NO
    // cofactor multiplication and NO subgroup check of A, and compares that
    // point's canonical encoding with R's bytes.
    //
    // So libsodium's answers for the edge table, row by row: the four
    // degenerate classes and the non-canonical ones are refused by the
    // pre-checks (modelled below, byte for byte); of the rows that pass them,
    // the uncofactored equation holds for valid-torsion-free and for
    // mixed-torsion-a-k-multiple-of-8 (A's torsion part is killed because 8
    // divides k, and libsodium never asks whether A is torsion-free), and fails
    // for mixed-torsion-a and mixed-torsion-r, where a torsion component is
    // left over. That is the same uncofactored equation and byte comparison
    // ed25519-dalek's `verify_strict` performs, which is what lets the
    // equation rows be read across.

    /// libsodium's blocklist (`ge25519_has_small_order`), sign bit masked.
    fn libsodium_small_order(s: &[u8]) -> bool {
        const LIST: [&str; 7] = [
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0100000000000000000000000000000000000000000000000000000000000000",
            "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
            "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
            "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
            "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
            "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        ];
        let mut masked = s[..32].to_vec();
        masked[31] &= 0x7f;
        LIST.iter().any(|entry| unhex(entry) == masked)
    }

    /// `ge25519_is_canonical`: y (sign bit masked) below p.
    fn libsodium_canonical_point(s: &[u8]) -> bool {
        !(s[31] & 0x7f == 0x7f && s[1..31].iter().all(|b| *b == 0xff) && s[0] >= 0xed)
    }

    /// `sc25519_is_canonical`: S below L.
    fn libsodium_canonical_scalar(s: &[u8]) -> bool {
        let l = unhex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
        for i in (0..32).rev() {
            if s[i] != l[i] {
                return s[i] < l[i];
            }
        }
        false
    }

    /// open.c lines 33-38: whether libsodium refuses before any arithmetic.
    fn libsodium_prechecks_refuse(pk: &[u8], sig: &[u8]) -> bool {
        !libsodium_canonical_scalar(&sig[32..])
            || libsodium_small_order(&sig[..32])
            || !libsodium_canonical_point(pk)
            || libsodium_small_order(pk)
    }

    /// `(class, public key, message, signature, libsodium refuses at the
    /// pre-checks, libsodium's answer)`, hex: the eleven classes of the frozen
    /// edge table (elohim/epr tests/vectors/ed25519_strict.json and the three
    /// vectors constructed in elohim/epr tests/signature_vectors.rs), by value.
    const EDGE_TABLE: [(&str, &str, &str, &str, bool, bool); 11] = [
        (
            "valid-torsion-free",
            "6a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a086",
            "000f656c6f68696d3a746573743a76303a000000000022ed016a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a08661626300",
            "5d87aad5911f97c1ef4434b205526db92480ada8a320378349200554f26cff7b59eea9f274f87178826ccb46ed6a63955fbb10f9c0d119a341e18281490da10d",
            false,
            true,
        ),
        (
            "non-canonical-s",
            "6a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a086",
            "000f656c6f68696d3a746573743a76303a000000000022ed016a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a08661626300",
            "5d87aad5911f97c1ef4434b205526db92480ada8a320378349200554f26cff7b46c29f4f8f5b84d05809c3e9cb6442aa5fbb10f9c0d119a341e18281490da11d",
            true,
            false,
        ),
        (
            "small-order-r-cofactored-only",
            "5866666666666666666666666666666666666666666666666666666666666666",
            "000f656c6f68696d3a746573743a76303a000000000022ed015866666666666666666666666666666666666666666666666666666666666666616263",
            "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f94c526936f169a7605d7fa958ad6a0f819578b598e36badf65f44adfa84b7e05",
            true,
            false,
        ),
        (
            "small-order-r-equation-holds",
            "8366806ac99915b74465adb6fb7d1b5d98974bef708859205a9ba638dbb75f79",
            "000f656c6f68696d3a746573743a76303a000000000022ed018366806ac99915b74465adb6fb7d1b5d98974bef708859205a9ba638dbb75f7961626301",
            "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f1beb929902b1f3547f4a19a4887ab762cae85393abc7e0585a676e142980b306",
            true,
            false,
        ),
        (
            "small-order-a-identity",
            "0100000000000000000000000000000000000000000000000000000000000000",
            "000f656c6f68696d3a746573743a76303a000000000022ed010100000000000000000000000000000000000000000000000000000000000000616263",
            "01000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
            true,
            false,
        ),
        (
            "mixed-torsion-a",
            "2771d93ff41b1a3ef04b6ee65d40cfe750c6a4ee9903fc19033bebbed1002e60",
            "000f656c6f68696d3a746573743a76303a000000000022ed012771d93ff41b1a3ef04b6ee65d40cfe750c6a4ee9903fc19033bebbed1002e6061626302",
            "5d87aad5911f97c1ef4434b205526db92480ada8a320378349200554f26cff7b57ce58b9b8acf9d6b4e53e68105f7ae7317473b0fde9847f255b5506859d8a0c",
            false,
            false,
        ),
        (
            "mixed-torsion-a-k-multiple-of-8",
            "2771d93ff41b1a3ef04b6ee65d40cfe750c6a4ee9903fc19033bebbed1002e60",
            "000f656c6f68696d3a746573743a76303a000000000022ed012771d93ff41b1a3ef04b6ee65d40cfe750c6a4ee9903fc19033bebbed1002e6061626300",
            "5d87aad5911f97c1ef4434b205526db92480ada8a320378349200554f26cff7b38e065b4323e5d86026bf46d05761746981939bbeebf93dcdd73180fbc1e480e",
            false,
            true,
        ),
        (
            "mixed-torsion-r",
            "6a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a086",
            "000f656c6f68696d3a746573743a76303a000000000022ed016a997f953666ea48bb9a52490482e4a26768b4108f77a6dfa56459c72448a08661626300",
            "9c8eb6d467d823ebce6866618b01a5170ed52d1dc1b9a9b85e1b6f127180357f59b3a97ed058571bce38c63da9dabd6b5d8ed385a4e14d13b02c5bc17ff15002",
            false,
            false,
        ),
        (
            "non-canonical-r-identity",
            "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c",
            "000f656c6f68696d3a746573743a76303a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c61626304",
            "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7ff35f773357540ec300c0b59d7c9a89d8067f9ae56f9d86340672c6cef40a3d0a",
            true,
            false,
        ),
        (
            "all-zero-public-key",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "000f656c6f68696d3a746573743a76303a000000000022ed01000000000000000000000000000000000000000000000000000000000000000061626306",
            "01000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
            true,
            false,
        ),
        // A = y = p + 3 (non-canonical, on the curve, not of small order):
        // libsodium refuses it at ge25519_is_canonical; seed [7; 32]'s
        // signature over the transcript, so no path verifies it.
        (
            "non-canonical-a-y3",
            "f0ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
            "000f656c6f68696d3a746573743a76303a000000000022ed01f0ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f61626307",
            "7ca8c1213de712069e2e6f50c553f579dca40f6cdd88bcae16f71183f11d85885ac187329e8091fbd1e5738c8a8df6258e3a70c22d28c2824ec0d157df81e10e",
            true,
            false,
        ),
    ];

    /// For every class of the edge table, the path `check_delivered` verifies
    /// consent and enrollment signatures with (`verifies`, the storage side's
    /// device-consent check) answers what libsodium answers.
    #[test]
    fn the_storage_verify_path_agrees_with_libsodium_on_every_edge_class() {
        use crate::hash_shape::{agent_key_degenerate, agent_key_of};
        for (class, pk, message, sig, prechecks_refuse, libsodium) in EDGE_TABLE {
            let (pk, message, sig) = (unhex(pk), unhex(message), unhex(sig));
            assert_eq!(
                libsodium_prechecks_refuse(&pk, &sig),
                prechecks_refuse,
                "{class}: libsodium's pre-checks (open.c 33-38)"
            );
            // A row the pre-checks refuse is libsodium's reject; the rest are
            // decided by the uncofactored equation, read above.
            assert!(
                !(prechecks_refuse && libsodium),
                "{class}: table is coherent"
            );
            let signer = agent_key_of(pk.clone().try_into().unwrap());
            assert_eq!(
                verifies(&signer, &message, &URL_SAFE_NO_PAD.encode(&sig)),
                libsodium,
                "{class}: storage's verify path vs libsodium"
            );
            // A degenerate key is refused where it enters, too, exactly on the
            // classes whose public key libsodium refuses.
            let key_refused = !libsodium_canonical_point(&pk) || libsodium_small_order(&pk);
            assert_eq!(
                agent_key_degenerate(&signer),
                key_refused,
                "{class}: key admission"
            );
        }
    }
}
