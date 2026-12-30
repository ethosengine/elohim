//! Ephemeral work suggestions. Reconciliation remains the acceptance authority.
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::Serialize;

use super::{HabitView, Seals};
use crate::flow::{
    cluster_state, env_scope, gaps, parse_frontmatter, placement, reconciliation::Reconciliation,
    registers::HabitEntry, stations_file,
};

#[derive(Debug, Serialize)]
pub struct WorkQueue {
    pub method: &'static str,
    pub scope: &'static str,
    pub ranked: Vec<WorkItem>,
    pub blocked: Vec<WorkItem>,
    pub unknowns: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkItem {
    pub source_path: Option<String>,
    pub source_cid: String,
    pub intent: Option<String>,
    pub gap_id: Option<String>,
    /// For a positional working item: `unnamed`, with the naming hint, or why its named line is
    /// not a station (station-identity design §5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming: Option<String>,
    pub habit: Option<String>,
    pub priority: Option<usize>,
    pub authored_line: Option<usize>,
    pub assertion: Option<String>,
    pub owners: Vec<String>,
    pub action: String,
    pub remaining_action: String,
    pub acceptance: String,
    pub reasons: Vec<String>,
    pub blockers: Vec<String>,
}

/// Add a crossed claim's annotation to each item it stands on: the item stays where the local
/// records put it, and the annotation is worded from that local reading. A ranked item is still
/// actionable here; a blocked one stays blocked by its local reasons (integrator decision A on the
/// review of 592cddbc25; final review of 92d865561d). `elsewhere` maps an address to the device
/// that claims it.
pub fn annotate_crossed(
    queue: &mut WorkQueue,
    elsewhere: &std::collections::BTreeMap<String, String>,
) {
    for (items, standing) in [
        (&mut queue.ranked, "still actionable here"),
        (
            &mut queue.blocked,
            "it stays blocked here by its local reasons",
        ),
    ] {
        for item in items.iter_mut() {
            if let Some(device) = item.gap_id.as_ref().and_then(|a| elsewhere.get(a)) {
                item.reasons.push(format!(
                    "also claimed on {device} (a crossed record: information only; {standing})"
                ));
            }
        }
    }
}

pub fn derive(
    root: &Path,
    path: Option<&str>,
    reconciliation: &Reconciliation,
    records: &[(Cid, FlowRecord)],
    habits: &[HabitView],
    register: &[HabitEntry],
    seals: Option<&Seals>,
) -> WorkQueue {
    let mut queue = WorkQueue {
        method: "covenant-readiness-authored-v1",
        scope: "target assertions only; not a repository-wide queue",
        ranked: vec![],
        blocked: vec![],
        unknowns: vec![],
    };
    let source = path.and_then(|p| confined_source(root, p));
    let source_unavailable = path.is_some() && source.is_none();
    if source_unavailable {
        queue.unknowns.push(
            "source path unavailable or outside repository; inspect source before continuing"
                .into(),
        );
    }
    // A stations file is read by its own parser only (design 2026-12-10 §3): neither the generic
    // frontmatter reader, which also reads keys §3 ignores, nor the plan decomposition, which reads
    // a tag anywhere on a line. Its stations and requirements arrive through the reconciliation.
    let stations_file = path.is_some_and(|p| p.ends_with(stations_file::FILE_SUFFIX));
    let text = source
        .filter(|_| !stations_file)
        .and_then(|p| std::fs::read_to_string(p).ok());
    let fm = parse_frontmatter(text.as_deref().unwrap_or(""));
    let doc_env = placement::requires_env_of(&fm);
    let decomposition = path
        .zip(text.as_deref())
        .map(|(p, t)| gaps::decompose(&gaps::slug_for(Path::new(p)), t, doc_env.clone()));
    let cluster = cluster_state::load(&root.join("genesis/manifests/cluster-state.yaml"));
    let available = cluster.available_names();
    let known = cluster.all_names();
    // `serves: a` is a scalar and `serves: [a, b]` a list; a list plan used to fall back to the
    // covering habit because only the scalar was read. A document lends a habit only when it names
    // exactly one (station-identity design §5).
    let mut named_serves: Vec<String> = fm.list("serves").to_vec();
    named_serves.extend(fm.get("serves").map(str::to_owned));
    let served = match named_serves.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
    .or_else(|| habits.first().map(|h| h.id.clone()));
    if register.is_empty() {
        queue
            .unknowns
            .push("no habit declarations available; delivery readiness cannot be inferred".into());
    }
    // An incomplete declaration set reads no station and attaches no claim; say which path could
    // not be read rather than letting the plan read as having no stations (P2b ruling 1).
    if let Some(reason) = &reconciliation.stations_unavailable {
        queue.unknowns.push(format!(
            "station declarations unavailable: {reason}; no station is read and no claim attached"
        ));
    }
    if reconciliation.assertions.is_empty() {
        queue.unknowns.push("no current projected assertions; inspect source and historical candidates before projecting work".into());
    }
    if !reconciliation.historical_candidates.is_empty() {
        queue.unknowns.push("historical source scopes require explicit reconciliation; their ownership and acceptance are not transferred".into());
    }
    for assertion in &reconciliation.assertions {
        // Accepted work is done, and a retired or removed station is no work at all: its row and
        // records stay in the reconciliation (design 2026-12-10 §7).
        if assertion.acceptance == "accepted" || assertion.gone {
            continue;
        }
        let commitments: Vec<_> = assertion
            .commitments
            .iter()
            .filter(|e| e.decides())
            .filter_map(|e| {
                records.iter().find_map(|(cid, record)| match record {
                    FlowRecord::Commitment(c) if cid.to_string() == e.commitment => Some(c),
                    _ => None,
                })
            })
            .collect();
        let mut owners: Vec<_> = commitments.iter().map(|c| c.provider.0.clone()).collect();
        owners.sort();
        owners.dedup();
        let station = assertion.station.as_ref();
        let habit = station
            .map(|s| s.habit.clone())
            .or_else(|| {
                commitments
                    .iter()
                    .flat_map(|c| &c.resource_spec.classified_as)
                    .find_map(|s| s.strip_prefix("habit:").map(str::to_owned))
            })
            .or_else(|| served.clone());
        let priority = habit
            .as_ref()
            .and_then(|id| register.iter().find(|h| &h.id == id))
            .and_then(|h| h.priority);
        let gap = decomposition.as_ref().and_then(|d| {
            d.items
                .iter()
                .find(|g| Some(&g.id) == assertion.gap_id.as_ref())
        });
        // A station joins on its own declaration, never on a positional id, so a per-line
        // `@requires:` blocker cannot be lost to a renumbering. A station declared in a stations
        // file inherits its parsed file's `requires_env:`, never the document being read (§8).
        let default = match station.and_then(|s| s.declaration.as_ref()) {
            Some(declared) => declared.file_requires_env.as_slice(),
            None => doc_env.as_slice(),
        };
        let required = env_scope::resolved_requires_env(
            station
                .map(|s| s.requires_env.as_slice())
                .or_else(|| gap.map(|g| g.requires_env.as_slice()))
                .unwrap_or(&[]),
            default,
        );
        let mut blockers: Vec<String> = required
            .iter()
            .filter(|cap| !known.contains(*cap))
            .map(|cap| format!("environment prerequisite unknown: {cap}"))
            .collect();
        if source_unavailable {
            blockers.push(
                "source path outside repository or unavailable; revalidation required".into(),
            );
        }
        if env_scope::gap_blocked(&required, &available, &known) {
            blockers.extend(
                required
                    .iter()
                    .filter(|cap| !available.contains(*cap))
                    .map(|cap| format!("environment unavailable or undeclared: {cap}")),
            );
        }
        if let Some(seals) = seals {
            blockers.extend(
                seals
                    .edges
                    .iter()
                    .filter(|e| matches!(e.verdict.as_str(), "stale" | "dangling" | "held"))
                    .map(|e| format!("prerequisite seal {}: {}", e.verdict, e.to)),
            );
        }
        let mut action = if habit
            .as_ref()
            .and_then(|id| register.iter().find(|h| &h.id == id))
            .is_some_and(|h| h.status == "unwired")
            && action_for(assertion, owners.is_empty()) == "claim"
        {
            "write-failing-check"
        } else {
            action_for(assertion, owners.is_empty())
        };
        if action == "independent-acceptance" {
            action = review_action(assertion, records);
        }
        let mut reasons = vec![
            priority
                .map(|p| format!("covenant priority {}", p + 1))
                .unwrap_or_else(|| "habit unranked by covenant".into()),
            "source order then stable identifier; ordering grants no acceptance".into(),
        ];
        if !owners.is_empty() {
            reasons.push("existing owners retain their claims; resume with owner or contribute/review without replacing them".into());
        }
        // Order informs the choice of work without withdrawing a claim opportunity.
        if let Some(order) = station
            .and_then(|s| s.waiting.as_ref())
            .filter(|w| w.waiting)
        {
            reasons.push(order.line());
        }
        reasons.extend(assertion.issues.iter().cloned());
        reasons.extend(
            assertion
                .commitments
                .iter()
                .filter(|c| c.decides())
                .flat_map(|c| c.issues.iter().cloned()),
        );
        let item = WorkItem {
            source_path: path.map(str::to_owned),
            source_cid: reconciliation.scope_cid.clone(),
            intent: assertion.intent.clone(),
            gap_id: assertion.gap_id.clone(),
            naming: assertion.naming.clone(),
            habit,
            priority,
            authored_line: station.map(|s| s.line).or_else(|| gap.map(|g| g.line)),
            assertion: station
                .map(|s| s.title.clone())
                .or_else(|| gap.map(|g| g.text.clone())),
            owners,
            action: action.into(),
            remaining_action: assertion.remaining_action.clone(),
            acceptance: assertion.acceptance.clone(),
            reasons,
            blockers,
        };
        if item.blockers.is_empty() {
            queue.ranked.push(item);
        } else {
            queue.blocked.push(item);
        }
    }
    for rows in [&mut queue.ranked, &mut queue.blocked] {
        rows.sort_by(|a, b| {
            (
                a.priority.unwrap_or(usize::MAX),
                a.authored_line.unwrap_or(usize::MAX),
                &a.gap_id,
                &a.intent,
            )
                .cmp(&(
                    b.priority.unwrap_or(usize::MAX),
                    b.authored_line.unwrap_or(usize::MAX),
                    &b.gap_id,
                    &b.intent,
                ))
        });
    }
    queue
}

/// Follow only declared habit refs and already-accounted commitments, retaining the
/// caller's record snapshot. This is a bounded view, never a new global work registry.
pub fn for_habit(
    root: &Path,
    scope: &super::HabitScope,
    records: &[(Cid, FlowRecord)],
    habits: &[HabitView],
    register: &[HabitEntry],
) -> WorkQueue {
    use std::collections::BTreeMap;
    let mut sources: BTreeMap<String, (Option<String>, usize)> = BTreeMap::new();
    let labels: crate::flow::Labels =
        std::fs::read_to_string(root.join(".eprfs/status/labels.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
    let mut unknowns = vec![];
    for (order, reference) in scope.refs.iter().take(32).enumerate() {
        match confined_source(root, reference)
            .and_then(|p| crate::flow::body_cid_of_file(&p).map(|cid| (cid, p)))
        {
            Some((cid, p)) => {
                sources.insert(
                    cid.to_string(),
                    (Some(crate::flow::rel_to_root(root, &p)), order),
                );
            }
            None => unknowns.push(format!(
                "habit reference unreadable or outside repository: {reference}"
            )),
        }
    }
    if scope.refs.len() > 32 {
        unknowns.push(format!(
            "{} declared habit references omitted before reading; open a feature directly",
            scope.refs.len() - 32
        ));
    }
    let habit_tag = format!("habit:{}", scope.id);
    for (_, record) in records {
        if let FlowRecord::Commitment(c) = record {
            if c.resource_spec.classified_as.contains(&habit_tag) {
                sources.entry(c.in_scope_of.to_string()).or_insert_with(|| {
                    (labels.get(&c.in_scope_of.to_string()).cloned(), usize::MAX)
                });
            }
        }
    }
    let count = sources.len();
    let mut declared = crate::flow::stations::declared(root);
    crate::flow::mapping::attach(root, records, &mut declared);
    let mut queue = WorkQueue {
        method: "covenant-readiness-authored-v1",
        scope: "habit-declared references and accounted commitments; at most 32 source scopes",
        ranked: vec![],
        blocked: vec![],
        unknowns,
    };
    let mut sources: Vec<_> = sources.into_iter().collect();
    sources.sort_by(|a, b| (a.1 .1, &a.0).cmp(&(b.1 .1, &b.0)));
    for (cid, (path, _)) in sources.into_iter().take(32) {
        let path = path.and_then(|p| match confined_source(root, &p) {
            Some(confined) => Some(crate::flow::rel_to_root(root, &confined)),
            None => {
                queue.unknowns.push(format!(
                    "source label unavailable or outside repository: {p}"
                ));
                None
            }
        });
        let Ok(cid) = cid.parse::<Cid>() else {
            continue;
        };
        // The one declaration lookup for every source, including a habit's own scope: a stored
        // station intent there is read only while it is declared (§5).
        let reconciliation = crate::flow::reconciliation::reconcile_at(
            root,
            &cid,
            path.as_deref(),
            records,
            Some(&declared),
        );
        let walked = path
            .as_deref()
            .and_then(|p| crate::flow::walk::walk_with_records(root, p, records).ok());
        let seals = walked.map(|w| Seals {
            edges: w.edges.outgoing,
            stale_downstream: w.frontier.stale_edges.len(),
        });
        let derived = derive(
            root,
            path.as_deref(),
            &reconciliation,
            records,
            habits,
            register,
            seals.as_ref(),
        );
        queue.ranked.extend(derived.ranked);
        queue.blocked.extend(derived.blocked);
        queue.unknowns.extend(derived.unknowns);
    }
    if count == 0 {
        queue
            .unknowns
            .push("habit has no readable feature references or accounted commitments".into());
    }
    if count > 32 {
        queue.unknowns.push(format!(
            "{} additional habit source scopes omitted; open a feature directly",
            count - 32
        ));
    }
    for rows in [&mut queue.ranked, &mut queue.blocked] {
        rows.sort_by(|a, b| {
            (
                a.priority.unwrap_or(usize::MAX),
                a.authored_line.unwrap_or(usize::MAX),
                &a.gap_id,
                &a.intent,
            )
                .cmp(&(
                    b.priority.unwrap_or(usize::MAX),
                    b.authored_line.unwrap_or(usize::MAX),
                    &b.gap_id,
                    &b.intent,
                ))
        });
    }
    queue.unknowns.sort();
    queue.unknowns.dedup();
    queue
}

fn confined_source(root: &Path, source: &str) -> Option<std::path::PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    crate::flow::confine_under(&root, &root.join(source)).ok()
}

// Suggestions are conservative: a technical review predating fresh production cannot
// recommend acceptance. Actual acceptance continues through the existing validator.
fn review_action(
    assertion: &crate::flow::reconciliation::Assertion,
    records: &[(Cid, FlowRecord)],
) -> &'static str {
    for commitment in assertion.commitments.iter().filter(|c| c.decides()) {
        let produced = records
            .iter()
            .enumerate()
            .filter(|(_, (cid, _))| commitment.fulfillments.contains(&cid.to_string()))
            .map(|(i, _)| i)
            .max();
        let Some(produced) = produced else {
            return "resume-with-owner";
        };
        let reviews: Vec<_> = records
            .iter()
            .enumerate()
            .filter_map(|(i, (cid, record))| match record {
                FlowRecord::Event(event)
                    if i > produced && commitment.technical_reviews.contains(&cid.to_string()) =>
                {
                    Some(event)
                }
                _ => None,
            })
            .collect();
        if reviews.iter().any(|r| {
            r.classified_as
                .iter()
                .any(|s| s == "verdict:changes-requested")
        }) {
            return "revise-with-owner";
        }
        if !reviews.iter().any(|r| {
            r.action == elohim_epr_rea::ReaVerb::Cite
                && r.fulfills.is_empty()
                && r.satisfies.is_empty()
                && r.classified_as
                    .iter()
                    .filter(|s| s.starts_with("verdict:"))
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    == ["verdict:approved"]
        }) {
            return "independent-review";
        }
    }
    "independent-acceptance"
}

fn action_for(assertion: &crate::flow::reconciliation::Assertion, ownerless: bool) -> &'static str {
    match assertion.acceptance.as_str() {
        "contested" => "resolve-conflict",
        "revalidation-required" => "revalidate",
        "changes-requested" => "revise-with-owner",
        _ if !assertion.commitments.iter().any(|c| c.decides()) && ownerless => "claim",
        _ if assertion
            .commitments
            .iter()
            .any(|c| c.decides() && c.fulfillments.is_empty()) =>
        {
            "resume-with-owner"
        }
        _ if assertion
            .commitments
            .iter()
            .any(|c| c.decides() && c.technical_reviews.is_empty()) =>
        {
            "independent-review"
        }
        _ => "independent-acceptance",
    }
}

