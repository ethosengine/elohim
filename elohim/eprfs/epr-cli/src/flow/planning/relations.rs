//! Derive edges on each read. The ledger's historical state remains unchanged.
use super::{FlowError, FlowResult, Query};
use crate::flow::{self, backlog, stations};
use cid::Cid;
use elohim_epr_rea::{CommitmentState, FlowRecord, ReaVerb};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
};

type Records = [(Cid, FlowRecord)];
type Stories = BTreeMap<String, BTreeSet<String>>;

pub(in crate::flow) struct Graph {
    pub edges: Vec<Value>,
    pub held: bool,
    pub truncated: bool,
}

fn edge(from: &str, to: &str, kind: &str, health: &str, required: bool) -> Value {
    json!({"from":from,"to":to,"kind":kind,"health":health,"required":required})
}

fn validator(root: &Path, records: &Records, stories: &Stories, check: &str) -> Value {
    let mut result = edge("", check, "validatedBy", "missing", true);
    let Some(tag) = check.strip_prefix("concern:") else {
        result["health"] = json!("pending");
        return result;
    };
    let Some(paths) = stories.get(tag) else {
        return result;
    };
    if paths.len() != 1 {
        result["health"] = json!("ambiguous");
        return result;
    }
    let Some(path) = paths.first() else {
        return result;
    };
    result["source"] = json!(path);
    let matches: Vec<_> = records.iter().filter_map(|(id,r)| match r {
        FlowRecord::Commitment(c) if c.state == CommitmentState::Active && c.provider.0 == "tool:a2o" &&
            matches!(c.resource_spec.classified_as.as_slice(),[kind,p] if kind=="a2o:scenario-green" && p==path)=>Some(id),
        _=>None
    }).collect();
    let [id] = matches.as_slice() else {
        if matches.len() > 1 {
            result["health"] = json!("ambiguous");
        }
        return result;
    };
    result["commitment"] = json!(id.to_string());
    let current = flow::body_cid_of_file(&root.join(path));
    let Some(event) = flow::fulfill::latest_check(records, id, check, current) else {
        result["health"] = json!("pending");
        return result;
    };
    result["occurredAt"] = json!(event.occurred_at);
    let mut dismissed = false;
    let mut actual = None;
    for (cid, r) in records {
        let FlowRecord::Event(e) = r else { continue };
        if Some(e.resource) != current
            || e.provider.0 != "ci:dataplane"
            || !matches!(e.classified_as.as_slice(), [tag] if tag == check)
        {
            continue;
        }
        dismissed |= e.action == ReaVerb::Dismiss;
        if std::ptr::eq(e, event) {
            actual = Some(cid.to_string());
        }
    }
    result["evidence"] = json!(actual);
    result["health"] = json!(if actual.is_none() {
        "stale"
    } else if event.action == ReaVerb::Dismiss {
        "regressed"
    } else if dismissed {
        "recovered"
    } else {
        "fulfilled"
    });
    result
}

pub(in crate::flow) fn context_checks(
    root: &Path,
    records: &Records,
    r: &flow::reconciliation::Reconciliation,
) -> Vec<Value> {
    let mut stories = None;
    let mut checks = Vec::new();
    for a in &r.assertions {
        if let Some(d) = a.station.as_ref().and_then(|s| s.declaration.as_ref()) {
            for check in &d.checks {
                let mut item = validator(
                    root,
                    records,
                    stories.get_or_insert_with(|| flow::walk::story_concerns(root)),
                    &check.id,
                );
                item["from"] = json!(a.gap_id);
                checks.push(item);
            }
        }
    }
    checks
}

