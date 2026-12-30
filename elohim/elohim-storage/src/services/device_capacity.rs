//! ## Source of Truth
//!
//! Helper API (Category C operational). Aggregates:
//!   total_bytes:     fresh headroom from the local capacity report for a bound device
//!   committed_bytes: SUM(rea_commitments.resource_quantity_value)
//!                    WHERE action='custody-blob' AND provider IN (human's peers)
//! Returns total - committed (saturating to 0).

use diesel::dsl::sql;
use diesel::prelude::*;
use diesel::sql_types::{Float, Nullable};

use crate::db::DbPool;

// ---------------------------------------------------------------------------
// Test-only override store (always compiled — integration tests need access)
// ---------------------------------------------------------------------------

use super::capacity_reporter::CapacityReportOutcome;
use crate::policy::{config::AutoOrBool, PolicyConfig};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// There is one periodic reporter per process. Replace its sample on each
// tick, including a failed tick. Never add reports or infer another device.
struct LocalSample {
    agent: String,
    available: u64,
    expires: Instant,
}
static LOCAL: Mutex<Option<LocalSample>> = Mutex::new(None);

pub(super) fn record_local(
    policy: &PolicyConfig,
    report: Option<&CapacityReportOutcome>,
    ttl: Duration,
) {
    let next = report.and_then(|r| {
        let agent = r.custodian_id.clone()?;
        if matches!(policy.stewardship.accept_new_reserves,AutoOrBool::Bool(false)) {
            return None;
        }
        let floor = policy.pool.min_free_storage_pct.max(100u8.saturating_sub(policy.stewardship.max_storage_pct));
        let p = &policy.reservoir;
        let bands = p.bands(&r.measurement,p.storage_level,floor);
        let earmarked = p.allocations.iter().map(|a| a.bytes).fold(0u64,u64::saturating_add);
        let available = bands.headroom.min(bands.collective).saturating_sub(earmarked);
        tracing::debug!(target: "recovery::capacity", own=bands.own, dwelling=bands.dwelling,
            collective=bands.collective, commons=bands.commons, headroom=bands.headroom, available, "local storage bands");
        Some(LocalSample { agent, available, expires: Instant::now().checked_add(ttl)? })
    });
    *LOCAL.lock().expect("local capacity") = next;
}

static TEST_TOTALS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Override the total bytes for a given human_id in tests.
/// Must be called before `available_bytes_for`.
/// NOTE: Always compiled so integration tests (separate crates) can call it.
pub fn override_total_for_test(human_id: &str, total: u64) {
    let mut guard = TEST_TOTALS.lock().expect("TEST_TOTALS lock");
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(human_id.to_string(), total);
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Compute available storage bytes for a human:
///   available = device_capacity_total(human_id) - committed_bytes_for(human_id)
/// Saturates at 0 (never negative).
pub async fn available_bytes_for(pool: &DbPool, human_id_arg: &str) -> u64 {
    let Some(total) = device_capacity_total(pool, human_id_arg) else {
        return 0;
    };
    let Ok(committed) = committed_bytes_for(pool, human_id_arg).await else {
        return 0;
    };
    total.saturating_sub(committed)
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn device_capacity_total(pool: &DbPool, human_id_arg: &str) -> Option<u64> {
    // Check test override first (noop in production since map stays None).
    {
        let guard = TEST_TOTALS.lock().expect("TEST_TOTALS lock");
        if let Some(map) = guard.as_ref() {
            if let Some(&v) = map.get(human_id_arg) {
                return Some(v);
            }
        }
    }

    let available = {
        let current = LOCAL.lock().ok()?;
        let sample = current.as_ref()?;
        if sample.agent != human_id_arg || sample.expires <= Instant::now() {
            return None;
        }
        sample.available
    };
    let device = std::env::var("ELOHIM_LOCAL_PEER_ID").ok()?;
    let mut conn = pool.get().ok()?;
    let now = chrono::Utc::now().to_rfc3339();
    crate::db::peer_identity_bindings::list_cross_signed_for_agents(
        &mut conn,
        &[human_id_arg.to_owned()],
        &now,
    )
    .ok()?
    .iter()
    .any(|binding| binding.peer_id == device)
    .then_some(available)
}

async fn committed_bytes_for(
    pool: &DbPool,
    human_id_arg: &str,
) -> diesel::result::QueryResult<u64> {
    use crate::db::diesel_schema::peer_identity_bindings::dsl as bind;
    use crate::db::diesel_schema::rea_commitments::dsl as rc;

    let mut conn = pool.get().map_err(|_| diesel::result::Error::NotFound)?;

    // Look up the human's active peer set.
    let my_peers: Vec<String> = bind::peer_identity_bindings
        .filter(bind::agent_cid.eq(human_id_arg))
        .filter(bind::superseded_by.is_null())
        .select(bind::peer_id)
        .load::<String>(&mut conn)?;

    if my_peers.is_empty() {
        return Ok(0);
    }

    let total: Option<f32> = rc::rea_commitments
        .filter(rc::action.eq("custody-blob"))
        .filter(rc::provider.eq_any(&my_peers))
        .select(sql::<Nullable<Float>>("SUM(resource_quantity_value)"))
        .first::<Option<f32>>(&mut conn)?;

    Ok(total.unwrap_or(0.0).max(0.0) as u64)
}
