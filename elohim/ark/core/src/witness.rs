//! Content-addressed child-death witnesses and their incidents.

use elohim_compute::Refusal;
use elohim_epr_rea::AlgedonicEvidence;
use serde::{Deserialize, Serialize};

use crate::{exit::ExitClass, GiveUpReason, Intent, Passport, ProcessSample, RestartVerdict};

/// Record kind carried by every S0 death witness.
pub const WITNESS_KIND: &str = "death-witness";

/// A content-addressed account of one observed child death.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct DeathWitness {
    /// Death-witness schema version.
    pub schema: u32,
    /// Record kind; every S0 witness carries [`WITNESS_KIND`].
    pub kind: String,
    /// CID string of the incident containing this death.
    pub incident: String,
    /// Name of the child process.
    pub process: String,
    /// Berth incarnation in which the child died.
    pub incarnation: u64,
    /// Operating-system process identifier of the child.
    pub pid: u32,
    /// SHA-256 digest of the artifact actually started.
    pub artifact_sha256: String,
    /// Resolved local path of the artifact actually started.
    pub artifact_path: String,
    /// Child start time.
    pub started_at_epoch_ms: u64,
    /// Child death time.
    pub died_at_epoch_ms: u64,
    /// Observed child uptime.
    pub uptime_ms: u64,
    /// Normalized termination cause.
    pub exit: ExitClass,
    /// Retained standard-error tail, oldest first.
    pub last_stderr: Vec<String>,
    /// Retained standard-output tail, oldest first.
    pub last_stdout: Vec<String>,
    /// Best-effort resource measurements at death.
    pub sample: Option<ProcessSample>,
    /// Ark's last recorded decision about the child.
    pub last_intent: Option<Intent>,
    /// Berth passport as it stood at death.
    pub passport: Passport,
    /// Restart decision, filled after the write-ahead witness is durable.
    pub verdict: Option<RestartVerdict>,
    /// Refusal paired with a give-up verdict, including the honored limit owner.
    pub refusal: Option<Refusal>,
    /// CID string of the commitment bounding this runtime, once one is minted (S1).
    ///
    /// Additive by construction: absent under S0 manifest policy, and skipped when absent, so
    /// every witness this crate has ever addressed keeps its CID. S1 filling it mints a
    /// different address for a strictly larger claim, which is what an address is for —
    /// pinned by `an_s0_witness_keeps_its_pre_bounded_by_cid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounded_by: Option<String>,
    /// Algedonic breach evidence, when this death crossed a bound a commitment declared.
    ///
    /// `None` under manifest policy — a manifest default is the operator's line, not a promise,
    /// so there is nothing for pain to be evidence against ([`crate::rea::RestartGrant::pain`]).
    /// Honest absence, never a zero. Same additive discipline as [`Self::bounded_by`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pain: Option<AlgedonicEvidence>,
    /// What the child's own cgroup leaf counted over its life: a kill for its bound (then `exit`
    /// is [`ExitClass::OomKilled`]), out-of-memory kills inside the leaf, forks refused at its
    /// process ceiling. Same additive discipline as [`Self::bounded_by`]: absent when nothing
    /// was counted or the child had no leaf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breach: Option<crate::enforce::Breach>,
    /// That this death was a shed under memory pressure, and on what reading: kinds and figures
    /// only. Same additive discipline as [`Self::bounded_by`]: absent for every other death, so
    /// older readers and every historical witness keep their bytes and their CID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shed: Option<crate::shed::ShedRecord>,
}

/// Encoding failure while deriving a witness's canonical identity.
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum WitnessError {
    /// Canonical dag-cbor encoding failed.
    #[error("witness encoding: {0}")]
    Encode(String),
}

impl DeathWitness {
    /// Encodes the entire witness as canonical dag-cbor bytes.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, WitnessError> {
        serde_ipld_dagcbor::to_vec(self).map_err(|error| WitnessError::Encode(error.to_string()))
    }

    /// Computes the CID string of the entire canonical witness.
    pub fn cid(&self) -> Result<String, WitnessError> {
        Ok(elohim_epr::cid::compute_cid(&self.canonical_bytes()?).to_string())
    }
}

/// An incident joining one or more deaths until readiness, give-up, or stop.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct Incident {
    /// Content-derived incident CID string.
    pub id: String,
    /// Process whose deaths belong to the incident.
    pub process: String,
    /// Wall-clock time at which the incident opened.
    pub opened_at_epoch_ms: u64,
    /// Berth incarnation at incident open.
    pub incarnation_at_open: u64,
    /// Witness CID strings in observation order.
    pub witnesses: Vec<String>,
    /// CIDs of restart intents or witnesses that re-spawned the child, in append order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restarts: Vec<String>,
    /// Terminal incident outcome, when closed.
    pub closed: Option<IncidentClose>,
}

