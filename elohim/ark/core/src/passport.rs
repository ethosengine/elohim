//! Live runtime-passport records for a berth and its processes.

use serde::{Deserialize, Serialize};

use crate::RestartVerdict;

/// Record kind carried by every S0 runtime passport.
pub const PASSPORT_KIND: &str = "runtime-passport";

/// Effective enforcement tier observed for a process.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::LimitSource`]: that says where a
/// limit's NUMBER came from (declared at this scope, or folded from the parts), while this says
/// who is actually ENFORCING it — orthogonal questions that would silently merge if shared.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveTier {
    /// Limits enforced directly by the host.
    Enforced,
    /// Limits bounded by rlimit plus nice, with no cgroup (spec §4).
    Bounded,
    /// Enforcement delegated to another runtime.
    Delegated,
    /// Limits intrinsic to the execution environment.
    Intrinsic,
    /// No effective limit tier is available in S0.
    #[default]
    None,
    /// A tier this build does not know (a newer writer's): read as the lowest, never as an
    /// unreadable passport.
    #[serde(other)]
    Unknown,
}

/// Current runtime facts about one declared process.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct ProcessPassport {
    /// Process name from the runtime manifest.
    pub name: String,
    /// Hash of the artifact actually started.
    pub artifact_sha256: String,
    /// Resolved local artifact path.
    pub artifact_path: String,
    /// Current operating-system process identifier.
    pub pid: Option<u32>,
    /// Wall-clock start time for the current child.
    pub started_at_epoch_ms: Option<u64>,
    /// Whether the current child completed its readiness ladder.
    pub ready: bool,
    /// Effective resource-enforcement tier.
    pub effective_tier: EffectiveTier,
    /// Deaths currently retained in the policy window.
    pub deaths_in_window: u32,
    /// What the bounding driver achieved for this child: per resource how it holds, and why no
    /// leaf when there is none. Kinds, enforcers and tiers only, never a path. Absent when no
    /// bound was declared or no bounding driver ran, so every historical passport keeps its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforcement: Option<crate::enforce::Enforcement>,
    /// Set when this child was shed under memory pressure in this incarnation; it is not started
    /// again until the ark restarts. Kinds and figures only. Absent otherwise, so every
    /// historical passport keeps its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shed: Option<crate::shed::ShedRecord>,
}

/// Observed follow mode and the release this runtime actually applied.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowPassport {
    /// Channel being watched.
    pub channel: String,
    /// Observed participation mode.
    pub mode: crate::declaration::FollowMode,
    /// Applied release identity; null means no application observed.
    pub applied_release: Option<String>,
}

/// Observed executable release, independent of any running session's pin.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolPassport {
    /// Registry tool name.
    pub tool: String,
    /// Verified local current release; null means unknown or unavailable.
    pub applied_release: Option<String>,
}

/// Current live projection of one berth and all of its processes.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::Process`]: a VF process groups
/// events by a conversion it ran, while a passport says what is true *now* and is overwritten
/// in place. Projecting it would mint one atom per refresh, all addressing the same fact.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct Passport {
    /// Runtime-passport schema version.
    pub schema: u32,
    /// Record kind; S0 passports carry `runtime-passport`.
    pub kind: String,
    /// CID string of the runtime manifest occupying the berth.
    pub manifest: String,
    /// Agent CID string, once identity is available.
    pub node: Option<String>,
    /// Monotonic berth incarnation.
    pub incarnation: u64,
    /// Version of the ark producing this passport.
    pub ark_version: String,
    /// Live process projections.
    pub processes: Vec<ProcessPassport>,
    /// Channels observed by the runtime's adoption controller.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<FollowPassport>,
    /// Tools observed in local custody.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolPassport>,
    /// Most recent restart-policy verdict.
    pub last_verdict: Option<RestartVerdict>,
    /// Wall-clock time of the latest update.
    pub updated_at_epoch_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The achieved side keeps its tolerance: a tier a newer writer recorded reads as Unknown,
    /// never as an unreadable passport.
    #[test]
    fn a_passport_with_a_tier_this_build_does_not_know_still_reads() {
        let tier: EffectiveTier = serde_json::from_str(r#""sealed""#).unwrap();
        assert_eq!(tier, EffectiveTier::Unknown);
        let process: ProcessPassport = serde_json::from_value(serde_json::json!({
            "name": "child",
            "artifact_sha256": "0".repeat(64),
            "artifact_path": "/bin/true",
            "pid": null,
            "started_at_epoch_ms": null,
            "ready": false,
            "effective_tier": "sealed",
            "deaths_in_window": 0
        }))
        .unwrap();
        assert_eq!(process.effective_tier, EffectiveTier::Unknown);
    }

    #[test]
    fn passport_json_kind_is_runtime_passport() {
        let passport = Passport {
            schema: 1,
            kind: PASSPORT_KIND.to_string(),
            manifest: "bafy-manifest".to_string(),
            node: None,
            incarnation: 1,
            ark_version: "0.1.0".to_string(),
            processes: Vec::new(),
            follows: Vec::new(),
            tools: Vec::new(),
            last_verdict: None,
            updated_at_epoch_ms: 1_000,
        };

        let json = serde_json::to_value(passport).unwrap();
        // The LITERAL, not the const: the wire string is the contract, and asserting the const
        // against itself would let a rename of `PASSPORT_KIND`'s value pass silently.
        assert_eq!(json["kind"], "runtime-passport");
        assert_eq!(PASSPORT_KIND, "runtime-passport");
    }
}

/// The adoption observation shared by device and storage views. Rebuilt, never authoritative.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeObservation {
    /// Channels watched by the reporting runtime.
    pub follows: Vec<FollowPassport>,
    /// Tools currently applied to local custody.
    pub tools: Vec<ToolPassport>,
}
