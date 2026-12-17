//! Select a compatible target on a method-key miss. A family claim discovers
//! candidates. Only a key reconstructed over the local input can authorize an install.

use std::collections::{BTreeMap, BTreeSet};

use eprfs_peer::{family_variants, HolderSelection, Requires, SiblingRecord, Variant};

use super::*;

fn failure(detail: impl std::fmt::Display) -> ArtifactError {
    ArtifactError::Gap(format!("fetch gap: family: {detail}"))
}

/// Take only the target fields from the verified descriptor. An unrelated
/// tool, flag, view or non-target input cannot enter the local derivation.
fn variant_authority(
    local_method: &MethodDescriptor,
    local_key: &DerivationKey,
    remote: &MethodDescriptor,
    candidate: &Candidate<'_>,
) -> ArtifactResult<FetchAuthority> {
    let mut method = local_method.clone();
    method
        .non_path_inputs
        .retain(|field, _| !field.starts_with("target."));
    for (field, value) in &remote.non_path_inputs {
        if field.starts_with("target.") {
            method.non_path_inputs.insert(field.clone(), value.clone());
        }
    }
    validate_target_inputs(&method.non_path_inputs)?;
    consistent_target(&method.non_path_inputs, &candidate.requires)?;
    let method = method.cid().map_err(failure)?;
    if method != remote.cid().map_err(failure)? {
        return Err(failure("the recorded method differs outside target.*"));
    }
    let key = DerivationKey {
        method,
        input: local_key.input.clone(),
    };
    let key_cid = key_cid(&key).map_err(failure)?;
    if key_cid != candidate.key {
        return Err(failure(
            "the candidate key does not reproduce on this device",
        ));
    }
    Ok(FetchAuthority::Derivation { key, key_cid })
}

/// A selected descriptor and the admitted statement must agree about its declared target.
fn consistent_target(
    fields: &BTreeMap<String, String>,
    requires: &host_contract::Requires,
) -> ArtifactResult<()> {
    use host_contract::{names::axis, Predicate};

    let requirement = |axis: &str| {
        requires
            .clauses()
            .find(|c| c.axis().0 == axis)
            .map(|c| c.predicate())
    };
    for (field, axis) in [("target.arch", axis::ARCH), ("target.os", axis::OS)] {
        if let Some(value) = fields.get(field) {
            if !matches!(requirement(axis), Some(Predicate::Equal(actual)) if actual == value) {
                return Err(failure(format!(
                    "the requirement does not cover {field}={value}"
                )));
            }
        }
    }
    if let Some(line) = fields.get("target.libc") {
        if !matches!(requirement(axis::ABI_LIBC), Some(Predicate::AtLeast(v)) if v.line == *line) {
            return Err(failure(format!(
                "the requirement does not cover target.libc={line}"
            )));
        }
    }
    if let extract::Declared::Features(features) = extract::declared(fields) {
        if let Some(needed) = extract::level_features(&features) {
            if !matches!(requirement(axis::ISA_X86), Some(Predicate::Subset(claim)) if needed.is_subset(claim))
            {
                return Err(failure(
                    "the isa.x86 requirement does not cover the declared instruction set",
                ));
            }
        }
    }
    Ok(())
}

struct Candidate<'a> {
    key: BlobCid,
    recorded: DerivationKey,
    rows: Vec<&'a peer::SiblingArtifact>,
    requires: host_contract::Requires,
}