// Traverse only resources reached through a visible local commitment. A
// resource use never consumes it or grants a sibling's acceptance.
fn resources(rows: &[Value], records: &Records, edges: &mut Vec<Value>) {
    let mut claims = BTreeMap::new();
    for row in rows {
        if let Some(id) = row["commitment"]
            .as_str()
            .and_then(|id| id.parse::<Cid>().ok())
        {
            claims.insert(id, super::string(&row["address"]));
        }
    }
    for e in edges.iter() {
        if let Some(id) = e["commitment"]
            .as_str()
            .and_then(|id| id.parse::<Cid>().ok())
        {
            claims.insert(id, super::string(&e["to"]));
        }
    }
    let mut processes = BTreeSet::new();
    for (cid, r) in records {
        match r {
            FlowRecord::Event(e)
                if matches!(e.action, ReaVerb::Produce | ReaVerb::Use | ReaVerb::Consume) =>
            {
                for from in e.fulfills.iter().filter_map(|id| claims.get(id)) {
                    let mut item = edge(
                        from,
                        &e.resource.to_string(),
                        e.action.as_action(),
                        "observed",
                        false,
                    );
                    item["event"] = json!(cid.to_string());
                    if let Some(p) = e.process {
                        processes.insert(p);
                        item["process"] = json!(p.to_string());
                    }
                    edges.push(item);
                }
            }
            FlowRecord::Commitment(c) if claims.contains_key(cid) => {
                let mut item = edge(
                    &claims[cid],
                    &cid.to_string(),
                    c.action.as_action(),
                    "planned",
                    false,
                );
                item["commitment"] = json!(cid.to_string());
                edges.push(item);
            }
            _ => {}
        }
    }
    for (id, r) in records {
        if let FlowRecord::Process(p) = r {
            if processes.contains(id) {
                for item in edges.iter_mut().filter(|e| e["process"] == id.to_string()) {
                    item["transforms"] = json!({"inputs":p.inputs.iter().map(ToString::to_string).collect::<Vec<_>>(),"outputs":p.outputs.iter().map(ToString::to_string).collect::<Vec<_>>()});
                }
            }
        }
    }
}

// Verify placement against a unique live item. Its identity alone says
// nothing about whether the product commitment has been delivered.
pub(super) fn placement(files: &[backlog::File], from: &str, target: &str) -> FlowResult<Value> {
    let mut link = edge(from, target, "satisfies", "missing", false);
    let Some((slug, row)) = backlog::parse_address(target) else {
        return Ok(link);
    };
    let mut found = files.iter().filter(|f| f.slug == slug);
    let Some(file) = found.next() else {
        return Ok(link);
    };
    if found.next().is_some() || row.is_some_and(|n| file.rows.duplicated.contains(&n)) {
        link["health"] = json!("ambiguous");
    } else if row.is_none_or(|n| file.rows.rows.iter().any(|r| r.number == n)) {
        link["intent"] = json!(backlog::intent_for(&slug, row)?.0.to_string());
        link["health"] = json!("verified");
    }
    Ok(link)
}

fn satisfied(e: &Value) -> bool {
    matches!(
        e["health"].as_str(),
        Some("fulfilled" | "accepted" | "recovered")
    )
}

fn walk(edges: &[Value], start: &str, reverse: bool, depth: usize) -> Graph {
    let (src, dst) = if reverse {
        ("to", "from")
    } else {
        ("from", "to")
    };
    let mut queue = VecDeque::from([(start.to_owned(), 0)]);
    let mut seen = BTreeSet::new();
    let mut graph = Graph {
        edges: Vec::new(),
        held: false,
        truncated: false,
    };
    while let Some((node, n)) = queue.pop_front() {
        if !seen.insert(node.clone()) {
            continue;
        }
        for e in edges.iter().filter(|e| e[src] == node) {
            if n >= depth || graph.edges.len() >= 512 {
                graph.truncated = true;
                graph.held |= e["required"] == true;
                continue;
            }
            let mut item = e.clone();
            if e["required"] == true {
                let next = super::string(&e[dst]);
                // A repeated node can also be a shared prerequisite. Test reachability
                // back to the current node before calling it a cycle.
                if seen.contains(&next) && reaches(edges, &next, &node, src, dst) {
                    item["health"] = json!("cycle");
                }
                graph.held |= !satisfied(&item);
                queue.push_back((next, n + 1));
            }
            graph.edges.push(item);
        }
    }
    graph
}

