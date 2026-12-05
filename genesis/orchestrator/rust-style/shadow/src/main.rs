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

mod scan {
    use elohim_rust_style::scan;
    pub use scan::Finding;
    use std::{cell::RefCell, collections::BTreeMap};

    struct Fact {
        source: String,
        result: Result<Vec<Finding>, String>,
    }

    thread_local! {
        // No bytes or decisions survive the invocation. The path is part of each finding.
        static FACTS: RefCell<BTreeMap<String, Vec<Fact>>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn scan(path: &str, source: &str) -> Result<Vec<Finding>, String> {
        FACTS.with_borrow_mut(|facts| {
            let versions = facts.entry(path.to_owned()).or_default();
            if let Some(fact) = versions.iter().find(|fact| fact.source == source) {
                return fact.result.clone();
            }
            let result = scan::scan(path, source);
            versions.push(Fact {
                source: source.to_owned(),
                result: result.clone(),
            });
            result
        })
    }

    pub fn parsed_sources() -> usize {
        FACTS.with_borrow(|facts| facts.values().map(Vec::len).sum())
    }
}

#[derive(Serialize)]
struct ScopedReport {
    scope: String,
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
    let same = if old_status != Some(i32::from(result.status)) {
        false
    } else if let Some(report) = &result.report {
        let expected: serde_json::Value = serde_json::from_slice(&old.stdout)
            .map_err(|error| format!("v1 returned an invalid report: {error}"))?;
        serde_json::to_value(report).map_err(|error| error.to_string())? == expected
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
        result.status,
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
    let mut oracle = None;
    let mut scopes = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = PathBuf::from(args.next().ok_or("--root requires a path")?),
            "--base" => base = args.next().ok_or("--base requires a ref")?,
            "--head" => head = Some(args.next().ok_or("--head requires a ref")?),
            "--scope" => scopes.push(args.next().ok_or("--scope requires a path")?),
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
    let before = Snapshot::load(&root, Some(&base))?;
    let after = Snapshot::load(&root, head.as_deref())?;
    let target = head.as_deref().unwrap_or("working-tree");

    let mut reports = Vec::new();
    for scope in scopes {
        let result = if scope == "." {
            repository::compare(&before, &after, base.clone(), target.to_owned())
        } else if discipline::relative_path(&scope) {
            repository::compare(
                &scoped(&before, &scope),
                &scoped(&after, &scope),
                base.clone(),
                target.to_owned(),
            )
        } else {
            Err("scope must stay inside repository".into())
        };
        let (status, report, error) = match result {
            Ok(report) => (u8::from(!report.failures.is_empty()), Some(report), None),
            Err(error) => (2, None, Some(error)),
        };
        reports.push(ScopedReport {
            scope,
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
    if let Some(oracle) = oracle {
        eprintln!("[rust-style-shadow] method={method} preparations=1 parsed_sources={parsed_sources} prepared_ms={prepared_ms}");
        for report in &reports {
            if !paired_shadow(&oracle, &root, &base, head.as_deref(), report)? {
                status = 2;
            }
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "method": method,
            "preparations": 1,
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
