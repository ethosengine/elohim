//! Measure the style of a sample set, and write the benchmark file a prose rule pins.
//!
//! ```text
//! cargo run -p elohim-epr-cli --example prose_benchmark -- <PATH>... [OPTIONS]
//! cargo run -p elohim-epr-cli --example prose_benchmark -- --manifest M \
//!     [--benchmark-out FILE --id ID [--note TEXT] [--pin-rule ATOM]] [OPTIONS]
//! ```
//!
//! A manifest is one JSON object per line: path (relative to the manifest), title, source, url,
//! licence, sha256. A sample whose bytes are not its sha256 refuses. OPTIONS are `--json` (the
//! pooled measures as JSON), `--top N` (word shapes listed, default 20), `--rules DIR` and
//! `--root DIR`.

use std::{fs, path::PathBuf, process::ExitCode};

use elohim_epr_cli::{
    git,
    prose::{
        corpus::{pin_rule, Corpus},
        rules::PROSE_RULES_DIR,
    },
};

const USAGE: &str = "usage: prose_benchmark <PATH>... | --manifest M [--benchmark-out FILE \
--id ID [--note TEXT] [--pin-rule ATOM]] [--json] [--top N] [--rules DIR] [--root DIR]";

#[derive(Default)]
struct Args {
    paths: Vec<PathBuf>,
    manifest: Option<PathBuf>,
    benchmark_out: Option<PathBuf>,
    id: Option<String>,
    note: String,
    pin_rule: Option<PathBuf>,
    json: bool,
    top: Option<usize>,
    rules: Option<PathBuf>,
    root: Option<PathBuf>,
}

fn parse() -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--json" => parsed.json = true,
            "--manifest" => parsed.manifest = Some(value()?.into()),
            "--benchmark-out" => parsed.benchmark_out = Some(value()?.into()),
            "--id" => parsed.id = Some(value()?),
            "--note" => parsed.note = value()?,
            "--pin-rule" => parsed.pin_rule = Some(value()?.into()),
            "--top" => {
                let raw = value()?;
                let top = raw.parse();
                parsed.top = Some(top.map_err(|_| format!("--top: `{raw}` is no number"))?);
            }
            "--rules" => parsed.rules = Some(value()?.into()),
            "--root" => parsed.root = Some(value()?.into()),
            flag if flag.starts_with('-') => return Err(USAGE.into()),
            path => parsed.paths.push(path.into()),
        }
    }
    if parsed.paths.is_empty() == parsed.manifest.is_none() {
        return Err(format!("name paths or a manifest, one of the two\n{USAGE}"));
    }
    if parsed.benchmark_out.is_some() != parsed.id.is_some() {
        return Err("--benchmark-out and --id go together".into());
    }
    if parsed.pin_rule.is_some() && parsed.benchmark_out.is_none() {
        return Err("--pin-rule needs a --benchmark-out".into());
    }
    Ok(parsed)
}

fn run() -> Result<(), String> {
    let args = parse()?;
    let root = match args.root {
        Some(root) => root,
        None => {
            let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
            git::discover_root(&cwd).map_err(|e| e.to_string())?
        }
    };
    let rules = args.rules.unwrap_or_else(|| root.join(PROSE_RULES_DIR));
    let corpus = match &args.manifest {
        Some(manifest) => Corpus::from_manifest(&root, &rules, manifest)?,
        None => Corpus::from_paths(&root, &rules, &args.paths)?,
    };
    if !corpus.lists_words() {
        eprintln!(
            "no style-benchmark rule under {} lists function words, so neither they nor word \
             shapes are measured",
            rules.display()
        );
    }
    if args.json {
        let text = serde_json::to_string_pretty(&corpus.pooled()).map_err(|e| e.to_string())?;
        println!("{text}");
    } else {
        print!("{}", corpus.text(args.top.unwrap_or(20)));
    }
    if let (Some(out), Some(id)) = (args.benchmark_out, args.id) {
        let (text, cid) = corpus.benchmark_file(&id, &args.note)?;
        fs::write(&out, text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        // Apart from the measurement, so `--json` stays one JSON document on stdout.
        eprintln!("benchmark: {} {cid}", out.display());
        if let Some(atom) = args.pin_rule {
            pin_rule(&atom, &cid)?;
            eprintln!("pinned in: {}", atom.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("prose_benchmark: {error}");
            ExitCode::from(2)
        }
    }
}
