//! A bounded projection of the existing station read. The caller chooses a root.
//! A relation is an invitation to read another resource, never scope membership.
use super::{placement, stations, FlowError, FlowResult};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path, process::ExitCode};

mod convergence;
mod perspective;
pub(super) mod relations;

#[derive(Clone, Copy, Default)]
pub(super) struct Page {
    offset: usize,
    limit: usize,
}

impl Page {
    fn slice<T: serde::Serialize>(self, items: &[T]) -> Value {
        let start = self.offset.min(items.len());
        let end = start.saturating_add(self.limit).min(items.len());
        json!({"total":items.len(),"items":&items[start..end],
            "omitted":items.len()-(end-start),"nextOffset":(end<items.len()).then_some(end)})
    }
}

#[derive(Default)]
pub(super) struct Query {
    pub page: Page,
    perspective: Option<String>,
    station: Option<String>,
    focus: Option<String>,
    role: Option<String>,
    capability: Option<String>,
    explain: bool,
    pub(super) convergence: bool,
    impact: bool,
    dependencies: bool,
    depth: usize,
}

pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = super::parse_global(args)?;
    let mut page = Page {
        offset: 0,
        limit: 5,
    };
    let mut query = Query {
        depth: 8,
        ..Query::default()
    };
    let mut on = None;
    let mut inventory = false;
    let mut args = rest.iter();
    const USAGE: &str = "planning (--on <plan-or-habit-path> | --inventory) [--convergence] [--perspective focus|declaration] [--focus ADDRESS] [--role ROLE] [--capability HABIT] [--explain] [--dependencies|--impact] [--station ADDRESS] [--depth 1..32] [--limit 1..20] [--offset N] [--json]";
    if matches!(rest.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("epr flow {USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let usage = || FlowError::InvalidArguments(USAGE.into());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--on" if on.is_none() => on = Some(args.next().ok_or_else(usage)?.as_str()),
            "--inventory" if !inventory => inventory = true,
            "--perspective" if query.perspective.is_none() => {
                let name = args.next().ok_or_else(usage)?;
                if !matches!(name.as_str(), "focus" | "declaration") {
                    return Err(usage());
                }
                query.perspective = Some(name.clone());
            }
            "--station" => query.station = Some(args.next().ok_or_else(usage)?.clone()),
            "--focus" => query.focus = Some(args.next().ok_or_else(usage)?.clone()),
            "--role" => query.role = Some(args.next().ok_or_else(usage)?.clone()),
            "--capability" => query.capability = Some(args.next().ok_or_else(usage)?.clone()),
            "--convergence" => query.convergence = true,
            "--explain" => query.explain = true,
            "--dependencies" if !query.impact => query.dependencies = true,
            "--impact" if !query.dependencies => query.impact = true,
            "--depth" => {
                query.depth = args
                    .next()
                    .and_then(|a| a.parse().ok())
                    .filter(|n| (1..=32).contains(n))
                    .ok_or_else(usage)?
            }
            "--offset" => {
                page.offset = args.next().and_then(|v| v.parse().ok()).ok_or_else(usage)?
            }
            "--limit" => {
                page.limit = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|v| (1..=20).contains(v))
                    .ok_or_else(usage)?
            }
            _ => return Err(usage()),
        }
    }
    match (inventory, on) {
        (true, None)
            if query.perspective.is_none()
                && !query.impact
                && !query.dependencies
                && query.station.is_none() =>
        {
            if query.convergence {
                query.page = page;
                super::sprint::run_view(&opts.root, opts.json, None, Some(query))
            } else {
                let declared = stations::declared(&opts.root);
                stations::require_complete(&declared)?;
                inventory_view(&opts.root, page, opts.json, &declared, None)
            }
        }
        (false, Some(path)) => {
            query.page = page;
            super::sprint::run_view(&opts.root, opts.json, Some(path), Some(query))
        }
        _ => Err(usage()),
    }
}

fn direct_links(text: &str) -> Vec<String> {
    let fm = super::parse_frontmatter(text);
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    for key in ["relatedNodeIds", "traces", "refines", "cites"] {
        for raw in fm.list(key).iter().map(String::as_str).chain(fm.get(key)) {
            let target = super::cite_path(raw)
                .unwrap_or_else(|| raw.split('|').next().unwrap_or_default().trim().to_owned());
            if !target.is_empty() && seen.insert(target.clone()) {
                links.push(target);
            }
        }
    }
    links
}

fn print_page(label: &str, page: &Value, describe: impl Fn(&Value) -> String) {
    println!(
        "{label} · {} total · {} omitted",
        page["total"], page["omitted"]
    );
    for row in page["items"].as_array().into_iter().flatten() {
        let text = describe(row);
        let mut chars = text.chars().map(|c| if c.is_control() { ' ' } else { c });
        let short: String = chars.by_ref().take(160).collect();
        println!("  {short}{}", if chars.next().is_some() { "…" } else { "" });
    }
    if let Some(next) = page["nextOffset"].as_u64() {
        println!("  continue with --offset {next}");
    }
}

