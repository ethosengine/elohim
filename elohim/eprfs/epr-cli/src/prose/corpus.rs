//! `epr prose fingerprint`: measure a sample set, and write the benchmark file made from it.
//!
//! A manifest is one JSON object per line ([`Entry`]). Each sample's bytes must have the sha256
//! its line names, or nothing is written. The benchmark holds the measured numbers and the
//! citations; no sample text and no local path goes into it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use eprfs_core::BlobCid;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::extract::{DocKind, Document};
use super::rules::{load_atom, style_lists, RuleKind, PROSE_RULES_DIR};
use super::style::{
    measure_paragraphs, side_by_side, Benchmark, Fingerprint, Lists, Measure, Sample,
};
use super::{collect, USAGE};
use crate::frames::{load_ontology, Folder};

/// Word shapes listed in the human reading when `--top` is not given.
const DEFAULT_SHAPES: usize = 20;

/// One manifest line. `path` is relative to the manifest; `words` is the collector's own count
/// and is not read, because the benchmark records the words measured here. Any other key is the
/// collector's own record keeping and is ignored: a manifest is a working file, not an atom.
#[derive(Debug, Clone, Deserialize)]
struct Entry {
    path: PathBuf,
    title: String,
    source: String,
    url: String,
    licence: String,
    sha256: String,
}

struct Args {
    paths: Vec<PathBuf>,
    manifest: Option<PathBuf>,
    benchmark_out: Option<PathBuf>,
    id: Option<String>,
    note: String,
    pin_rule: Option<PathBuf>,
    json: bool,
    top: usize,
    rules: Option<PathBuf>,
    root: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        paths: Vec::new(),
        manifest: None,
        benchmark_out: None,
        id: None,
        note: String::new(),
        pin_rule: None,
        json: false,
        top: DEFAULT_SHAPES,
        rules: None,
        root: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--json" => parsed.json = true,
            "--manifest" => parsed.manifest = Some(PathBuf::from(value("--manifest")?)),
            "--benchmark-out" => {
                parsed.benchmark_out = Some(PathBuf::from(value("--benchmark-out")?));
            }
            "--id" => parsed.id = Some(value("--id")?),
            "--note" => parsed.note = value("--note")?,
            "--pin-rule" => parsed.pin_rule = Some(PathBuf::from(value("--pin-rule")?)),
            "--top" => {
                let raw = value("--top")?;
                parsed.top = raw
                    .parse()
                    .map_err(|_| format!("--top expects a number, not `{raw}`"))?;
            }
            "--rules" => parsed.rules = Some(PathBuf::from(value("--rules")?)),
            "--root" => parsed.root = Some(PathBuf::from(value("--root")?)),
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option `{flag}`\n{USAGE}"));
            }
            path => parsed.paths.push(PathBuf::from(path)),
        }
    }
    if parsed.paths.is_empty() == parsed.manifest.is_none() {
        return Err(format!(
            "name paths or a --manifest, one of the two\n{USAGE}"
        ));
    }
    if parsed.benchmark_out.is_some() && (parsed.manifest.is_none() || parsed.id.is_none()) {
        return Err("--benchmark-out needs a --manifest (the citations) and an --id".into());
    }
    if parsed.benchmark_out.is_none() && (parsed.id.is_some() || parsed.pin_rule.is_some()) {
        return Err("--id and --pin-rule go with --benchmark-out".into());
    }
    Ok(parsed)
}

/// One sample read and measured, under the source it is grouped by.
struct Measured {
    source: String,
    sample: Option<Sample>,
    paragraphs: Vec<Measure>,
}

fn measure_text(
    text: &str,
    path: &Path,
    lists: &Lists,
    folder: &Folder,
) -> Result<Vec<Measure>, String> {
    let kind = DocKind::of(path)
        .ok_or_else(|| format!("{} is not a .md, .feature or .txt file", path.display()))?;
    Ok(measure_paragraphs(
        &Document::parse(text, kind, folder),
        lists,
    ))
}

