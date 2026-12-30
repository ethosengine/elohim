//! Selection changes order alone. No participant data is persisted by this read.
use super::{FlowError, FlowResult, Query};
use crate::flow::{body_cid, concerns};
use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde_json::{json, Value};
use std::path::Path;

const METHOD: &str =
    include_str!("../../../../../../.epr-meta/elohim/algorithms/planning-focus.json");
const POLICY: &str = include_str!("../../../../../../.epr-meta/elohim/planning-pilots.json");

fn expiry(policy: &Value, path: &str) -> Option<u64> {
    match policy.get("expiresUnixByPlan") {
        None => policy["expiresUnix"].as_u64(),
        Some(overrides) => overrides
            .as_object()?
            .get(path)
            .unwrap_or(&policy["expiresUnix"])
            .as_u64(),
    }
}

fn allowed(policy: &Value, path: &str, now: u64) -> bool {
    policy["method"] == "planning-focus"
        && policy["pilots"][path].is_string()
        && expiry(policy, path).is_some_and(|expiry| now < expiry)
}

pub(super) fn authority(root: &Path, path: &str, q: &Query, now: u64) -> FlowResult<Value> {
    let name = q.perspective.as_deref().unwrap_or("declaration");
    if name == "declaration" {
        return Ok(
            json!({"perspective":name,"methodCid":body_cid("declaration@1").to_string(),"authorityCid":body_cid("public declaration order@1").to_string(),"authority":"local declaration read"}),
        );
    }
    let policy: Value = serde_json::from_str(POLICY)?;
    // A checkout cannot broaden the binary's grant or silently substitute a method.
    if !allowed(&policy, path, now)
        || [
            (".epr-meta/elohim/algorithms/planning-focus.json", METHOD),
            (".epr-meta/elohim/planning-pilots.json", POLICY),
        ]
        .iter()
        .any(|(file, expected)| {
            std::fs::read_to_string(root.join(file)).as_deref().ok() != Some(*expected)
        })
    {
        return Err(FlowError::Unavailable(
            "focus method absent, changed, expired or outside pilot authority".into(),
        ));
    }
    Ok(
        json!({"perspective":name,"methodCid":body_cid(METHOD).to_string(),"authorityCid":body_cid(POLICY).to_string(),
        "authority":policy["authority"],"expiresUnix":expiry(&policy, path),"pilot":policy["pilots"][path],
        "role":q.role,"capability":q.capability,"freshness":"Local ledger at read time. Only current disclosed team offers count. Missing signals remain unknown."}),
    )
}

pub(super) fn rank(
    q: &Query,
    rows: &mut [Value],
    records: &[(Cid, FlowRecord)],
    links: &[String],
) -> FlowResult<()> {
    if q.perspective.as_deref() != Some("focus") {
        if q.perspective.is_none() {
            rows.sort_by_key(|r| r["action"] == "accepted");
        }
        return Ok(());
    }
    let method: Value = serde_json::from_str(METHOD)?;
    let corrections = concerns::corrections_from_records(records, None)?;
    let cutoff = chrono::Utc::now() - chrono::Duration::days(30);
    for row in rows.iter_mut() {
        let address = super::string(&row["address"]);
        let habit = address.split('/').next().unwrap_or_default();
        let recent=records.iter().rev().any(|(_,record)|matches!(record,FlowRecord::Event(e)
            if e.fulfills.iter().any(|id|row["commitment"]==id.to_string())
            && chrono::DateTime::parse_from_rfc3339(&e.occurred_at).is_ok_and(|at|at>=cutoff && at<=chrono::Utc::now())));
        let mut reasons = Vec::new();
        let mut score = 0;
        for (key, applies) in [
            ("explicitFocus", q.focus.as_ref() == Some(&address)),
            (
                "correction",
                corrections.surfaces.contains_key(&address)
                    || corrections
                        .surfaces
                        .contains_key(&super::string(&row["commitment"])),
            ),
            ("regression", row["regressed"] == true),
            (
                "role",
                match q.role.as_deref().unwrap_or("planner") {
                    "reviewer" => row["action"] == "review" || row["closureHeld"] == true,
                    "implementer" => row["action"] == "available" && row["closureHeld"] == false,
                    "planner" | "planning-steward" => habit == "planning-converges",
                    _ => false,
                },
            ),
            ("capability", q.capability.as_deref() == Some(habit)),
            ("commitment", row["device"] == "claimed"),
            ("recentParticipation", recent),
            ("team", row["team"] == true),
            ("activeHabit", row["activeHabit"] == true),
            ("blocked", row["closureHeld"] == true),
            (
                "epic",
                links
                    .iter()
                    .any(|l| l.contains("/epics/") && l.contains(habit)),
            ),
        ] {
            if applies {
                score += method["weights"][key].as_u64().unwrap_or_default();
                reasons.push(key);
            }
        }
        row["score"] = json!(score);
        row["reasons"] = json!(reasons);
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r["score"].as_u64()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn governance_expires_and_is_path_exact() {
        let p: Value = serde_json::from_str(POLICY).unwrap();
        let old = p["expiresUnix"].as_u64().unwrap();
        for (path, station) in p["pilots"].as_object().unwrap() {
            let expiry = expiry(&p, path).unwrap();
            let renewed = station == "planning-converges/Resiliency";
            assert_eq!(expiry > old, renewed);
            assert_eq!(allowed(&p, path, old + 1), renewed);
            let mut invalid = p.clone();
            invalid["expiresUnixByPlan"][path] = Value::Null;
            assert!(!allowed(&invalid, path, 0));
            assert!(allowed(&p, path, expiry - 1));
            assert!(!allowed(&p, path, expiry));
        }
        assert!(!allowed(&p, "other.md", 0));
    }
}
