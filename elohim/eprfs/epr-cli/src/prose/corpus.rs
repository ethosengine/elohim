//! Measure a sample set, and make the benchmark file a style rule pins.
//!
//! This is authoring work, not a check: `examples/prose_benchmark.rs` drives it.
//!
//! A manifest is one JSON object per line ([`Entry`]). Each sample's bytes must have the sha256
//! its line names, or nothing is written. The benchmark holds the measured numbers and the
//! citations; no sample text and no local path goes into it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use eprfs_core::BlobCid;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::extract::{DocKind, Document};
use super::rules::{load_atom, style_lists, RuleKind};
use super::style::{
    measure_paragraphs, side_by_side, Benchmark, Fingerprint, Lists, Measure, Sample,
};
use crate::frames::{load_ontology, Folder};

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
pub fn pin_rule(atom_path: &Path, cid: &str) -> Result<(), String> {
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

/// Every checkable file under `path` (itself when a file), in sorted order.
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for entry in entries {
            let name = entry.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            if entry.is_dir() || DocKind::of(&entry).is_some() {
                collect(&entry, out)?;
            }
        }
        return Ok(());
    }
    if DocKind::of(path).is_none() {
        return Err(format!(
            "{} is not a .md, .feature or .txt file",
            path.display()
        ));
    }
    out.push(path.to_path_buf());
    Ok(())
}

/// A measured sample set, and the word lists it was measured by.
pub struct Corpus {
    samples: Vec<Measured>,
    lists: Lists,
}

impl Corpus {
    /// The cited samples of `manifest`, measured by the lists of the style rule in `rules_dir`.
    pub fn from_manifest(root: &Path, rules_dir: &Path, manifest: &Path) -> Result<Self, String> {
        let (folder, lists) = tools(root, rules_dir)?;
        let samples = read_manifest(manifest, &lists, &folder)?;
        Ok(Self { samples, lists })
    }

    /// Uncited files (a directory is walked), each its own source. They make no benchmark.
    pub fn from_paths(root: &Path, rules_dir: &Path, paths: &[PathBuf]) -> Result<Self, String> {
        let (folder, lists) = tools(root, rules_dir)?;
        let mut files = Vec::new();
        for path in paths {
            collect(path, &mut files)?;
        }
        files.sort();
        files.dedup();
        let samples = files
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
            .collect::<Result<_, String>>()?;
        Ok(Self { samples, lists })
    }

    /// Whether the style rule lists function words. Without them neither they nor word shapes
    /// are measured.
    pub fn lists_words(&self) -> bool {
        !self.lists.function_words.is_empty()
    }

    /// The whole set as one fingerprint.
    pub fn pooled(&self) -> Fingerprint {
        Fingerprint::of(self.samples.iter().flat_map(|m| &m.paragraphs), &self.lists)
    }

    /// The human reading: the sources side by side when there are several, then the pooled
    /// measures with the `top` word shapes.
    pub fn text(&self, top: usize) -> String {
        let pooled = self.pooled();
        let mut out = String::new();
        if self.samples.len() > 1 {
            out = side_by_side(&by_source(&self.samples, &pooled, &self.lists));
            out.push('\n');
        }
        out.push_str(&pooled.text(top));
        out
    }

    /// The benchmark file's bytes and their CID. A sample with no citation refuses.
    pub fn benchmark_file(&self, id: &str, note: &str) -> Result<(String, String), String> {
        if self.samples.iter().any(|m| m.sample.is_none()) {
            return Err("a benchmark needs a manifest: its samples must be cited".into());
        }
        let text = benchmark(id.into(), note.into(), &self.samples, &self.lists)?.file_text()?;
        let cid = BlobCid::compute_bytes(text.as_bytes()).to_string();
        Ok((text, cid))
    }
}

/// The fold and the word lists every sample is measured under.
fn tools(root: &Path, rules_dir: &Path) -> Result<(Folder, Lists), String> {
    let (ontology, _) = load_ontology(root).map_err(|e| e.to_string())?;
    let lists = style_lists(rules_dir).map_err(|e| e.to_string())?;
    Ok((Folder::new(&ontology), lists))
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
    fn uncited_files_are_measured_but_make_no_benchmark() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("one.txt"), "Not a dog; a cat.\n").unwrap();
        fs::write(dir.path().join("skipped.rs"), "fn main() {}\n").unwrap();
        let mut files = Vec::new();
        collect(dir.path(), &mut files).unwrap();
        assert_eq!(files, [dir.path().join("one.txt")]);
        let corpus = Corpus {
            samples: vec![Measured {
                source: "one".into(),
                sample: None,
                paragraphs: measure_text("Not a dog; a cat.\n", &files[0], &lists(), &folder())
                    .unwrap(),
            }],
            lists: lists(),
        };
        assert!(corpus.lists_words());
        assert_eq!(corpus.pooled().marks["semicolon"].count, 1);
        let err = corpus.benchmark_file("b", "n").unwrap_err();
        assert!(err.contains("must be cited"), "{err}");
    }
}