/// First find a possible greatest element, then establish that it strictly
/// dominates every other choice. Equal or incomparable maxima are ambiguous.
fn strongest(candidates: &[Candidate<'_>]) -> ArtifactResult<usize> {
    let mut best = 0;
    for (index, candidate) in candidates.iter().enumerate().skip(1) {
        if candidate.requires.implies(&candidates[best].requires) {
            best = index;
        }
    }
    if candidates.iter().enumerate().all(|(i, other)| {
        i == best
            || (candidates[best].requires.implies(&other.requires)
                && !other.requires.implies(&candidates[best].requires))
    }) {
        return Ok(best);
    }
    let keys = candidates
        .iter()
        .map(|c| c.key.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(failure(format!(
        "no unique most-specific admitted variant among {keys}; name an exact output or target"
    )))
}

fn statement(
    variant: &Variant,
    rows: &[&peer::SiblingArtifact],
    documents: &BTreeMap<BlobCid, Option<Vec<u8>>>,
) -> ArtifactResult<Vec<u8>> {
    let Requires::Unanimous(cid) = &variant.requires else {
        return Err(failure("missing or conflicting requirement claims"));
    };
    if let Some(axis) = rows
        .iter()
        .flat_map(|row| &row.gaps)
        .find_map(|g| crate::bin::sibling::unmeasured_axis(g))
    {
        return Err(failure(format!("unmeasured requirement axis {axis}")));
    }
    if let Some(bytes) = documents.get(cid).and_then(Option::as_ref) {
        return Ok(bytes.clone());
    }
    let mut reason = format!("requirement document {cid} unavailable");
    for slot in rows.iter().filter_map(|row| row.requires_doc.as_deref()) {
        match requires::inline_doc(&cid.to_string(), slot) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => reason = error,
        }
    }
    Err(failure(reason))
}

fn candidate<'a>(
    local: &DerivationKey,
    variant: &Variant,
    rows: &[&'a peer::SiblingArtifact],
    documents: &BTreeMap<BlobCid, Option<Vec<u8>>>,
    host: &host_contract::Provides,
) -> ArtifactResult<Candidate<'a>> {
    let current: BTreeSet<_> = variant
        .holders
        .iter()
        .map(|h| {
            (
                h.device.as_str(),
                h.output.to_string(),
                h.manifest.to_string(),
            )
        })
        .collect();
    let mut holders: Vec<_> = rows
        .iter()
        .copied()
        .filter(|row| {
            current.contains(&(
                row.device.as_str(),
                row.output.clone(),
                row.manifest.clone(),
            )) && inputs::recorded_key(row).is_ok()
        })
        .collect();
    holders.sort_by_key(|r| (&r.device, &r.output, &r.manifest, &r.record));
    holders.dedup_by_key(|r| (&r.device, &r.output, &r.manifest));
    let first = holders.first().ok_or_else(|| {
        failure("no current sibling record names the method and input for this key")
    })?;
    let recorded = inputs::recorded_key(first)?;
    if recorded.input != local.input {
        return Err(failure(
            "the recorded input differs from this device's input",
        ));
    }
    let bytes = statement(variant, rows, documents)?;
    let requires = crate::bin::sibling::admitted_requirements(host, &bytes).map_err(failure)?;
    Ok(Candidate {
        key: variant.key.clone(),
        recorded,
        rows: holders,
        requires,
    })
}

fn verify(
    options: &Options,
    method: &MethodDescriptor,
    local: &DerivationKey,
    candidate: &Candidate<'_>,
    deadline: Instant,
) -> ArtifactResult<FetchAuthority> {
    let cid = &candidate.recorded.method;
    if let Some(remote) = inputs::held_method(options, cid)? {
        return variant_authority(method, local, &remote, candidate);
    }
    let mut errors = Vec::new();
    for row in &candidate.rows {
        if Instant::now() >= deadline {
            return Err(failure("candidate method lookup exceeded its deadline"));
        }
        match inputs::draw_key_document(options, row, &candidate.recorded, cid, Some(deadline)) {
            Ok(()) => {
                if let Some(remote) = inputs::held_method(options, cid)? {
                    return variant_authority(method, local, &remote, candidate);
                }
                errors.push(format!("{} returned without storing {cid}", row.device));
            }
            Err(error) => errors.push(format!("{}: {error}", row.device)),
        }
    }
    Err(failure(format!(
        "method {cid} unavailable: {}",
        errors.join("; ")
    )))
}

