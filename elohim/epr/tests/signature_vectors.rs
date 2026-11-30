//! Known-answer Ed25519 vectors, frozen on ed25519-dalek 2.2.0 before the RUSTSEC-2026-0620
//! upgrade (ed25519-dalek 3 / curve25519-dalek >= 5.1).
//!
//! THESE ARE THE VECTORS THAT DECIDE COMMIT 2. Every expected value below is a literal written
//! from what ed25519-dalek 2.2.0 produced and answered on 2026-11-30: each signature, each
//! transcript and each accept/reject on BOTH verify paths of this crate. The upgrade must pass
//! this file unedited. If any answer moves, commit 2 stops and the difference is reported; no
//! literal here may be edited to follow a new dependency.
//!
//! The two verify paths:
//! - raw: [`proof::sign`] / [`proof::verify`], message = domain prefix ‖ body, dalek's plain
//!   (non-strict) `verify` when frozen; `verify_strict` since the RUSTSEC-2026-0620 follow-up,
//!   which flipped exactly three raw-path edge cells (marked below);
//! - envelope: [`SignatureEnvelope::sign_ed25519`] / [`SignatureEnvelope::check`], transcript v1,
//!   dalek's `verify_strict`.
//!
//! The domains are byte literals here because elohim-epr cannot depend on the crates that own
//! them; each names its owning file.

use ed25519_dalek::{Signature as EdSig, VerifyingKey};
use elohim_epr::proof::{self, AgentKeypair};
use elohim_epr::signature::{
    signing_transcript, Multikey, SignatureCheck, SignatureEnvelope, SignatureScheme,
    ED25519_SIGNATURE_LEN,
};
use serde_json::Value;

/// The domain this crate's own test vectors sign under (as `tests/ed25519_strict.rs`).
const TEST_DOMAIN: &[u8] = b"elohim:test:v0:";

/// The fixed seed every per-domain vector signs with.
const SEED7: [u8; 32] = [7u8; 32];
/// The public key of [`SEED7`].
const PK7_HEX: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";

fn unhex(text: &str) -> Vec<u8> {
    hex::decode(text).unwrap()
}

fn flip_bit(bytes: &[u8], index: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[index] ^= 0x01;
    out
}

fn seed7() -> AgentKeypair {
    let kp = AgentKeypair::from_secret(&SEED7).unwrap();
    assert_eq!(hex::encode(kp.public_key_bytes()), PK7_HEX);
    kp
}

/// One raw-path vector: sign, verify, refuse a flipped signature bit and a changed message.
fn assert_raw(label: &str, kp: &AgentKeypair, message: &[u8], sig_hex: &str) {
    let pk = kp.public_key_bytes();
    let sig = proof::sign(kp, message);
    assert_eq!(hex::encode(&sig), sig_hex, "{label}: signature");
    assert!(proof::verify(&pk, message, &sig), "{label}: verifies");
    assert!(
        !proof::verify(&pk, message, &flip_bit(&sig, 0)),
        "{label}: a flipped bit in R is refused"
    );
    assert!(
        !proof::verify(&pk, message, &flip_bit(&sig, 40)),
        "{label}: a flipped bit in S is refused"
    );
    let mut changed = message.to_vec();
    changed.push(0x00);
    assert!(
        !proof::verify(&pk, &changed, &sig),
        "{label}: a changed message is refused"
    );
}

// ---------------------------------------------------------------------------------------------
// 1-2. The brit lane's cross-check vectors (by value; if either differs, stop).
// ---------------------------------------------------------------------------------------------

/// RFC 8032 section 7.1, TEST 1: empty message.
#[test]
fn rfc8032_7_1_test_1() {
    let kp = AgentKeypair::from_secret(&unhex(
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
    ))
    .unwrap();
    assert_eq!(
        hex::encode(kp.public_key_bytes()),
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    );
    assert_raw(
        "rfc8032 test 1",
        &kp,
        b"",
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    );
    // A changed message, said explicitly for the empty one.
    let sig = proof::sign(&kp, b"");
    assert!(!proof::verify(&kp.public_key_bytes(), b"x", &sig));

    // The same key through the envelope (transcript v1 under the test domain, empty body).
    let env = SignatureEnvelope::sign_ed25519(&kp, TEST_DOMAIN, 0, b"");
    assert_eq!(
        hex::encode(&env.sig),
        "a06a91dc42bc017044262039212c634e3b2c5a46af23b701e8e7f80a021b770b0a7f595cd7a1fc965ae92ec754327351c187c693e865bcd2db42832526365802"
    );
    assert_eq!(env.check(TEST_DOMAIN, 0, b""), SignatureCheck::Verified);
}