fn string(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub(super) struct View {
    pub meaning: Option<Value>,
    pub rows: Vec<Value>,
    pub summary: Value,
    pub issues: Vec<String>,
    pub peer_warnings: Vec<String>,
}

pub(super) fn render(
    root: &Path,
    path: &str,
    declared: &stations::Declared,
    query: Query,
    as_json: bool,
    mut view: View,
    records: &[(cid::Cid, elohim_epr_rea::FlowRecord)],
) -> FlowResult<ExitCode> {
    let page = query.page;
    let text = std::fs::read_to_string(root.join(path))?;
    let mut links = direct_links(&text);
    for s in declared.shown_at(path) {
        if let Some(d) = &s.declaration {
            links.extend(d.satisfies.iter().cloned());
        }
    }
    let mut report = perspective::authority(root, path, &query, super::arrival::now())?;
    let mut graph = relations::project(root, declared, records, &query, &mut view.rows, &text)?;
    // Keep prerequisites visible before navigational links, even on the first short page.
    graph.edges.sort_by_key(|edge| edge["required"] != true);
    perspective::rank(&query, &mut view.rows, records, &links)?;
    report["observer"] = view.summary["observer"].clone();
    report["peerEvidence"] = json!(if view.summary["peerHeads"] == 0
        || view.summary["peerHeads"] != view.summary["freshCompleteHeads"]
    {
        "inaccessible or incomplete"
    } else {
        "fresh disclosures only"
    });
    report["sourceCid"] = json!(eprfs_core::BlobCid::compute_raw(text.as_bytes())
        .as_cid()
        .to_string());
    // The shift checks scope issues and graph holds for its selected station.
    // A stale sibling disclosure is advisory and supplies no positive evidence.
    report["peerWarnings"] = page.slice(&view.peer_warnings);
    report["relations"] = page.slice(&graph.edges);
    report["closureHeld"] = json!(graph.held);
    report["truncated"] = json!(graph.truncated);
    report["depth"] = json!(query.depth);
    if let Some(id) = &query.station {
        report["commitment"] = view
            .rows
            .iter()
            .find(|r| r["address"] == *id)
            .map(|r| r["commitment"].clone())
            .unwrap_or_default();
    }
    let mut seen = BTreeSet::new();
    links.retain(|link| seen.insert(link.clone()));
    let base = json!({"version":"planning-flow@1","scope":path,"cid":super::body_cid(&text).to_string(),
        "offset":page.offset,"summary":view.summary,"stations":page.slice(&view.rows),
        "links":page.slice(&links),"issues":page.slice(&view.issues)});
    for (key, value) in base.as_object().into_iter().flatten() {
        report[key] = value.clone();
    }
    if let Some(m) = (!query.convergence)
        .then(|| super::meaning::adjacent(root, path))
        .flatten()
    {
        if !as_json {
            super::meaning::render(&m);
        }
        report["meaning"] = m;
    }
    if query.convergence {
        let reading = convergence::feature(root, path, &text, declared, &view, &query, &report)?;
        if !as_json {
            convergence::print_feature(&reading, query.explain);
        }
        report["convergence"] = reading;
    }
    if as_json {
        println!("{report}");
    } else {
        println!("{path} · {}", super::short_cid(&super::body_cid(&text)));
        println!(
            "Observer · {}",
            view.summary["observer"]
                .as_str()
                .unwrap_or("unidentified local device")
        );
        for key in ["device", "household"] {
            let c = &view.summary[key];
            println!(
                "{key} · {} accepted · {} fulfilled · {} claimed · {} without a visible claim",
                c["accepted"], c["fulfilled"], c["claimed"], c["no claim"]
            );
        }
        println!(
            "{} differences · {}/{} fresh peer disclosures · peer evidence is advisory",
            view.summary["differences"],
            view.summary["freshCompleteHeads"],
            view.summary["peerHeads"]
        );
        print_page("Stations", &report["stations"], |r| {
            format!(
                "{} · {} · device {} · household {}{}",
                string(&r["address"]),
                string(&r["action"]),
                string(&r["device"]),
                string(&r["household"]),
                if r["unsupportedTick"] == true {
                    " · unsupported tick"
                } else {
                    ""
                }
            )
        });
        println!(
            "Perspective {} · method {} · authority {} · closure held {}",
            report["perspective"],
            report["methodCid"],
            report["authorityCid"],
            report["closureHeld"]
        );
        if query.explain {
            print_page("Reasons", &report["stations"], |r| {
                format!("{} {}", r["address"], r["reasons"])
            });
        }
        if query.dependencies || query.impact {
            print_page("Relations", &report["relations"], |r| {
                format!(
                    "{} {} {} · {}",
                    string(&r["from"]),
                    string(&r["kind"]),
                    string(&r["to"]),
                    string(&r["health"])
                )
            });
            if graph.truncated {
                println!("Traversal incomplete. Increase --depth or select a narrower --station.");
            }
        }
        print_page("Direct links", &report["links"], string);
        if !view.peer_warnings.is_empty() {
            print_page("Peer warnings", &report["peerWarnings"], string);
        }
        if !view.issues.is_empty() {
            print_page("Issues", &report["issues"], string);
        }
        println!("Evidence · epr flow stations --sprint --on {path}");
    }
    Ok(ExitCode::SUCCESS)
}

fn support_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("");
    (name.starts_with("task-") && (name.ends_with("-report.md") || name.ends_with("-brief.md")))
        || name == "governed-retrieval-execution-report.md"
}