fn reaches(edges: &[Value], from: &str, to: &str, src: &str, dst: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo = vec![from.to_string()];
    while let Some(node) = todo.pop() {
        if node == to {
            return true;
        }
        if !seen.insert(node.clone()) {
            continue;
        }
        if seen.len() > 512 {
            return true;
        }
        todo.extend(
            edges
                .iter()
                .filter(|e| e["required"] == true && e[src] == node)
                .map(|e| super::string(&e[dst])),
        );
    }
    false
}

pub(in crate::flow) fn project(
    root: &Path,
    declared: &stations::Declared,
    records: &Records,
    q: &Query,
    rows: &mut [Value],
    text: &str,
) -> FlowResult<Graph> {
    let mut edges = Vec::new();
    let mut validators = BTreeMap::new();
    let stories = flow::walk::story_concerns(root);
    // Index declarations first, then inspect only the connected proof. An
    // unrelated commitment must neither cost an evidence fold nor affect rank.
    let mut selected: BTreeSet<_> = rows.iter().map(|r| super::string(&r["address"])).collect();
    let mut frontier = selected.clone();
    if let Some(id) = &q.station {
        frontier.insert(id.clone());
    }
    for _ in 0..q.depth {
        let mut next = BTreeSet::new();
        for s in &declared.stations {
            let Some(d) = &s.declaration else { continue };
            if frontier.contains(&s.address) {
                next.extend(d.after.iter().map(|n| stations::address(&s.habit, n)));
            }
            if q.impact
                && (d
                    .after
                    .iter()
                    .any(|n| frontier.contains(&stations::address(&s.habit, n)))
                    || d.checks.iter().any(|c| frontier.contains(&c.id)))
            {
                next.insert(s.address.clone());
            }
        }
        next.retain(|n| !selected.contains(n));
        if next.is_empty() {
            break;
        }
        selected.extend(next.iter().cloned());
        frontier = next;
    }
    let mut files = None;
    let mut states = BTreeMap::new();
    for s in declared
        .stations
        .iter()
        .filter(|s| selected.contains(&s.address))
    {
        let Some(d) = &s.declaration else { continue };
        for name in &d.after {
            let target = stations::address(&s.habit, name);
            let health = states.entry(target.clone()).or_insert_with(|| {
                declared.find(&target).map_or_else(
                    || "missing".to_string(),
                    |p| {
                        let state = flow::reconciliation::station_reading(root, records, p, &[]);
                        if state.contains("stale") {
                            "stale".into()
                        } else {
                            state
                        }
                    },
                )
            });
            edges.push(edge(&s.address, &target, "dependsOn", health, true));
        }
        for c in &d.checks {
            let mut item = validators
                .entry(c.id.clone())
                .or_insert_with(|| validator(root, records, &stories, &c.id))
                .clone();
            item["from"] = json!(s.address);
            item["specCid"] = json!(d.spec_cid);
            edges.push(item);
        }
        for target in &d.satisfies {
            let index = match &files {
                Some(index) => index,
                None => files.insert(backlog::files(root)?),
            };
            edges.push(placement(index, &s.address, target)?);
        }
    }
    let fm = flow::parse_frontmatter(text);
    for link in fm.list("enablesV1") {
        let Some((a, b)) = link.split_once(" -> ") else {
            return Err(FlowError::InvalidArguments(
                "enablesV1 requires supplier -> consumer".into(),
            ));
        };
        if declared.find(a).is_none() || declared.find(b).is_none() {
            return Err(FlowError::InvalidArguments(
                "unknown enabling station".into(),
            ));
        }
        edges.push(edge(b, a, "enabledBy", "opportunity", false));
    }
    if q.dependencies || q.impact {
        resources(rows, records, &mut edges);
    }
    if q.dependencies {
        for link in super::direct_links(text) {
            edges.push(edge("plan", &link, "related", "navigation", false));
        }
    }
    select_graph(q, rows, &edges)
}