impl WorkQueue {
    pub fn render_text(&self, limit: usize) -> String {
        let mut out = format!(
            "\n  ACTIONABLE ({}; {} blocked) — {}\n",
            self.ranked.len(),
            self.blocked.len(),
            self.scope
        );
        for (label, rows) in [("next", &self.ranked), ("blocked", &self.blocked)] {
            for row in rows.iter().take(limit) {
                out.push_str(&format!(
                    "    {label}: {} — {} [{}]\n",
                    row.gap_id
                        .as_deref()
                        .or(row.intent.as_deref())
                        .unwrap_or("unnamed"),
                    row.action,
                    row.acceptance
                ));
                if let Some(assertion) = &row.assertion {
                    let preview: String = assertion.chars().take(180).collect();
                    out.push_str(&format!(
                        "      {preview}{}\n",
                        if assertion.chars().count() > 180 {
                            "…"
                        } else {
                            ""
                        }
                    ));
                }
                if let Some(naming) = &row.naming {
                    out.push_str(&format!("      {naming}\n"));
                }
                if let Some(path) = &row.source_path {
                    out.push_str(&format!("      source: {path}\n"));
                }
                out.push_str(&format!("      {}\n", row.remaining_action));
                if !row.owners.is_empty() {
                    out.push_str(&format!("      owners: {}\n", row.owners.join(", ")));
                }
                for reason in row.reasons.iter().chain(&row.blockers) {
                    out.push_str(&format!("      {reason}\n"));
                }
            }
            if rows.len() > limit {
                out.push_str(&format!(
                    "    … {} more {label} rows; use --section actionable.{label_section}\n",
                    rows.len() - limit,
                    label_section = if label == "next" { "ranked" } else { "blocked" }
                ));
            }
        }
        for unknown in &self.unknowns {
            out.push_str(&format!("    unknown: {unknown}\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::ledger_view::LocalFlowStore;
    /// Final review of 92d865561d: a crossed claim's annotation never tells a locally blocked
    /// station that it is actionable; both items stay where the local reading put them.
    #[test]
    fn a_crossed_annotation_is_worded_from_the_local_reading() {
        let item = |gap: &str| WorkItem {
            source_path: None,
            source_cid: String::new(),
            intent: None,
            gap_id: Some(gap.into()),
            naming: None,
            habit: None,
            priority: None,
            authored_line: None,
            assertion: None,
            owners: vec![],
            action: String::new(),
            remaining_action: String::new(),
            acceptance: String::new(),
            reasons: vec![],
            blockers: vec![],
        };
        let mut queue = WorkQueue {
            method: "test",
            scope: "test",
            ranked: vec![item("h/a")],
            blocked: vec![item("h/b")],
            unknowns: vec![],
        };
        let elsewhere = [
            ("h/a".to_string(), "z6MkSibl…".to_string()),
            ("h/b".to_string(), "z6MkSibl…".to_string()),
        ]
        .into();
        annotate_crossed(&mut queue, &elsewhere);
        assert_eq!(queue.ranked.len(), 1);
        assert_eq!(queue.blocked.len(), 1);
        assert!(queue.ranked[0].reasons[0].ends_with("still actionable here)"));
        let blocked = &queue.blocked[0].reasons[0];
        assert!(blocked.contains("stays blocked here"), "{blocked}");
        assert!(!blocked.contains("actionable"), "{blocked}");
    }

    use crate::flow::reconciliation::{Assertion, CommitmentEvidence};
    fn assertion(gap: &str) -> Assertion {
        Assertion {
            intent: Some(gap.into()),
            gap_id: Some(gap.into()),
            authored_state: Some("gap:open".into()),
            station: None,
            naming: None,
            issues: vec![],
            commitments: vec![],
            acceptance: "acceptance-unestablished".into(),
            remaining_action: "inspect evidence".into(),
            mappings: vec![],
            gone: false,
        }
    }
    fn reconciliation(assertions: Vec<Assertion>) -> Reconciliation {
        Reconciliation {
            version: "test",
            evaluator: serde_json::json!({}),
            scope_cid: "scope".into(),
            record_set_fingerprint: "records".into(),
            assertions,
            historical_candidates: vec![],
            unplaced: vec![],
            collisions: vec![],
            stations_unavailable: None,
            mappings: vec![],
            lines: vec![],
            files: vec![],
        }
    }
    #[test]
    fn serves_ranks_source_order_and_unknown_environment_stays_out_of_queue() {
        let dir = tempfile::tempdir().unwrap();
        let source = "---\nserves: readiness\n---\n- [ ] First\n- [ ] Blocked @requires:remote\n- [ ] Third\n";
        std::fs::write(dir.path().join("plan.md"), source).unwrap();
        let decomposition = gaps::decompose(&gaps::slug_for(Path::new("plan.md")), source, vec![]);
        let mut register =
            vec![
                serde_yaml::from_str::<HabitEntry>("id: readiness\nstatus: red\npriority: 2\n")
                    .unwrap(),
            ];
        register[0].priority = Some(2);
        let assertions = decomposition
            .items
            .iter()
            .rev()
            .map(|g| assertion(&g.id))
            .collect();
        let queue = derive(
            dir.path(),
            Some("plan.md"),
            &reconciliation(assertions),
            &[],
            &[],
            &register,
            None,
        );
        assert_eq!(queue.ranked.len(), 2);
        assert_eq!(queue.blocked.len(), 1);
        assert_eq!(
            queue.ranked[0].gap_id.as_deref(),
            Some(decomposition.items[0].id.as_str())
        );
        assert_eq!(queue.ranked[0].priority, Some(2));
        assert_eq!(queue.ranked[0].action, "claim");
        assert!(queue.render_text(3).contains("First"));
        register[0].status = "unwired".into();
        let mut stale = assertion(&decomposition.items[0].id);
        stale.acceptance = "revalidation-required".into();
        let stale_queue = derive(
            dir.path(),
            Some("plan.md"),
            &reconciliation(vec![stale]),
            &[],
            &[],
            &register,
            None,
        );
        assert_eq!(
            stale_queue.ranked[0].action, "revalidate",
            "unwired cannot bypass source revalidation"
        );

        assert!(queue.blocked[0].blockers[0].contains("unknown"));
    }
    #[test]
    fn existing_work_needs_review_and_contrary_evidence_requires_revalidation() {
        let mut a = assertion("gap#1");
        a.commitments.push(CommitmentEvidence {
            commitment: "c".into(),
            wording: None,
            attribution: crate::flow::acceptance::AttributionEligibility {
                eligible: false,
                actor_claim: None,
                witness: None,
                issues: vec![],
            },
            fulfillments: vec![],
            technical_reviews: vec![],
            acceptance_records: vec![],
            unrecognized_records: vec![],
            acceptance: "acceptance-unestablished".into(),
            history: None,
            lineage: None,
            spec: None,
            issues: vec![],
            crossed: vec![],
            independence: None,
        });
        assert_eq!(action_for(&a, false), "resume-with-owner");
        a.commitments[0].fulfillments.push("produced".into());
        assert_eq!(action_for(&a, false), "independent-review");
        a.commitments[0].technical_reviews.push("review".into());
        assert_eq!(action_for(&a, false), "independent-acceptance");
        a.acceptance = "revalidation-required".into();
        assert_eq!(action_for(&a, false), "revalidate");
        a.acceptance = "contested".into();
        assert_eq!(action_for(&a, false), "resolve-conflict");
    }
    #[test]
    fn missing_projection_is_unknown_and_stale_prerequisites_block_claiming() {
        let dir = tempfile::tempdir().unwrap();
        let queue = derive(
            dir.path(),
            None,
            &reconciliation(vec![]),
            &[],
            &[],
            &[],
            None,
        );
        assert!(!queue.unknowns.is_empty());
        let seals = Seals {
            edges: vec![crate::flow::walk::EdgeView {
                from: "source".into(),
                to: "dependency".into(),
                verdict: "stale".into(),
                governor: "cite".into(),
                desc: None,
            }],
            stale_downstream: 0,
        };
        let queue = derive(
            dir.path(),
            None,
            &reconciliation(vec![assertion("gap#1")]),
            &[],
            &[],
            &[],
            Some(&seals),
        );
        assert!(queue.ranked.is_empty());
        assert!(queue.blocked[0].blockers[0].contains("dependency"));
        assert!(queue.render_text(3).contains("blocked: gap#1"));
    }
    #[test]
    fn context_preserves_owner_and_revised_source_never_reclaims_old_work() {
        use elohim_epr_rea::{
            AgentRef, Commitment, CommitmentState, FlowStore, Intent, ReaVerb, ResourceSpec,
        };
        let dir = tempfile::tempdir().unwrap();
        let text = "- [ ] Deliver
";
        std::fs::write(dir.path().join("plan.md"), text).unwrap();
        let scope = crate::flow::body_cid(text);
        let mut store = LocalFlowStore::open(dir.path()).unwrap();
        let spec = ResourceSpec {
            classified_as: vec!["gap:open".into(), "plan#1".into()],
            quantity: None,
        };
        let intent = store
            .append(FlowRecord::Intent(Intent {
                action: ReaVerb::Produce,
                resource_spec: spec.clone(),
                in_scope_of: scope,
                raised_by: AgentRef("author".into()),
            }))
            .unwrap();
        store
            .append(FlowRecord::Commitment(Commitment {
                action: ReaVerb::Produce,
                provider: AgentRef("existing-owner".into()),
                receiver: AgentRef("repo".into()),
                resource_spec: spec,
                in_scope_of: scope,
                valid_from: None,
                valid_until: None,
                state: CommitmentState::Active,
                satisfies: vec![intent],
                bound: None,
            }))
            .unwrap();
        std::fs::write(
            dir.path().join(".eprfs/status/labels.json"),
            serde_json::to_string(&serde_json::json!({scope.to_string(): "plan.md"})).unwrap(),
        )
        .unwrap();
        let habit_scope = super::super::HabitScope {
            id: "readiness".into(),
            status: "red".into(),
            active: false,
            checks: vec![],
            refs: vec!["plan.md".into()],
            open_commitments: vec![],
        };
        let habit_queue = for_habit(
            dir.path(),
            &habit_scope,
            &store.records().unwrap(),
            &[],
            &[],
        );
        assert_eq!(habit_queue.ranked.len(), 1);
        assert_eq!(
            habit_queue.ranked[0].source_path.as_deref(),
            Some("plan.md")
        );
        assert_eq!(habit_queue.ranked[0].owners, vec!["existing-owner"]);
        let outside = tempfile::tempdir().unwrap();
        let external = outside.path().join("external.md");
        std::fs::write(
            &external,
            "---\nserves: stolen\n---\nprivate external source",
        )
        .unwrap();
        let queue = derive(
            dir.path(),
            external.to_str(),
            &reconciliation(vec![assertion("gap#1")]),
            &[],
            &[],
            &[],
            None,
        );
        assert!(
            queue.blocked[0].habit.is_none(),
            "external frontmatter must never be read"
        );
        assert!(queue
            .unknowns
            .iter()
            .any(|s| s.contains("outside repository")));
        let before = store.records().unwrap().len();
        let current = super::super::context(dir.path(), "plan.md").unwrap();
        assert_eq!(current.actionable.ranked[0].owners, vec!["existing-owner"]);
        assert_eq!(current.actionable.ranked[0].action, "resume-with-owner");
        std::fs::write(
            dir.path().join("plan.md"),
            "- [ ] Changed assertion
",
        )
        .unwrap();
        let revised = super::super::context(dir.path(), "plan.md").unwrap();
        assert!(revised.actionable.ranked.is_empty());
        assert!(revised
            .actionable
            .unknowns
            .iter()
            .any(|s| s.contains("historical")));
        assert_eq!(
            store.records().unwrap().len(),
            before,
            "context reads never claim or rewrite work"
        );
    }
}
