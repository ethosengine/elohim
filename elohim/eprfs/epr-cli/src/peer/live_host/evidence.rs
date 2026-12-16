//! An explicit aggregate use receipt. Neither the station nor any reader is
//! identified. A draw never fulfils a station or a custody commitment.
use super::*;
use elohim_epr_rea::{FlowEvent, Magnitude};

pub(super) fn record(
    root: &Path,
    host: &ReaderHost,
    repository: &str,
    runtime: &serde_json::Value,
) -> PeerResult<String> {
    flow::intend::served_store_guard(root).map_err(invalid)?;
    append(root, host, repository, runtime)
}

fn append(
    root: &Path,
    host: &ReaderHost,
    repository: &str,
    runtime: &serde_json::Value,
) -> PeerResult<String> {
    if runtime["hostCommitment"] != host.commitment {
        return Err(invalid("runtime commitment differs"));
    }
    let generation = runtime["generation"]
        .as_u64()
        .ok_or_else(|| invalid("missing peer generation"))?;
    let count = runtime["delivered"]
        .as_u64()
        .filter(|n| *n > 0 && *n < (1 << 53))
        .ok_or_else(|| invalid("no verified deliveries"))?;
    let resource = host.commitment.parse().map_err(invalid)?;
    let generation_tag = format!("peer-generation:{generation}");
    let receiver = AgentRef(repository.into());
    let scope = flow::repository::scope_of(&receiver).map_err(invalid)?;
    let store = LocalFlowStore::open(root).map_err(invalid)?;
    let mut tx = store.transaction().map_err(invalid)?;
    let mut previous = 0;
    for (_, row) in tx.records().map_err(invalid)? {
        if let FlowRecord::Event(event) = row {
            if event.resource == resource
                && event.provider.0 == host.device
                && event.in_scope_of == scope
                && event.classified_as.contains(&generation_tag)
                && event
                    .classified_as
                    .iter()
                    .any(|s| s == "live-session-delivery@1")
            {
                if let Some(total) = event
                    .classified_as
                    .iter()
                    .find_map(|s| s.strip_prefix("cumulative:")?.parse::<u64>().ok())
                {
                    previous = previous.max(total);
                }
            }
        }
    }
    if count <= previous {
        return Err(invalid("no additional verified deliveries"));
    }
    let id = tx
        .append(FlowRecord::Event(FlowEvent {
            action: ReaVerb::Use,
            provider: AgentRef(host.device.clone()),
            receiver,
            resource,
            quantity: Magnitude::Count {
                value: (count - previous) as f64,
                unit: "acknowledged-relay-frames".into(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: Utc::now().to_rfc3339(),
            classified_as: vec![
                "live-session-delivery@1".into(),
                generation_tag,
                format!("cumulative:{count}"),
            ],
        }))
        .map_err(invalid)?;
    Ok(id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_evidence_only_counts_new_receipts() {
        let dir = tempfile::tempdir().unwrap();
        let repo = "repo:ethosengine/elohim";
        let host = ReaderHost {
            device: "device:fixture".into(),
            household: None,
            device_kind: None,
            room: [1; 32],
            reader: true,
            reachable: true,
            commitment: flow::repository::scope_of(&AgentRef(repo.into()))
                .unwrap()
                .to_string(),
            expires_ms: DAY,
            max_senders: 3,
        };
        let record = |generation: u64, delivered: u64, cid: &str| {
            append(
                dir.path(),
                &host,
                repo,
                &serde_json::json!({
                    "generation":generation,"delivered":delivered,"hostCommitment":cid
                }),
            )
        };
        assert!(record(1, 0, &host.commitment).is_err());
        assert!(record(1, 2, "wrong").is_err());
        record(1, 2, &host.commitment).unwrap();
        assert!(record(1, 2, &host.commitment).is_err());
        record(1, 5, &host.commitment).unwrap();
        record(2, 1, &host.commitment).unwrap();
        let rows = LocalFlowStore::open(dir.path()).unwrap().records().unwrap();
        assert_eq!(rows.len(), 3);
        for ((_, row), expected) in rows.into_iter().zip([2., 3., 1.]) {
            let FlowRecord::Event(event) = row else {
                panic!("expected a service event")
            };
            assert!(event.fulfills.is_empty());
            assert_eq!(
                event.quantity,
                Magnitude::Count {
                    value: expected,
                    unit: "acknowledged-relay-frames".into()
                }
            );
        }
    }
}