/// The zero seed over `b"brit"`: the value brit-epr freezes on its side.
#[test]
fn zero_seed_brit() {
    let kp = AgentKeypair::from_secret(&[0u8; 32]).unwrap();
    assert_eq!(
        hex::encode(kp.public_key_bytes()),
        "3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29"
    );
    assert_raw(
        "zero seed brit",
        &kp,
        b"brit",
        "a6008f2a288d506bcdeb6ba903021cb193276aad8ae486d7c3fc9468aebfeb713cb6781f1c015cae0bbc1d72e8acff4df56f7a02535e8f482c107e35e308cd0f",
    );

    let env = SignatureEnvelope::sign_ed25519(&kp, TEST_DOMAIN, 0, b"brit");
    assert_eq!(
        hex::encode(&env.sig),
        "3bc702a9d3c6f52708854881d6df8caa55b2a6baee839d447faedef6e28735d36055578e45969ed395434b910269355e054dcecad516a96f6f6d7d4e49cfd504"
    );
    assert_eq!(env.check(TEST_DOMAIN, 0, b"brit"), SignatureCheck::Verified);
}

// ---------------------------------------------------------------------------------------------
// 3. One fixed-seed vector per signing domain.
// ---------------------------------------------------------------------------------------------

/// A record CID used as the body of every CID-bodied raw kind (any fixed text would do: the point
/// is the bytes).
const BODY_CID: &[u8] = b"bafyreietixh7hduwgh5pg7eubyqvr4kn7hopqwipswdz7necdf3fes6scm";

/// Raw path: `(label, domain prefix, body, message hex, signature hex)`.
type RawVector = (
    &'static str,
    &'static [u8],
    &'static [u8],
    &'static str,
    &'static str,
);

