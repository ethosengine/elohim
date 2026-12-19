//! Run-scoped preparation for the proposed successor. The v1 binary is the shadow authority.

// Compile the same repository evaluator against a scanner that keeps facts for this process.
// The existing executable and its pinned sources keep their original scanner and authority.
#[path = "../../src/repository.rs"]
pub mod repository;

use elohim_rust_style::discipline;
use eprfs_core::BlobCid;
use repository::{Report, Snapshot};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};

#[path = "../../checks/src/scan.rs"]
pub mod companion;

mod scan {
    use super::companion;
    use elohim_rust_style::scan;
    pub use scan::Finding;
    use std::{cell::RefCell, collections::BTreeMap};

    struct Fact {
        rule: Option<companion::Rule>,
        source: String,
        result: Result<Vec<Finding>, String>,
    }

    thread_local! {
        // No bytes or decisions survive the invocation. The path is part of each finding.
        static FACTS: RefCell<BTreeMap<String, Vec<Fact>>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn scan(path: &str, source: &str) -> Result<Vec<Finding>, String> {
        FACTS.with_borrow_mut(|facts| {
            let rule = companion::active_rule();
            let versions = facts.entry(path.to_owned()).or_default();
            if let Some(fact) = versions
                .iter()
                .find(|fact| fact.rule == rule && fact.source == source)
            {
                return fact.result.clone();
            }
            let result = if rule.is_some() {
                companion::scan(path, source)
            } else {
                scan::scan(path, source)
            };
            versions.push(Fact {
                rule,
                source: source.to_owned(),
                result: result.clone(),
            });
            result
        })
    }

    pub fn parsed_sources() -> usize {
        FACTS.with_borrow(|facts| {
            facts
                .values()
                .flatten()
                .filter(|fact| fact.rule.is_none())
                .count()
        })
    }
}

#[derive(Serialize)]
struct ScopedReport {
    scope: String,
    primary_status: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    checks: Option<std::collections::BTreeMap<&'static str, Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checks_error: Option<String>,
    status: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    report: Option<Report>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn scoped(snapshot: &Snapshot, scope: &str) -> Snapshot {
    let prefix = format!("{scope}/");
    Snapshot {
        files: snapshot
            .files
            .iter()
            .filter(|(path, _)| {
                scope == "."
                    || !path.ends_with(".rs")
                    || path.as_str() == scope
                    || path.starts_with(&prefix)
            })
            .map(|(path, body)| (path.clone(), body.clone()))
            .collect(),
    }
}

fn paired_shadow(
    oracle: &Path,
    root: &Path,
    base: &str,
    head: Option<&str>,
    result: &ScopedReport,
) -> Result<bool, String> {
    let mut checker = Command::new("timeout");
    checker
        .args(["--foreground", "--kill-after=1s", "119s"])
        .arg(oracle);
    checker
        .arg("--root")
        .arg(root)
        .args(["--base", base, "--scope", &result.scope, "--json"]);
    if let Some(head) = head {
        checker.args(["--head", head]);
    }
    let old = checker.output().map_err(|error| error.to_string())?;
    let old_status = old.status.code();
    if matches!(old_status, Some(124 | 137)) {
        return Err("shadow timed out after 120s".into());
    }
    let same = if old_status != Some(i32::from(result.primary_status)) {
        false
    } else if let Some(report) = &result.report {
        let expected = serde_json::to_string_pretty(report).map_err(|error| error.to_string())?;
        old.stdout == format!("{expected}\n").as_bytes()
    } else {
        let diagnostic = String::from_utf8_lossy(&old.stderr);
        diagnostic
            .trim_end()
            .strip_prefix("[rust-style] UNMEASURED: ")
            == result.error.as_deref()
    };
    eprintln!(
        "[rust-style-shadow] scope={:?} base={base} head={} v1={} v2={} parity={}",
        result.scope,
        head.unwrap_or("working-tree"),
        old_status.map_or_else(|| "signal".to_owned(), |status| status.to_string()),
        result.primary_status,
        if same { "match" } else { "different" },
    );
    Ok(same)
}

fn method_bytes() -> Result<String, String> {
    let v1 = BlobCid::compute_raw(&discipline::method_bytes()?);
    let source = BlobCid::compute_raw(include_bytes!("main.rs"));
    let method = serde_yaml::to_value(serde_json::json!({
        "format": "epr-rust-style-method@2",
        "checker": "elohim-rust-style",
        "version": env!("CARGO_PKG_VERSION"),
        "predecessor": v1,
        "terms": "inherited from the predecessor",
        "sources": {
            "shadow/src/main.rs": source,
            "checks/src/scan.rs": BlobCid::compute_raw(include_bytes!("../../checks/src/scan.rs")),
            "shadow/Cargo.toml": BlobCid::compute_raw(include_bytes!("../Cargo.toml")),
            "shadow/Cargo.lock": BlobCid::compute_raw(include_bytes!("../Cargo.lock")),
        },
    }))
    .map_err(|error| error.to_string())?;
    eprfs_meta::canonical_json(&method).map_err(|error| error.to_string())
}

fn run() -> Result<u8, String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--export-method"] {
        print!("{}", method_bytes()?);
        return Ok(0);
    }
    let method = BlobCid::compute_raw(method_bytes()?.as_bytes());
    if args == ["--method-cid"] {
        println!("{method}");
        return Ok(0);
    }
    let mut args = args.into_iter();
    let mut root = PathBuf::from(".");
    let mut base = "origin/dev".to_owned();
    let mut head = None;
    let mut checks_oracle = None;
    let mut companions = false;
    let mut oracle = None;
    let mut scopes = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = PathBuf::from(args.next().ok_or("--root requires a path")?),
            "--base" => base = args.next().ok_or("--base requires a ref")?,
            "--head" => head = Some(args.next().ok_or("--head requires a ref")?),
            "--scope" => scopes.push(args.next().ok_or("--scope requires a path")?),
            "--companions" => companions = true,
            "--against-checks" => {
                companions = true;
                checks_oracle = Some(PathBuf::from(args.next().ok_or("missing checks binary")?));
            }
            "--against" => {
                oracle = Some(PathBuf::from(
                    args.next().ok_or("--against requires the v1 binary")?,
                ))
            }
            "--help" => {
                println!("epr-rust-style-v2 --root PATH [--base REF] [--head REF] [--scope PATH]… [--against V1]\nepr-rust-style-v2 --export-method\nEmits a JSON report for each scope. Exit 1 = violations, 2 = unmeasured or shadow disagreement.");
                return Ok(0);
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if scopes.is_empty() {
        scopes.push(".".into());
    }
    let started = Instant::now();
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let head = head
        .map(|revision| repository::commit(&root, &revision))
        .transpose()?;
    let base = repository::merge_base(&root, &base, head.as_deref().unwrap_or("HEAD"))?;
    let mut preparations = 0;
    let mut prepare = || -> Result<_, String> {
        let before = Snapshot::load(&root, Some(&base))?;
        let after = Snapshot::load(&root, head.as_deref())?;
        preparations += 1;
        Ok((before, after))
    };
    let (before, after) = prepare()?;
    let target = head.as_deref().unwrap_or("working-tree");

    let mut reports = Vec::new();
    for scope in scopes {
        let pair;
        let valid = scope == "." || discipline::relative_path(&scope);
        let (old, new) = if scope == "." || !valid {
            (&before, &after)
        } else {
            pair = (scoped(&before, &scope), scoped(&after, &scope));
            (&pair.0, &pair.1)
        };
        let result = if valid {
            repository::compare(old, new, base.clone(), target.to_owned())
        } else {
            Err("scope must stay inside repository".into())
        };
        let (status, report, error) = match result {
            Ok(report) => (u8::from(!report.failures.is_empty()), Some(report), None),
            Err(error) => (2, None, Some(error)),
        };
        let mut checks = None;
        let mut checks_error = None;
        let primary_status = status;
        let mut status = status;
        if companions && primary_status < 2 {
            let mut rows = std::collections::BTreeMap::new();
            for rule in [companion::Rule::Safety, companion::Rule::Format] {
                match rule.compare(old, new, &base, target) {
                    Ok(row) => {
                        status = status.max(u8::from(!row.failures.is_empty()));
                        rows.insert(rule.id(), row);
                    }
                    Err(reason) => {
                        checks_error = Some(reason);
                        status = 2;
                        break;
                    }
                }
            }
            if checks_error.is_none() {
                checks = Some(rows);
            }
        }
        reports.push(ScopedReport {
            scope,
            primary_status,
            checks,
            checks_error,
            status,
            report,
            error,
        });
    }
    let mut status = reports
        .iter()
        .map(|report| report.status)
        .max()
        .unwrap_or(0);
    let prepared_ms = started.elapsed().as_millis();
    let parsed_sources = scan::parsed_sources();
    let companion_parses = companion::parse_count();
    if let Some(oracle) = oracle {
        eprintln!("[rust-style-shadow] method={method} preparations={preparations} parsed_sources={parsed_sources} companion_parses={companion_parses} prepared_ms={prepared_ms}");
        for report in &reports {
            if !paired_shadow(&oracle, &root, &base, head.as_deref(), report)? {
                status = 2;
            }
        }
    }
    if let Some(binary) = checks_oracle {
        for row in &reports {
            if row.primary_status == 2 {
                continue;
            }
            let mut cmd = Command::new(&binary);
            cmd.arg("--root")
                .arg(&root)
                .args(["--base", &base, "--scope", &row.scope, "--json"]);
            if let Some(head) = &head {
                cmd.args(["--head", head]);
            }
            let output = cmd.output().map_err(|e| e.to_string())?;
            let same = if let Some(rows) = &row.checks {
                let code = i32::from(rows.values().any(|r| !r.failures.is_empty()));
                let expected = serde_json::to_string(rows).map_err(|e| e.to_string())?;
                output.status.code() == Some(code)
                    && output.stdout == format!("{expected}\n").as_bytes()
            } else {
                output.status.code() == Some(2)
                    && row.checks_error.as_ref().is_some_and(|e| {
                        output.stderr
                            == format!("[rust-style] auxiliary checks UNMEASURED: {e}\n").as_bytes()
                    })
            };
            eprintln!(
                "[rust-style-shadow] scope={:?} companion parity={same}",
                row.scope
            );
            if !same {
                status = 2;
            }
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "method": method,
            "preparations": preparations,
            "companion_parses": companion_parses,
            "parsed_sources": parsed_sources,
            "prepared_ms": prepared_ms,
            "scopes": reports,
        })
    );
    Ok(status)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("[rust-style-v2] UNMEASURED: {error}");
            ExitCode::from(2)
        }
    }
}