/// The terminal outcome of an incident.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum IncidentClose {
    /// The process recovered and completed readiness again.
    ReadyAgain { at_epoch_ms: u64 },
    /// Restart policy permanently gave up.
    GaveUp {
        at_epoch_ms: u64,
        reason: GiveUpReason,
    },
    /// The process was intentionally stopped.
    Stopped { at_epoch_ms: u64 },
}

impl Incident {
    /// Opens an incident whose identity is derived from process, time, and incarnation.
    pub fn open(process: &str, at_epoch_ms: u64, incarnation: u64) -> Self {
        let identity = (process, at_epoch_ms, incarnation);
        let bytes = serde_ipld_dagcbor::to_vec(&identity)
            .expect("an incident identity tuple always has a dag-cbor representation");
        let id = elohim_epr::cid::compute_cid(&bytes).to_string();
        Self {
            id,
            process: process.to_string(),
            opened_at_epoch_ms: at_epoch_ms,
            incarnation_at_open: incarnation,
            witnesses: Vec::new(),
            restarts: Vec::new(),
            closed: None,
        }
    }

    /// Returns true until a terminal outcome is recorded.
    pub fn is_open(&self) -> bool {
        self.closed.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EffectiveTier, ExitClass, Intent, IntentAction, Passport, ProcessPassport, ProcessSample,
        RestartVerdict, PASSPORT_KIND,
    };
    use elohim_compute::{LimitOwner, Refusal};
    use elohim_epr_rea::AlgedonicEvidence;

    fn passport() -> Passport {
        Passport {
            schema: 1,
            kind: PASSPORT_KIND.to_string(),
            manifest: "bafy-manifest".to_string(),
            node: Some("bafy-node".to_string()),
            incarnation: 3,
            ark_version: "0.1.0".to_string(),
            processes: vec![ProcessPassport {
                name: "conductor".to_string(),
                artifact_sha256: "ab".repeat(32),
                artifact_path: "/opt/elohim/conductor".to_string(),
                pid: Some(42),
                started_at_epoch_ms: Some(1_000),
                ready: true,
                effective_tier: EffectiveTier::None,
                deaths_in_window: 1,
                enforcement: None,
                shed: None,
            }],
            follows: Vec::new(),
            tools: Vec::new(),
            last_verdict: Some(RestartVerdict::Restart {
                after_s: 2,
                attempt: 1,
            }),
            updated_at_epoch_ms: 2_000,
        }
    }

    fn witness() -> DeathWitness {
        DeathWitness {
            schema: 1,
            kind: WITNESS_KIND.to_string(),
            incident: "bafy-incident".to_string(),
            process: "conductor".to_string(),
            incarnation: 3,
            pid: 42,
            artifact_sha256: "ab".repeat(32),
            artifact_path: "/opt/elohim/conductor".to_string(),
            started_at_epoch_ms: 1_000,
            died_at_epoch_ms: 2_000,
            uptime_ms: 1_000,
            exit: ExitClass::Signaled {
                signal: 9,
                core_dumped: false,
            },
            last_stderr: vec!["fatal".to_string()],
            last_stdout: vec!["ready".to_string()],
            sample: Some(ProcessSample {
                max_rss_bytes: Some(1024),
                rss_bytes: Some(512),
                user_us: Some(10),
                system_us: Some(20),
                fds: Some(3),
                threads: Some(4),
                io_read_bytes: Some(5),
                io_write_bytes: Some(6),
                oom_score_adj: Some(0),
            }),
            last_intent: Some(Intent {
                at_epoch_ms: 900,
                incarnation: 3,
                process: "conductor".to_string(),
                action: IntentAction::Spawn,
                reason: "initial start".to_string(),
            }),
            passport: passport(),
            verdict: Some(RestartVerdict::Stop),
            refusal: Some(Refusal::gate(
                LimitOwner::Commitment,
                "same-cause",
                "commitment restart limit reached",
            )),
            bounded_by: None,
            pain: None,
            breach: None,
            shed: None,
        }
    }

    /// The CID of [`witness`] as it stood at commit 0200ff77c, BEFORE `bounded_by` and `pain`
    /// existed. A witness that declares neither must still address to this exact string:
    /// S1 filling the fields may mint new addresses, but it must not RE-address the S0
    /// witnesses already written to peers' spools.
    const S0_WITNESS_CID: &str = "bafyreicfzyknnynxmbuarajrdrpjhe6chhjt6yi2suewf54b7n2d5u32mq";