fn select_graph(q: &Query, rows: &mut [Value], edges: &[Value]) -> FlowResult<Graph> {
    let mut roots = BTreeSet::new();
    for row in rows.iter_mut() {
        let address = super::string(&row["address"]);
        let g = walk(edges, &address, false, q.depth);
        row["closureHeld"] = json!(
            g.held
                || matches!(
                    row["action"].as_str(),
                    Some("held" | "revalidate" | "uncommitted")
                )
        );
        row["regressed"] = json!(g.edges.iter().any(|e| e["health"] == "regressed"));
        roots.insert(address);
    }
    if let Some(id) = &q.station {
        if !roots.contains(id)
            && !(q.impact
                && edges
                    .iter()
                    .any(|e| e["to"] == *id && roots.contains(&super::string(&e["from"]))))
        {
            return Err(FlowError::InvalidArguments(
                "station or validator outside planning scope".into(),
            ));
        }
        roots = BTreeSet::from([id.clone()]);
    }
    if q.station.is_none() && q.dependencies {
        roots.insert("plan".into());
    }
    let mut result = Graph {
        edges: Vec::new(),
        held: rows
            .iter()
            .any(|r| roots.contains(&super::string(&r["address"])) && r["closureHeld"] == true),
        truncated: false,
    };
    let mut included = BTreeSet::new();
    for id in roots {
        let g = walk(edges, &id, q.impact, q.depth);
        result.truncated |= g.truncated;
        result.held |= g.held;
        for e in g.edges {
            if included.insert((
                super::string(&e["from"]),
                super::string(&e["kind"]),
                super::string(&e["to"]),
                super::string(&e["event"]),
            )) {
                result.edges.push(e);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn environment_hold_follows_only_the_selected_station() {
        let mut rows = [
            json!({"address":"product/check", "action":"held"}),
            json!({"address":"plan/read", "action":"claimed"}),
        ];
        let select = |id: &str| Query {
            station: Some(id.into()),
            dependencies: true,
            depth: 8,
            ..Default::default()
        };
        assert!(
            select_graph(&select("product/check"), &mut rows, &[])
                .unwrap()
                .held
        );
        assert!(
            !select_graph(&select("plan/read"), &mut rows, &[])
                .unwrap()
                .held
        );
        assert_eq!(rows[0]["closureHeld"], true);
        assert_eq!(rows[1]["closureHeld"], false);
    }

    #[test]
    fn optional_opportunities_and_diamonds_do_not_block() {
        let mut es = vec![
            edge("a", "b", "enabledBy", "opportunity", false),
            edge("a", "c", "dependsOn", "accepted", true),
            edge("a", "d", "dependsOn", "accepted", true),
            edge("d", "c", "dependsOn", "accepted", true),
        ];
        assert!(!walk(&es, "a", false, 8).held);
        es.push(edge("c", "a", "dependsOn", "accepted", true));
        let g = walk(&es, "a", false, 8);
        assert!(g.held && g.edges.iter().any(|e| e["health"] == "cycle"));
        assert!(walk(&es, "a", false, 1).truncated);
    }
    #[test]
    fn placement_requires_one_current_backlog_intent() {
        let item = backlog::File {
            slug: "lens".into(),
            path: "lens.md".into(),
            declared: None,
            rows: backlog::rows("", false),
        };
        let files = [item.clone(), item];
        let resolve = |n, target| placement(&files[..n], "a", target).unwrap();
        assert_eq!(resolve(1, "backlog:lens")["health"], "verified");
        assert_eq!(resolve(1, "backlog:lens/row-1")["health"], "missing");
        assert_eq!(resolve(2, "backlog:lens")["health"], "ambiguous");
        assert!(resolve(2, "backlog:lens")["intent"].is_null());
    }
    #[test]
    fn ambiguous_check_does_not_pick_first_feature() {
        let stories = BTreeMap::from([("a".into(), BTreeSet::from(["one".into(), "two".into()]))]);
        let e = validator(Path::new("."), &[], &stories, "concern:a");
        assert_eq!(e["health"], "ambiguous");
        assert!(e["commitment"].is_null());
    }
}