/// Every sample of a manifest, verified and measured, in manifest order.
fn read_manifest(manifest: &Path, lists: &Lists, folder: &Folder) -> Result<Vec<Measured>, String> {
    let raw = fs::read_to_string(manifest)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let base = manifest.parent().unwrap_or(Path::new(""));
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (n, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let at = |m: String| format!("{} line {}: {m}", manifest.display(), n + 1);
        let entry: Entry = serde_json::from_str(line).map_err(|e| at(e.to_string()))?;
        let path = base.join(&entry.path);
        let bytes = fs::read(&path)
            .map_err(|e| at(format!("cannot read sample {}: {e}", path.display())))?;
        let actual = format!("{:x}", Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            return Err(at(format!(
                "sample {} has sha256 {actual}, not the {} the manifest names",
                path.display(),
                entry.sha256
            )));
        }
        if !seen.insert(actual.clone()) {
            return Err(at(format!("sample {} is listed twice", path.display())));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| at(format!("sample {} is not UTF-8", path.display())))?;
        let paragraphs = measure_text(&text, &path, lists, folder).map_err(at)?;
        out.push(Measured {
            source: entry.source.clone(),
            sample: Some(Sample {
                title: entry.title,
                source: entry.source,
                url: entry.url,
                licence: entry.licence,
                sha256: actual,
                words: paragraphs.iter().map(Measure::words).sum(),
            }),
            paragraphs,
        });
    }
    if out.is_empty() {
        return Err(format!("{} lists no sample", manifest.display()));
    }
    Ok(out)
}

/// The benchmark a manifest's samples make.
fn benchmark(
    id: String,
    note: String,
    samples: &[Measured],
    lists: &Lists,
) -> Result<Benchmark, String> {
    let citations = samples.iter().filter_map(|m| m.sample.clone()).collect();
    Benchmark::build(id, note, citations, &grouped(samples), lists)
}

/// The benchmark one manifest makes, built in memory.
#[cfg(test)]
pub(super) fn rebuild(
    manifest: &Path,
    id: &str,
    note: &str,
    lists: &Lists,
    folder: &Folder,
) -> Result<Benchmark, String> {
    let samples = read_manifest(manifest, lists, folder)?;
    benchmark(id.into(), note.into(), &samples, lists)
}

/// Every source's paragraphs, by name, in sample order.
fn grouped(samples: &[Measured]) -> BTreeMap<String, Vec<&Measure>> {
    let mut sources: BTreeMap<String, Vec<&Measure>> = BTreeMap::new();
    for m in samples {
        sources
            .entry(m.source.clone())
            .or_default()
            .extend(&m.paragraphs);
    }
    sources
}

/// One fingerprint per source, by name, then the pooled one.
fn by_source(
    samples: &[Measured],
    pooled: &Fingerprint,
    lists: &Lists,
) -> Vec<(String, Fingerprint)> {
    let mut rows: Vec<(String, Fingerprint)> = grouped(samples)
        .into_iter()
        .map(|(source, paragraphs)| {
            let texts = samples.iter().filter(|m| m.source == source).count();
            let print = Fingerprint::of(paragraphs.into_iter(), lists);
            (format!("{source} ({texts})"), print)
        })
        .collect();
    rows.push((format!("ALL ({})", samples.len()), pooled.clone()));
    rows
}

/// Write `cid` into a style-benchmark atom's `benchmark_ref`, leaving every other byte alone.
fn pin_rule(atom_path: &Path, cid: &str) -> Result<(), String> {
    let (atom, _) = load_atom(atom_path).map_err(|e| e.to_string())?;
    let old = match (&atom.kind, &atom.benchmark_ref) {
        (RuleKind::StyleBenchmark, Some(reference)) => reference.cid.as_str(),
        _ => {
            return Err(format!(
                "{} is not a style-benchmark rule",
                atom_path.display()
            ))
        }
    };
    let raw = fs::read_to_string(atom_path)
        .map_err(|e| format!("cannot read {}: {e}", atom_path.display()))?;
    let (from, to) = (format!("\"{old}\""), format!("\"{cid}\""));
    if raw.matches(&from).count() != 1 {
        return Err(format!(
            "{} does not hold its benchmark CID exactly once; pin {cid} by hand",
            atom_path.display()
        ));
    }
    fs::write(atom_path, raw.replace(&from, &to))
        .map_err(|e| format!("cannot write {}: {e}", atom_path.display()))
}