    #[test]
    fn witness_cid_changes_when_any_field_changes_and_is_stable_otherwise() {
        let original = witness();
        let original_cid = original.cid().unwrap();
        let independently_constructed = witness();
        assert_eq!(original_cid, independently_constructed.cid().unwrap());

        let decoded: DeathWitness =
            serde_ipld_dagcbor::from_slice(&original.canonical_bytes().unwrap()).unwrap();
        assert_eq!(original_cid, decoded.cid().unwrap());

        macro_rules! assert_field_changes_cid {
            ($field:ident, $value:expr) => {{
                let mut changed = original.clone();
                changed.$field = $value;
                assert_ne!(
                    original_cid,
                    changed.cid().unwrap(),
                    "changing {} must change the witness CID",
                    stringify!($field)
                );
            }};
        }

        assert_field_changes_cid!(schema, 2);
        assert_field_changes_cid!(kind, "other-kind".to_string());
        assert_field_changes_cid!(incident, "bafy-other-incident".to_string());
        assert_field_changes_cid!(process, "storage".to_string());
        assert_field_changes_cid!(incarnation, 4);
        assert_field_changes_cid!(pid, 43);
        assert_field_changes_cid!(artifact_sha256, "cd".repeat(32));
        assert_field_changes_cid!(artifact_path, "/opt/elohim/other".to_string());
        assert_field_changes_cid!(started_at_epoch_ms, 1_001);
        assert_field_changes_cid!(died_at_epoch_ms, 2_001);
        assert_field_changes_cid!(uptime_ms, 1_001);
        assert_field_changes_cid!(exit, ExitClass::Exited { code: 1 });
        assert_field_changes_cid!(last_stderr, vec!["different".to_string()]);
        assert_field_changes_cid!(last_stdout, vec!["different".to_string()]);
        assert_field_changes_cid!(sample, None);
        assert_field_changes_cid!(last_intent, None);
        let mut changed_passport = original.passport.clone();
        changed_passport.updated_at_epoch_ms += 1;
        assert_field_changes_cid!(passport, changed_passport);
        assert_field_changes_cid!(verdict, None);
        assert_field_changes_cid!(refusal, None);
        assert_field_changes_cid!(bounded_by, Some("bafy-commitment".to_string()));
        assert_field_changes_cid!(
            pain,
            Some(AlgedonicEvidence::Breach {
                stock: 3.0,
                limit: 3.0,
                bound_ref: "bafy-commitment".to_string(),
            })
        );
    }

    #[test]
    fn an_s0_witness_keeps_its_pre_bounded_by_cid() {
        let witness = witness();

        assert_eq!(witness.bounded_by, None);
        assert_eq!(witness.pain, None);
        assert_eq!(
            witness.cid().unwrap(),
            S0_WITNESS_CID,
            "adding two skipped optionals must not re-address a single S0 witness"
        );

        // Skipped means the keys are not on the wire at all — a present-but-null field would
        // encode differently and move the address.
        let json = serde_json::to_value(&witness).unwrap();
        assert!(json.get("bounded_by").is_none());
        assert!(json.get("pain").is_none());

        // And the write-ahead shape (no verdict, no refusal) decodes back through dag-cbor.
        let decoded: DeathWitness =
            serde_ipld_dagcbor::from_slice(&witness.canonical_bytes().unwrap()).unwrap();
        assert_eq!(decoded, witness);
    }

