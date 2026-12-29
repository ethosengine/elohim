//! A bounded projection of the existing station read. The caller chooses a root.
//! A relation is an invitation to read another resource, never scope membership.
use super::{placement, stations, FlowError, FlowResult};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path, process::ExitCode};

#[derive(Clone, Copy)]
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

pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = super::parse_global(args)?;
    let mut page = Page {
        offset: 0,
        limit: 5,
    };
    let mut on = None;
    let mut inventory = false;
    let mut args = rest.iter();
    let usage = || {
        FlowError::InvalidArguments("planning (--on <plan-or-habit-path> | --inventory) [--limit 1..20] [--offset N] [--json]".into())
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--on" if on.is_none() => on = Some(args.next().ok_or_else(usage)?.as_str()),
            "--inventory" if !inventory => inventory = true,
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
        (true, None) => inventory_view(&opts.root, page, opts.json),
        (false, Some(path)) => {
            super::sprint::run_view(&opts.root, opts.json, Some(path), Some(page))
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
    pub rows: Vec<Value>,
    pub summary: Value,
    pub issues: Vec<String>,
}

pub(super) fn render(
    root: &Path,
    path: &str,
    declared: &stations::Declared,
    page: Page,
    as_json: bool,
    mut view: View,
) -> FlowResult<ExitCode> {
    let text = std::fs::read_to_string(root.join(path))?;
    let mut links = direct_links(&text);
    for s in declared.shown_at(path) {
        if let Some(d) = &s.declaration {
            links.extend(d.satisfies.iter().cloned());
        }
    }
    // Keep the sprint's declaration order within each group. Alphabetical
    // ordering can put a dependent station on an earlier page than its input.
    view.rows.sort_by_key(|r| r["action"] == "accepted");
    let mut seen = BTreeSet::new();
    links.retain(|link| seen.insert(link.clone()));
    let mut report = json!({"version":"planning-flow@1","scope":path,"cid":super::body_cid(&text).to_string(),
        "offset":page.offset,"summary":view.summary,"stations":page.slice(&view.rows),
        "links":page.slice(&links),"issues":page.slice(&view.issues)});
    if let Some(m) = super::meaning::adjacent(root, path) {
        if !as_json {
            super::meaning::render(&m);
        }
        report["meaning"] = m;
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
        print_page("Direct links", &report["links"], string);
        if !view.issues.is_empty() {
            print_page("Issues", &report["issues"], string);
        }
        println!("Evidence · epr flow stations --sprint --on {path}");
    }
    Ok(ExitCode::SUCCESS)
}

fn inventory_view(root: &Path, page: Page, as_json: bool) -> FlowResult<ExitCode> {
    let declared = stations::declared(root);
    stations::require_complete(&declared)?;
    let docs = placement::active_docs(root);
    let coverage = super::stasis::coverage_for(root, &docs);
    let mut rows = Vec::new();
    let mut placed = 0usize;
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
        rows.push((priority,doc.path.clone(),json!({"path":doc.path,"status":status,"captured":captured,
            "named":named.len(),"declared":governed,"issues":issues,"directLinks":direct_links(&text).len()})));
    }
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let docs: Vec<_> = rows.into_iter().map(|(_, _, r)| r).collect();
    let report = json!({"version":"planning-inventory@1","scope":"placement active plans and specs",
        "total":docs.len(),"captured":coverage.captured,"withDeclaredStations":placed,
        "offset":page.offset,"documents":page.slice(&docs)});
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