// A shared station counts once. A challenged tick in any included document
// remains visible even when another reference is open.
pub(super) fn inventory_members(
    root: &Path,
    declared: &stations::Declared,
) -> std::collections::BTreeMap<String, bool> {
    let mut members = std::collections::BTreeMap::new();
    for doc in placement::active_docs(root) {
        if support_file(&doc.path) {
            continue;
        }
        let mut ticks = std::collections::BTreeMap::new();
        for line in declared
            .lines
            .iter()
            .filter(|l| l.path == doc.path && l.class == stations::LineClass::Reference)
        {
            *ticks.entry(&line.address).or_insert(false) |= line.ticked;
        }
        for station in declared.shown_at(&doc.path) {
            if station.declaration.is_some() {
                *members.entry(station.address.clone()).or_insert(false) |= ticks
                    .get(&station.address)
                    .copied()
                    .unwrap_or(station.ticked);
            }
        }
    }
    members
}

pub(super) fn inventory_view(
    root: &Path,
    page: Page,
    as_json: bool,
    declared: &stations::Declared,
    evidence: Option<&View>,
) -> FlowResult<ExitCode> {
    let docs = placement::active_docs(root);
    let coverage = super::stasis::coverage_for(root, &docs);
    let mut rows = Vec::new();
    let mut placed = 0usize;
    let mut population = convergence::Population::default();
    let method = evidence
        .is_some()
        .then(|| convergence::method(root))
        .transpose()?;
    for doc in docs {
        let text = std::fs::read_to_string(root.join(&doc.path))?;
        let fm = super::parse_frontmatter(&text);
        let status = fm.get("status").unwrap_or("unspecified").to_lowercase();
        let named = declared.shown_at(&doc.path);
        let governed = named.iter().filter(|s| s.declaration.is_some()).count();
        placed += usize::from(governed > 0);
        let issues = declared.unplaced_in(&doc.path).count()
            + declared.collisions_in(&doc.path).count()
            + declared
                .lines
                .iter()
                .filter(|l| {
                    l.path == doc.path
                        && (l.class != stations::LineClass::Reference || l.differs.is_some())
                })
                .count();
        let captured = !coverage.uncaptured_docs.iter().any(|d| d.path == doc.path);
        let priority = match status.as_str() {
            "active" | "in-flight" | "in-progress" | "wip" if governed == 0 || issues > 0 => 0,
            _ if !captured || issues > 0 => 1,
            _ if governed == 0 => 2,
            _ => 3,
        };
        let mut row = json!({"path":doc.path,"status":status,"captured":captured,
            "named":named.len(),"declared":governed,"issues":issues,"directLinks":direct_links(&text).len()});
        if let Some(m) = &method {
            row["convergence"] = population.observe(root, &doc.path, &text, declared, m, issues);
        }
        rows.push((priority, doc.path.clone(), row));
    }
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let docs: Vec<_> = rows.into_iter().map(|(_, _, r)| r).collect();
    let mut report = json!({"version":"planning-inventory@1","scope":"placement active plans and specs",
        "total":docs.len(),"captured":coverage.captured,"withDeclaredStations":placed,
        "offset":page.offset,"documents":page.slice(&docs)});
    if let Some(m) = method {
        report["convergence"] = population.finish(m, evidence);
        if !as_json {
            convergence::print_population(&report["convergence"]);
        }
    }
    if as_json {
        println!("{report}");
    } else {
        println!(
            "Active plans and specs · {} captured · {placed} directly reference declared stations",
            coverage.captured
        );
        print_page("Documents", &report["documents"], |r| {
            format!(
                "{} · {} · {} declared · {} issues",
                string(&r["path"]),
                string(&r["status"]),
                r["declared"],
                r["issues"]
            )
        });
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pagination_is_bounded_even_past_end() {
        let page = Page {
            limit: 2,
            offset: 1,
        }
        .slice(&[1, 2, 3, 4]);
        assert_eq!(
            page,
            json!({"items":[2,3],"total":4,"omitted":2,"nextOffset":3})
        );
        assert_eq!(
            Page {
                limit: 20,
                offset: usize::MAX
            }
            .slice(&[1])["items"],
            json!([])
        );
    }
    #[test]
    fn links_are_direct_and_deduplicated() {
        let t="---\nrelatedNodeIds: [a, b]\nrefines: a\ncites:\n  - 'slug | desc | path: other.md'\n---\n[incidental](ignored)";
        assert_eq!(direct_links(t), vec!["a", "b", "other.md"]);
    }
}