const RAW_VECTORS: &[RawVector] = &[
    (
        // elohim/epr-rea/src/participants.rs ROW_SIGNING_DOMAIN; body = CID of the row body.
        "participant roster row",
        b"elohim:participant-roster-row:v1:",
        BODY_CID,
        "656c6f68696d3a7061727469636970616e742d726f737465722d726f773a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d",
        "5b47c7d3879f211c5483923f29760fff6316bdb96027d99b2d77ba036091570721cf20a092db6b30bc1fdb3aa086bebba44e474de6b7474f7e84b766d3912e06",
    ),
    (
        // elohim/epr-rea/src/actor.rs RECORD_SIGNING_DOMAIN; body = the actor record's CID.
        "actor record signature",
        b"elohim:actor-record-signature:v1:",
        BODY_CID,
        "656c6f68696d3a6163746f722d7265636f72642d7369676e61747572653a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d",
        "e2f5eb7c3059cf121f752c48e272dcd8066bdaf9925784ef1bdb02a5642fa20575029070a29514f4919047c43f0de7ff2b8c96d9ea5d517c071bba7ef7d8b00c",
    ),
    (
        // elohim/eprfs/eprfs-peer/src/head.rs SIGNING_DOMAIN; body = DAG-CBOR bytes ({"seq": 1}).
        "steward channel head",
        b"elohim:steward-channel-head:v1:",
        &[0xa1, 0x63, b's', b'e', b'q', 0x01],
        "656c6f68696d3a737465776172642d6368616e6e656c2d686561643a76313aa16373657101",
        "0142a68085ddaff0a9d0ade649c7325f0b3923fcedf160dd8a4bd3d30a9a7f3e88de71777d2c6f04c5aeebdbf8bafcec8af5163d8c6a717621f23395a442b801",
    ),
    (
        // elohim/eprfs/epr-cli/src/device_key.rs PERSISTENCE_SIGNING_DOMAIN; body = atom CID.
        "device persistence declaration",
        b"elohim:device-persistence-declaration:v1:",
        BODY_CID,
        "656c6f68696d3a6465766963652d70657273697374656e63652d6465636c61726174696f6e3a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d",
        "aabcbdd0fc0bf0b8de4124fcd77c6637b6a6c14753c758607f554981ca882a2218e9c1ba4628330b117113742ad3775f02fc196a5958c912cf4ca9623d3dc800",
    ),
    (
        // elohim/eprfs/epr-cli/src/flow/memory/validation.rs AFFILIATION_SIGNING_DOMAIN.
        "affiliation sponsorship",
        b"elohim:affiliation-sponsorship-signature:v1:",
        BODY_CID,
        "656c6f68696d3a616666696c696174696f6e2d73706f6e736f72736869702d7369676e61747572653a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d",
        "bd96e8855cba0094c9df5eaa48663b632337ca7643d33e50658bcd5591148fb01170deb80a9e0109bf78892a2468bc1d44a77cf09fb0df049e2d5d8f45effa02",
    ),
    (
        // crates/consent-grant/src/consent.rs CONSENT_SIGNING_DOMAIN (verified in verify.rs).
        "device consent",
        b"elohim:device-consent:v1:",
        BODY_CID,
        "656c6f68696d3a6465766963652d636f6e73656e743a76313a626166797265696574697868376864757767683570673765756279717672346b6e37686f70717769707377647a376e65636466336665733673636d",
        "9e8efac2c3d4ba64531aa6669eaa567539db3a62ad9b40cab73108d4a791cbc10ea8259a5f51b2b26abf285f2867396e61857d2a1f6f818a62124d37cb9f3d07",
    ),
    (
        // crates/consent-grant/src/enrollment.rs signed_bytes: the JSON text of a DeviceIntent,
        // no prefix (the domain rides inside the JSON). A fixed JSON text stands in for one.
        "enrollment intent",
        b"",
        br#"{"domain":"elohim:device-enrollment:v1"}"#,
        "7b22646f6d61696e223a22656c6f68696d3a6465766963652d656e726f6c6c6d656e743a7631227d",
        "3353a929c72655e53b35f459e7bcd0f477e5f3970f794dc74576c4ec14753c920e8f7088c593bfe5f833568d60fe91f75f3879fcecbedffa08d4f60b98db8800",
    ),
];

#[test]
fn raw_path_vector_per_domain() {
    let kp = seed7();
    for (label, domain, body, message_hex, sig_hex) in RAW_VECTORS {
        let message = [*domain, *body].concat();
        assert_eq!(
            hex::encode(&message),
            *message_hex,
            "{label}: message bytes"
        );
        assert_raw(label, &kp, &message, sig_hex);
    }
}

/// The fixed body every envelope vector signs: DAG-CBOR `{"body": 1}`.
const ENVELOPE_BODY: &[u8] = &[0xa1, 0x64, b'b', b'o', b'd', b'y', 0x01];

/// Envelope path: `(label, domain, epoch, transcript-v1 hex, signature hex)`.
type EnvelopeVector = (&'static str, &'static [u8], u16, &'static str, &'static str);