/// An empty family leaves the usual exact-key miss in force.
pub(super) fn select(
    options: &Options,
    method: &MethodDescriptor,
    key: &DerivationKey,
    found: &peer::SiblingArtifacts,
    records: &[SiblingRecord],
    deadline: Instant,
) -> ArtifactResult<Option<(FetchAuthority, HolderSelection)>> {
    let family = method.family_cid().map_err(failure)?;
    let variants = family_variants(records, &family);
    if variants.is_empty() {
        return Ok(None);
    }
    options
        .transport
        .require_byte_path()
        .map_err(|why| gap(&why))?;
    let cids = variants
        .iter()
        .filter_map(|v| match &v.requires {
            Requires::Unanimous(cid) => Some(cid.clone()),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    let documents = custody::local_documents(options, &cids)?;
    let mut by_key: BTreeMap<&str, Vec<&peer::SiblingArtifact>> = BTreeMap::new();
    for row in &found.rows {
        if row.device != found.device {
            by_key.entry(&row.key).or_default().push(row);
        }
    }
    let host = ark_supervisor::host::observe_host();
    let mut admitted = Vec::new();
    let mut reasons = Vec::new();
    for variant in variants {
        let Some(rows) = by_key.get(variant.key.to_string().as_str()) else {
            continue;
        };
        match candidate(key, &variant, rows, &documents, &host) {
            Ok(choice) => admitted.push(choice),
            Err(why) => reasons.push(format!("{}: {why}", variant.key)),
        }
    }
    while !admitted.is_empty() {
        let selected = strongest(&admitted)?;
        let choice = admitted.remove(selected);
        match verify(options, method, key, &choice, deadline) {
            Ok(authority) => {
                let selection = resolve_holders(authority.cid(), records, &found.device, None)
                    .map_err(|why| gap(&why))?;
                return Ok(Some((authority, selection)));
            }
            Err(why) => reasons.push(format!("{}: {why}", choice.key)),
        }
    }
    if storage_floor::selected(method) && !reasons.is_empty() {
        return variants::select(options, method, key, found, records, deadline).map(Some);
    }
    if reasons.is_empty() {
        return Ok(None);
    }
    Err(failure(format!(
        "no admitted variant for {family}: {}",
        reasons.join("; ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_contract::{names::axis, AxisId, AxisValue, Provides, X86_64_V2, X86_64_V3};

    #[test]
    fn a_v2_host_selects_v2_and_a_v3_host_selects_v3_in_either_order() {
        for host_level in [X86_64_V2, X86_64_V3] {
            let mut host = Provides::default();
            for (axis, value) in [(axis::ARCH, "x86_64"), (axis::OS, "linux")] {
                host.observe(AxisId(axis.into()), AxisValue::Scalar(value.into()));
            }
            host.observe(
                AxisId(axis::ISA_X86.into()),
                AxisValue::Names(host_level.features.iter().map(|f| (*f).into()).collect()),
            );
            let mut admitted = Vec::new();
            for variant in [X86_64_V2, X86_64_V3] {
                let doc = serde_json::json!([
                    {"axis":"arch","predicate":{"kind":"equal","value":"x86_64"},"source":"extracted"},
                    {"axis":"os","predicate":{"kind":"equal","value":"linux"},"source":"extracted"},
                    {"axis":"isa.x86","predicate":{"kind":"subset","value":variant.features},"source":"declared"}
                ]);
                let result = crate::bin::sibling::admitted_requirements(
                    &host,
                    &serde_json::to_vec(&doc).unwrap(),
                );
                if host_level.name == X86_64_V2.name && variant.name == X86_64_V3.name {
                    assert!(result.unwrap_err().contains(axis::ISA_X86));
                    continue;
                }
                let recorded = DerivationKey {
                    method: BlobCid::compute(variant.name.as_bytes()),
                    input: KeyInput::Raw(BlobCid::compute_bytes(b"shared input")),
                };
                admitted.push(Candidate {
                    key: key_cid(&recorded).unwrap(),
                    recorded,
                    rows: Vec::new(),
                    requires: result.unwrap(),
                });
            }
            let expected = BlobCid::compute(host_level.name.as_bytes());
            assert_eq!(
                admitted[strongest(&admitted).unwrap()].recorded.method,
                expected
            );
            admitted.reverse();
            assert_eq!(
                admitted[strongest(&admitted).unwrap()].recorded.method,
                expected
            );
        }
    }
}
