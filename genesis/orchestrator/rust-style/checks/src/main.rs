//! Additive reach checks. The addressed v1 scanner and its evidence remain unchanged.
use elohim_rust_style::discipline;
use std::{path::PathBuf, process::ExitCode};

#[path = "../../src/repository.rs"]
pub mod repository;
mod scan;

fn run() -> Result<bool, String> {
    let mut root = PathBuf::from(".");
    let mut base = "origin/dev".to_owned();
    let mut head = None;
    let mut scope = None;
    let mut json = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = args.next().ok_or("missing root")?.into(),
            "--base" => base = args.next().ok_or("missing base")?,
            "--head" => head = Some(args.next().ok_or("missing head")?),
            "--scope" => scope = Some(args.next().ok_or("missing scope")?),
            "--json" => json = true,
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let base = repository::merge_base(&root, &base, head.as_deref().unwrap_or("HEAD"))?;
    let head = head.map(|h| repository::commit(&root, &h)).transpose()?;
    let mut before = repository::Snapshot::load(&root, Some(&base))?;
    let mut after = repository::Snapshot::load(&root, head.as_deref())?;
    if let Some(dir) = scope.as_deref().filter(|s| *s != ".") {
        if !discipline::relative_path(dir) {
            return Err("invalid scope".into());
        }
        let prefix = format!("{dir}/");
        for tree in [&mut before, &mut after] {
            tree.files.retain(|path, _| {
                !path.ends_with(".rs") || path == dir || path.starts_with(&prefix)
            });
        }
    }
    let mut reports = std::collections::BTreeMap::new();
    let head = head.unwrap_or_else(|| "working-tree".into());
    for rule in [scan::Rule::Safety, scan::Rule::Format] {
        let report = rule.compare(&before, &after, &base, &head)?;
        if !json {
            let prior: usize = report.crates.values().map(|c| c.before).sum();
            eprintln!(
                "[rust-style] {}: {} files, debt {prior} -> {}",
                rule.id(),
                report.scanned_files,
                report.findings.len()
            );
            for failure in &report.failures {
                eprintln!("[rust-style] {} REFUSED {failure}", rule.id());
            }
        }
        reports.insert(rule.id(), report);
    }
    if std::env::var("RUST_STYLE_TIMING").as_deref() == Ok("1") {
        eprintln!("[rust-style] companion_parses={}", scan::parse_count());
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&reports).map_err(|e| e.to_string())?
        );
    }
    Ok(reports.values().all(|r| r.failures.is_empty()))
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("[rust-style] auxiliary checks UNMEASURED: {e}");
            ExitCode::from(2)
        }
    }
}