const ENVELOPE_VECTORS: &[EnvelopeVector] = &[
    (
        // elohim/epr/src/epr.rs EPR_SIGNATURE_DOMAIN, EPR_SIGNATURE_EPOCH.
        "EPR envelope",
        b"elohim:epr:v1:",
        0,
        "000e656c6f68696d3a6570723a76313a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "beaa3858f506381d03a4dbedb090f27e6a66f53696a0446d16c865467bb051a32c85c32ce4658222dd280da94b4c0570f1586f65fd2bf80ff1f36a456b8b9707",
    ),
    (
        // elohim/elohim-storage/src/p2p/custody_announce.rs CUSTODY_ANNOUNCE_DOMAIN, epoch 0.
        "custody announcement",
        b"elohim:custody-announce:v2:",
        0,
        "001b656c6f68696d3a637573746f64792d616e6e6f756e63653a76323a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "3958db1719470039a83b62f410844bafd4b07559e9df9158e3a6b40ae2f305b762bd703db95d8e935b1f6ee87d3f4117bdab38763541f15f75c4911644a8720a",
    ),
    (
        // elohim/elohim-storage/src/p2p/salvage_gossip.rs SALVAGE_AD_DOMAIN, SALVAGE_AD_EPOCH 0.
        "salvage capacity ad",
        b"elohim:salvage-ad:v2:",
        0,
        "0015656c6f68696d3a73616c766167652d61643a76323a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "b0801390d6a62b39d5d0c0fd7363a19632a78da996a05a3f2bbf89ebcb3476c952d2afee5efcce9979bcc3f0093fc8f7582125842dae2ec49b6c425ecb5a570a",
    ),
    (
        // elohim/elohim-storage/src/p2p/inventory_gossip.rs INVENTORY_DOMAIN, INVENTORY_EPOCH 0.
        "inventory envelope",
        b"elohim:inventory:v2:",
        0,
        "0014656c6f68696d3a696e76656e746f72793a76323a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "dcbd8e9112d2d04a0f3c1d89c50ee1683f02d27a99a084dfd74d7e68c61478a7ea45feca5ba2fd848dadeffe9d12d77c5e4c2a5113b0e1a4dad1d2620372f60e",
    ),
    (
        // elohim/elohim-storage/src/p2p/transport_link.rs TRANSPORT_LINK_DOMAIN, epoch 0 (each
        // of its two signers signs this same transcript form under its own key).
        "transport link",
        b"elohim:transport-link:v1:",
        0,
        "0019656c6f68696d3a7472616e73706f72742d6c696e6b3a76313a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "36c46c94eaaac85974c5bef2819a1cdd11b4ec3d6cb56ed6b222ffe0b46da3612fbfbff1adedc090564244375f87d0deae299dd5403e4ef5d8c91f1bcbcf0d04",
    ),
    (
        // elohim/elohim-storage/src/trust/snapshot.rs SNAPSHOT_SIGNING_DOMAIN,
        // SNAPSHOT_SCHEME_VERSION 2 as the epoch.
        "head-set snapshot proof",
        b"elohim:head-set-snapshot:v2:",
        2,
        "001c656c6f68696d3a686561642d7365742d736e617073686f743a76323a000200000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "20befde26743b70b2f9d55247970096d7ca43a01f62490a32191fccf82eeecc3c289131a5ff86f76dfb95d6486d96695e933a07e14d38ad277d9721472cb2e04",
    ),
    (
        // crates/consent-grant/src/carrier.rs CARRIER_DOMAIN, CARRIER_EPOCH 0.
        "device carrier statement",
        b"elohim:device-carrier:v2:",
        0,
        "0019656c6f68696d3a6465766963652d636172726965723a76323a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22ca164626f647901",
        "4bc98f0449c2ef53162aaacf177bd48f75cf7370305fac0afdc09038238dcb36c43d9e8660f4ca2289ccc9442eb090060f4a30966825f6ae6559742133cb090c",
    ),
];