    /// A witness whose passport carries an enforcement record, as stored before a withdrawal could
    /// be recorded. Built from JSON so it reads the stored shape, not today's struct.
    fn enforced_witness() -> DeathWitness {
        let mut witness = witness();
        witness.passport.processes[0].enforcement = Some(
            serde_json::from_str(
                r#"{
                    "tier": "enforced",
                    "confinement": "cooperative",
                    "resources": [{"resource": "memory", "declared": 33554432,
                                   "applied": {"by": "leaf"}}],
                    "leaf": true,
                    "refused_below": "enforced"
                }"#,
            )
            .unwrap(),
        );
        witness
    }

    /// The address of [`enforced_witness`], computed before the withdrawal field existed.
    const ENFORCED_WITNESS_CID: &str =
        "bafyreicz2fqbi7m2vuzs6vrmus67nvvkt2svvppn2c3sfd2ceh2s4gm6vy";

    /// BB5: the enforcement record gained an optional withdrawal; a record without one keeps its
    /// address, and its serialized form carries no `withdrawn` key.
    #[test]
    fn an_enforced_witness_keeps_its_cid_with_no_withdrawal() {
        let witness = enforced_witness();
        assert_eq!(witness.cid().unwrap(), ENFORCED_WITNESS_CID);
        let json = serde_json::to_value(&witness).unwrap();
        assert!(json["passport"]["processes"][0]["enforcement"]
            .get("withdrawn")
            .is_none());
    }

    #[test]
    fn an_s0_witness_keeps_its_cid_with_shed_absent() {
        let witness = witness();
        assert_eq!(witness.shed, None);
        assert!(witness.passport.processes.iter().all(|p| p.shed.is_none()));
        assert_eq!(
            witness.cid().unwrap(),
            S0_WITNESS_CID,
            "an absent shed must not re-address a single S0 witness"
        );
        let json = serde_json::to_value(&witness).unwrap();
        assert!(json.get("shed").is_none());
        assert!(json["passport"]["processes"][0].get("shed").is_none());

        // A shed witness is a new address, and round-trips through dag-cbor.
        let mut shed = witness.clone();
        shed.shed = Some(crate::shed::ShedRecord {
            readings: None,
            incomplete: None,
            band: crate::shed::Band::High,
            rung: 0,
            committed_bytes: 420 << 20,
            limit_bytes: 512 << 20,
            holder: crate::shed::LimitHolder::ServiceManager,
            at_epoch_ms: 1_500,
            leaf: None,
        });
        shed.passport.processes[0].shed = shed.shed;
        let decoded: DeathWitness =
            serde_ipld_dagcbor::from_slice(&shed.canonical_bytes().unwrap()).unwrap();
        assert_eq!(decoded, shed);
        assert_ne!(decoded.cid().unwrap(), S0_WITNESS_CID);
        // An older witness, written before the field existed, still reads.
        let older: DeathWitness =
            serde_ipld_dagcbor::from_slice(&witness.canonical_bytes().unwrap()).unwrap();
        assert_eq!(older.shed, None);
    }

    #[test]
    fn a_bounded_witness_round_trips_its_pain_through_dag_cbor() {
        let mut bounded = witness();
        bounded.bounded_by = Some("bafy-commitment".to_string());
        bounded.pain = Some(AlgedonicEvidence::Breach {
            stock: 6.0,
            limit: 5.0,
            bound_ref: "bafy-commitment".to_string(),
        });

        let decoded: DeathWitness =
            serde_ipld_dagcbor::from_slice(&bounded.canonical_bytes().unwrap()).unwrap();

        assert_eq!(decoded, bounded);
        assert_ne!(decoded.cid().unwrap(), S0_WITNESS_CID);

        let json = serde_json::to_value(&bounded).unwrap();
        assert_eq!(json["bounded_by"], "bafy-commitment");
        assert_eq!(json["pain"]["bound_ref"], "bafy-commitment");
    }

    #[test]
    fn witness_json_carries_kind_death_witness_and_tagged_exit() {
        let json = serde_json::to_value(witness()).unwrap();

        assert_eq!(json["kind"], "death-witness");
        assert_eq!(json["exit"]["class"], "signaled");
        assert_eq!(json["exit"]["signal"], 9);
        assert_eq!(json["exit"]["core_dumped"], false);
        assert_eq!(json["refusal"]["limit_owner"], "commitment");
    }

    #[test]
    fn incident_id_is_content_derived() {
        let incident = Incident::open("conductor", 1_000, 3);
        let bytes = serde_ipld_dagcbor::to_vec(&("conductor", 1_000_u64, 3_u64)).unwrap();
        let expected = elohim_epr::cid::compute_cid(&bytes).to_string();

        assert_eq!(
            incident.id, "bafyreickvkio4hpowc7uf5dcarrknwj5cnz7iz4krhxfdperifgfjhr4pm",
            "adding skipped incident fields must not move the pre-change identity"
        );
        assert_eq!(incident.id, expected);
        assert!(incident.restarts.is_empty());
        let legacy_shape = serde_json::to_value(&incident).unwrap();
        assert!(legacy_shape.get("restarts").is_none());
        assert_eq!(
            serde_json::from_value::<Incident>(legacy_shape).unwrap(),
            incident
        );
        assert_eq!(incident, Incident::open("conductor", 1_000, 3));
        assert_ne!(incident.id, Incident::open("storage", 1_000, 3).id);
        assert_ne!(incident.id, Incident::open("conductor", 1_001, 3).id);
        assert_ne!(incident.id, Incident::open("conductor", 1_000, 4).id);
        assert!(incident.is_open());
    }

    #[test]
    fn gave_up_incident_is_closed_with_pinned_wire_shape() {
        let mut closed = Incident::open("conductor", 1_000, 3);
        closed.closed = Some(IncidentClose::GaveUp {
            at_epoch_ms: 2_000,
            reason: GiveUpReason::PolicyTemporary,
        });

        assert!(!closed.is_open());
        let json = serde_json::to_value(closed).unwrap();
        assert!(json["closed"]["gave_up"].is_object());
    }
}