/// `epr prose fingerprint`.
pub(super) fn fingerprint(args: &[String]) -> Result<ExitCode, String> {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let args = parse_args(args)?;
    let root = match &args.root {
        Some(root) => root.clone(),
        None => {
            let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
            crate::git::discover_root(&cwd).map_err(|e| e.to_string())?
        }
    };
    let rules_dir = args
        .rules
        .clone()
        .unwrap_or_else(|| root.join(PROSE_RULES_DIR));
    let (ontology, _) = load_ontology(&root).map_err(|e| e.to_string())?;
    let folder = Folder::new(&ontology);
    let lists = style_lists(&rules_dir).map_err(|e| e.to_string())?;
    if lists.function_words.is_empty() {
        eprintln!(
            "epr prose fingerprint: no style-benchmark rule under {} lists function words, so \
             neither they nor word shapes are measured",
            rules_dir.display()
        );
    }
    let samples = match &args.manifest {
        Some(manifest) => read_manifest(manifest, &lists, &folder)?,
        None => {
            let mut files = Vec::new();
            for path in &args.paths {
                collect(path, &mut files)?;
            }
            files.sort();
            files.dedup();
            files
                .iter()
                .map(|file| {
                    let text = fs::read_to_string(file)
                        .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
                    Ok(Measured {
                        source: file.display().to_string(),
                        sample: None,
                        paragraphs: measure_text(&text, file, &lists, &folder)?,
                    })
                })
                .collect::<Result<_, String>>()?
        }
    };
    let pooled = Fingerprint::of(samples.iter().flat_map(|m| &m.paragraphs), &lists);
    if args.json {
        let text = serde_json::to_string_pretty(&pooled).map_err(|e| e.to_string())?;
        println!("{text}");
    } else {
        if samples.len() > 1 {
            println!("{}", side_by_side(&by_source(&samples, &pooled, &lists)));
        }
        print!("{}", pooled.text(args.top));
    }
    if let (Some(out), Some(id)) = (&args.benchmark_out, args.id) {
        let text = benchmark(id, args.note, &samples, &lists)?.file_text()?;
        fs::write(out, &text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        let cid = BlobCid::compute_bytes(text.as_bytes()).to_string();
        // Apart from the measurement, so `--json` stays one JSON document on stdout.
        eprintln!("benchmark: {} {cid}", out.display());
        if let Some(atom) = &args.pin_rule {
            pin_rule(atom, &cid)?;
            eprintln!("pinned in: {}", atom.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::tests_support::folder;

    fn lists() -> Lists {
        Lists::new(
            ["the", "not", "a", "but"].map(String::from).into(),
            &[].into(),
        )
    }

    fn line(path: &str, source: &str, text: &str) -> String {
        serde_json::json!({
            "path": path, "title": path, "source": source, "url": "https://example.org/",
            "licence": "CC0-1.0", "sha256": format!("{:x}", Sha256::digest(text)), "words": 9,
            "retrieved": "2026-12-21",
        })
        .to_string()
    }

    #[test]
    fn a_manifest_becomes_a_benchmark_of_numbers_and_citations() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = ("The secretword sat; it slept.\n", "Not a dog but a cat.\n");
        fs::write(dir.path().join("one.txt"), one).unwrap();
        fs::write(dir.path().join("two.md"), two).unwrap();
        let manifest = dir.path().join("manifest.jsonl");
        let lines = [line("one.txt", "A", one), line("two.md", "B", two)];
        fs::write(&manifest, lines.join("\n")).unwrap();
        let samples = read_manifest(&manifest, &lists(), &folder()).unwrap();
        let built = benchmark("prose-benchmark-t".into(), "n".into(), &samples, &lists()).unwrap();
        assert_eq!(built.summary.words, 11);
        assert_eq!(built.sources, ["A", "B"]);
        assert_eq!(built.samples[0].words, 5);
        let text = built.file_text().unwrap();
        assert!(
            !text.contains("secretword") && !text.contains("sat"),
            "{text}"
        );
        let pooled = Fingerprint::of(samples.iter().flat_map(|m| &m.paragraphs), &lists());
        assert_eq!(pooled.marks["semicolon"].count, 1);
        let table = side_by_side(&by_source(&samples, &pooled, &lists()));
        assert!(
            table.contains("  A (1)\n") && table.contains("  ALL (2)\n"),
            "{table}"
        );

        // Bytes that are not the ones cited, and one sample listed twice, refuse.
        fs::write(dir.path().join("one.txt"), "Other.\n").unwrap();
        let err = read_manifest(&manifest, &lists(), &folder()).err().unwrap();
        assert!(err.contains("line 1") && err.contains("not the"), "{err}");
        fs::write(
            &manifest,
            [line("two.md", "B", two), line("two.md", "B", two)].join("\n"),
        )
        .unwrap();
        let err = read_manifest(&manifest, &lists(), &folder()).err().unwrap();
        assert!(err.contains("listed twice"), "{err}");
    }

    #[test]
    fn a_benchmark_needs_its_citations_and_an_id() {
        let parse = |args: &[&str]| {
            parse_args(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).err()
        };
        assert!(parse(&["a.md"]).is_none());
        assert!(parse(&["--manifest", "m", "--benchmark-out", "b", "--id", "i"]).is_none());
        for refused in [
            &["a.md", "--manifest", "m"][..],
            &["a.md", "--benchmark-out", "b", "--id", "i"],
            &["--manifest", "m", "--benchmark-out", "b"],
            &["--manifest", "m", "--id", "i"],
            &[],
        ] {
            assert!(parse(refused).is_some(), "{refused:?}");
        }
    }
}