#[test]
fn envelope_path_vector_per_domain() {
    let kp = seed7();
    let pk = kp.public_key_bytes();
    let key = Multikey::ed25519(&pk);
    for (label, domain, epoch, transcript_hex, sig_hex) in ENVELOPE_VECTORS {
        let transcript = signing_transcript(
            domain,
            *epoch,
            SignatureScheme::Ed25519.code(),
            key.as_bytes(),
            ENVELOPE_BODY,
        )
        .unwrap();
        assert_eq!(
            hex::encode(&transcript),
            *transcript_hex,
            "{label}: transcript"
        );

        let env = SignatureEnvelope::sign_ed25519(&kp, domain, *epoch, ENVELOPE_BODY);
        assert_eq!(hex::encode(&env.sig), *sig_hex, "{label}: signature");
        assert_eq!(
            env.transcript(domain, *epoch, ENVELOPE_BODY).unwrap(),
            transcript,
            "{label}: the envelope's own transcript"
        );
        // The envelope signature is the plain RFC 8032 signature over the transcript bytes.
        assert_eq!(
            hex::encode(proof::sign(&kp, &transcript)),
            *sig_hex,
            "{label}: raw signature over the transcript"
        );

        assert_eq!(
            env.check(domain, *epoch, ENVELOPE_BODY),
            SignatureCheck::Verified,
            "{label}: verifies"
        );
        assert_eq!(
            env.check_for(&key, domain, *epoch, ENVELOPE_BODY),
            SignatureCheck::Verified,
            "{label}: verifies for its signer"
        );

        let sig: [u8; ED25519_SIGNATURE_LEN] = env.sig.clone().try_into().unwrap();
        for index in [0, 40] {
            let flipped: [u8; ED25519_SIGNATURE_LEN] = flip_bit(&sig, index).try_into().unwrap();
            assert_eq!(
                SignatureEnvelope::ed25519(&pk, flipped).check(domain, *epoch, ENVELOPE_BODY),
                SignatureCheck::Invalid,
                "{label}: a flipped signature bit at byte {index} is refused"
            );
        }
        let changed = flip_bit(ENVELOPE_BODY, ENVELOPE_BODY.len() - 1);
        assert_eq!(
            env.check(domain, *epoch, &changed),
            SignatureCheck::Invalid,
            "{label}: a changed body is refused"
        );
        assert_eq!(
            env.check(domain, epoch.wrapping_add(1), ENVELOPE_BODY),
            SignatureCheck::Invalid,
            "{label}: another epoch is refused"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// 4. Edge vectors on BOTH paths.
// ---------------------------------------------------------------------------------------------
//
// Edge classes and which vector covers each:
//
// | class                    | vector                                    | source                 |
// |--------------------------|-------------------------------------------|------------------------|
// | non-canonical S (S + L)  | non-canonical-s                           | ed25519_strict.json    |
// | small-order R            | small-order-r-cofactored-only,            | ed25519_strict.json    |
// |                          | small-order-r-equation-holds              |                        |
// | small-order public key   | small-order-a-identity (A = identity)     | ed25519_strict.json    |
// | non-canonical R encoding | non-canonical-r-identity (below)          | constructed here       |
// | all-zero public key      | all-zero-public-key (below)               | constructed here       |
// | non-canonical A, large   | non-canonical-a-y3 (below)                | constructed here       |
// | mixed torsion            | mixed-torsion-a, -a-k-multiple-of-8, -r   | ed25519_strict.json    |
//
// Every message is the vector's transcript-v1 bytes under TEST_DOMAIN, epoch 0, scheme 0: the
// envelope checks it strictly, the raw path verifies those same bytes as its message.

/// Today's answers for `tests/vectors/ed25519_strict.json`, in file order:
/// `(label, verify_strict, plain proof::verify)`.
///
/// The third column is the raw path, [`proof::verify`]. Frozen on plain `verify`, it ACCEPTED
/// the two cells marked below; the RUSTSEC-2026-0620 follow-up moved the raw path to
/// `verify_strict`, which refuses them (as libsodium does), so they now read `false`. No other
/// cell, and no vector byte, moved.
const SHARED_EDGE_ANSWERS: &[(&str, bool, bool)] = &[
    ("valid-torsion-free", true, true),
    ("non-canonical-s", false, false),
    ("small-order-r-cofactored-only", false, false),
    // Raw path: ACCEPT when frozen, reject since the follow-up.
    ("small-order-r-equation-holds", false, false),
    // Raw path: ACCEPT when frozen, reject since the follow-up.
    ("small-order-a-identity", false, false),
    ("mixed-torsion-a", false, false),
    ("mixed-torsion-a-k-multiple-of-8", true, true),
    ("mixed-torsion-r", false, false),
];

/// `(label, public key, body, transcript, signature, verify_strict, plain proof::verify)`, hex.
type ConstructedEdge = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
);

/// Vectors built for the classes the shared file lacks.
///
/// - `non-canonical-r-identity`: A = a·B for seed [7; 32]; R is encoded as y = p + 1
///   (`ee ff … ff 7f`), a non-canonical encoding of the identity; k = SHA-512(R ‖ A ‖ M) mod L
///   over those R bytes, S = k·a mod L. As points [S]B − [k]A = identity = R, so a verifier that
///   compared decoded points without a small-order check would accept; dalek compares the
///   canonical re-encoding (`01 00 … 00`) with R's bytes.
/// - `all-zero-public-key`: A = 32 zero bytes, which decodes to (√−1, 0), a point of order 4;
///   R = identity, S = 0; the body's last byte was searched (0x06 is the first) so that 4 | k,
///   which makes [S]B − [k]A = identity = R hold uncofactored.
///
/// - `non-canonical-a-y3` (added after the RUSTSEC-2026-0620 batch, beside the rows above,
///   which are unchanged): A is encoded as y = p + 3 (`f0 ff … ff 7f`), a non-canonical encoding
///   of the point with y = 3, sign bit clear. That point lies on the curve and is NOT of small
///   order (it has a torsion component, so it is not torsion-free either); y = p + 2 is no
///   point, so p + 3 is the first such encoding. dalek decodes it and `verify_strict` does not
///   refuse it at the key; libsodium refuses it before any arithmetic (`ge25519_is_canonical` in
///   `open.c`), and since that follow-up so does the raw path ([`proof::verify`], its new
///   canonical-y check). The signature is seed [7; 32]'s RFC 8032 signature over the
///   transcript: nobody holds the discrete log of that point, so no signature verifies under
///   this A on any path, and every column reads reject. What the class asserts beyond that is
///   that the raw path now refuses it at the key, as libsodium does.
///
/// Both were built with a pure-Python Edwards25519 model (field and group law from RFC 8032
/// section 5.1), which first re-verified `valid-torsion-free` from the shared file.
/// `non-canonical-a-y3` was built with the same model, which also signed for seed [7; 32] (and
/// matched that seed's public key) and found y = 2 to be no curve point.
const CONSTRUCTED_EDGE_VECTORS: &[ConstructedEdge] = &[
    (
        "non-canonical-r-identity",
        PK7_HEX,
        "61626304",
        "000f656c6f68696d3a746573743a76303a000000000022ed01ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c61626304",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7ff35f773357540ec300c0b59d7c9a89d8067f9ae56f9d86340672c6cef40a3d0a",
        false,
        false,
    ),
    (
        "all-zero-public-key",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "61626306",
        "000f656c6f68696d3a746573743a76303a000000000022ed01000000000000000000000000000000000000000000000000000000000000000061626306",
        "01000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        false,
        // Raw path: ACCEPT when frozen on plain `verify`, reject since the RUSTSEC-2026-0620
        // follow-up moved it to `verify_strict`.
        false,
    ),
    (
        "non-canonical-a-y3",
        "f0ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "61626307",
        "000f656c6f68696d3a746573743a76303a000000000022ed01f0ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f61626307",
        "7ca8c1213de712069e2e6f50c553f579dca40f6cdd88bcae16f71183f11d85885ac187329e8091fbd1e5738c8a8df6258e3a70c22d28c2824ec0d157df81e10e",
        false,
        false,
    ),
];

/// Check one edge vector on both paths against today's literal answers.
fn assert_edge(
    label: &str,
    pk: [u8; 32],
    body: &[u8],
    transcript: &[u8],
    sig: [u8; ED25519_SIGNATURE_LEN],
    strict: bool,
    plain: bool,
) {
    let framed =
        signing_transcript(TEST_DOMAIN, 0, 0, Multikey::ed25519(&pk).as_bytes(), body).unwrap();
    assert_eq!(framed, transcript, "{label}: transcript");

    let dalek_strict = VerifyingKey::from_bytes(&pk)
        .map(|vk| {
            vk.verify_strict(transcript, &EdSig::from_bytes(&sig))
                .is_ok()
        })
        .unwrap_or(false);
    assert_eq!(dalek_strict, strict, "{label}: verify_strict");

    let check = SignatureEnvelope::ed25519(&pk, sig).check(TEST_DOMAIN, 0, body);
    let expected = if strict {
        SignatureCheck::Verified
    } else {
        SignatureCheck::Invalid
    };
    assert_eq!(check, expected, "{label}: SignatureEnvelope::check");

    assert_eq!(
        proof::verify(&pk, transcript, &sig),
        plain,
        "{label}: plain proof::verify"
    );
}

#[test]
fn shared_edge_vectors_answer_on_both_paths() {
    let vectors: Vec<Value> =
        serde_json::from_str(include_str!("vectors/ed25519_strict.json")).unwrap();
    assert_eq!(vectors.len(), SHARED_EDGE_ANSWERS.len());
    for (v, (label, strict, plain)) in vectors.iter().zip(SHARED_EDGE_ANSWERS) {
        assert_eq!(v["label"].as_str().unwrap(), *label);
        // The file's own expectation agrees with the strict literal here.
        assert_eq!(
            v["strict"].as_str().unwrap() == "accept",
            *strict,
            "{label}"
        );
        assert_edge(
            label,
            unhex(v["public_key_hex"].as_str().unwrap())
                .try_into()
                .unwrap(),
            &unhex(v["body_hex"].as_str().unwrap()),
            &unhex(v["transcript_hex"].as_str().unwrap()),
            unhex(v["signature_hex"].as_str().unwrap())
                .try_into()
                .unwrap(),
            *strict,
            *plain,
        );
    }
}

#[test]
fn constructed_edge_vectors_answer_on_both_paths() {
    for (label, pk, body, transcript, sig, strict, plain) in CONSTRUCTED_EDGE_VECTORS {
        assert_edge(
            label,
            unhex(pk).try_into().unwrap(),
            &unhex(body),
            &unhex(transcript),
            unhex(sig).try_into().unwrap(),
            *strict,
            *plain,
        );
    }
}

/// The two encodings the constructed vectors rest on, stated by value.
#[test]
fn constructed_edge_encodings_are_what_they_claim() {
    // y = p + 1 = 2^255 − 18, little-endian, sign bit clear.
    let r = &unhex(CONSTRUCTED_EDGE_VECTORS[0].4)[..32];
    let mut p_plus_1 = [0xffu8; 32];
    p_plus_1[0] = 0xee;
    p_plus_1[31] = 0x7f;
    assert_eq!(r, p_plus_1);
    // Every byte zero, and the key decodes (dalek 2.2.0 refuses no small-order key at decode).
    let zero = [0u8; 32];
    assert_eq!(unhex(CONSTRUCTED_EDGE_VECTORS[1].1), zero);
    assert!(VerifyingKey::from_bytes(&zero).is_ok());
}

/// The non-canonical public key class, stated by value: `f0 ff … ff 7f` is y = p + 3; dalek
/// decodes it, to a point that is not of small order, so `verify_strict` would go on to the
/// equation; libsodium's `ge25519_is_canonical` refuses it, and so do `proof::weak_public_key`
/// (where keys enter) and the raw path's canonical-y check (where signatures are read).
#[test]
fn non_canonical_public_key_is_refused_at_the_key_as_libsodium_does() {
    let (label, pk, _, _, sig, _, _) = CONSTRUCTED_EDGE_VECTORS[2];
    assert_eq!(label, "non-canonical-a-y3");
    let pk: [u8; 32] = unhex(pk).try_into().unwrap();
    let mut p_plus_3 = [0xffu8; 32];
    p_plus_3[0] = 0xf0;
    p_plus_3[31] = 0x7f;
    assert_eq!(pk, p_plus_3);
    let vk = VerifyingKey::from_bytes(&pk).expect("dalek decodes a non-canonical y");
    assert!(!vk.is_weak(), "the point is not of small order");
    assert!(proof::weak_public_key(&pk), "refused where keys enter");
    // The signature is seed 7's: it verifies under seed 7's key over the same bytes, and under
    // the non-canonical A on no path.
    let transcript = unhex(CONSTRUCTED_EDGE_VECTORS[2].3);
    let sig = unhex(sig);
    assert_eq!(proof::sign(&seed7(), &transcript), sig);
    assert!(!proof::verify(&pk, &transcript, &sig));
}
