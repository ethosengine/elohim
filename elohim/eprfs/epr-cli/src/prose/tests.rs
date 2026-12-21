//! Whole-engine tests: the golden fixture, determinism, net-new, and the eval reading.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

use super::extract::DocKind;
use super::rules::RuleSet;
use super::tests_support::{fixture_dir, fixture_rules, folder, repo_root};
use super::{report, Engine, ADVICE_LIMIT};

/// The fixture atoms' CIDs by the frame recipe. A change to an atom's bytes reds this pin.
const FIXTURE_CIDS: &[(&str, &str)] = &[
    (
        "prose-insider-terms",
        "bafyreieizqfcfabxbiudkzm3lbu4mfeqx3ffe2pr6qtm7nel7pdfxhegnm",
    ),
    (
        "prose-plain-words",
        "bafyreiae2chbm6b27fjk7uk3hgwrbw7pgkqbsva4l32sxqestpduc6di3a",
    ),
    (
        "prose-rare-words",
        "bafyreif5lwmcg2xagst6yj5cpibixjg2gbgafxcx3miaypbakdehyj2hnm",
    ),
    (
        "prose-sentence-shape",
        "bafyreieczkdo5ljriqft2dhblogwkvdkkdfp2iamzmvaaxqqywbfag2v7e",
    ),
];

/// The live rule set's eval floor: in how many of the live pairs (`prose-rules/eval/pairs.jsonl`)
/// the "before" carries strictly more finding weight per word than the "after". Measured
/// 2026-12-21 at 4/43 with `prose-rare-words` skipped (its frequency list is not yet chosen).
/// A rule-set version bump must not lower this score; raise the floor when a version raises it.
const EVAL_FLOOR: usize = 4;

const GOLDEN: &str = "---\ntitle: Golden prose fixture\n---\n# Golden prose fixture\n\n\
The substrate holds every attestation in order to keep a number of records very safe. It is \
notarized (recorded and witnessed) before anyone reads it.\n\n\
We utilize the protocol, and the substrate is shared; peculiarly, the leverage of one \
unexplained sentence that keeps going and going far beyond what any patient reader would ever \
want to hold in mind at once wears everyone out, `in order to` aside.\n";

fn engine() -> Engine {
    let ontology_ref = elohim_epr::cid::compute_cid(b"hermetic test ontology");
    Engine::from_parts(folder(), ontology_ref, fixture_rules())
}

fn golden_json() -> String {
    let engine = engine();
    let file = engine.check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3);
    engine.report(vec![file], None).json()
}

#[test]
fn fixture_atoms_have_pinned_cids() {
    let rules = fixture_rules();
    let got: Vec<(String, String)> = rules
        .rules
        .iter()
        .map(|r| (r.atom.id.clone(), r.cid.to_string()))
        .collect();
    for (id, cid) in &got {
        println!("fixture atom {id} = {cid}");
    }
    let want: Vec<(String, String)> = FIXTURE_CIDS
        .iter()
        .map(|(id, cid)| (id.to_string(), cid.to_string()))
        .collect();
    assert!(rules.skipped.is_empty(), "{:?}", rules.skipped);
    assert_eq!(got, want);
}

#[test]
fn golden_fixture_findings() {
    let engine = engine();
    let file = engine.check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3);
    let got: Vec<(String, &str, usize, usize, u32)> = file
        .findings
        .iter()
        .map(|f| {
            (
                f.check.clone(),
                &GOLDEN[f.start..f.end],
                f.line,
                f.start,
                f.weight,
            )
        })
        .collect();
    for row in &got {
        println!("{row:?}");
    }
    let want: Vec<(String, &str, usize, usize, u32)> = vec![
        ("rare-word".into(), "fixture", 4, 51, 1),
        ("term-needs-gloss".into(), "substrate", 6, 64, 3),
        ("term-needs-gloss".into(), "attestation", 6, 86, 3),
        ("substitution".into(), "in order to", 6, 98, 2),
        ("substitution".into(), "a number of", 6, 115, 2),
        ("substitution".into(), "very", 6, 135, 2),
        ("rare-word".into(), "witnessed", 6, 176, 1),
        (
            "sentence-words".into(),
            &GOLDEN[212..GOLDEN.len() - 1],
            8,
            212,
            4,
        ),
        ("substitution".into(), "utilize", 8, 215, 2),
        ("rare-word".into(), "peculiarly", 8, 266, 1),
        ("substitution".into(), "leverage", 8, 282, 2),
        ("rare-word".into(), "unexplained", 8, 298, 1),
        ("rare-word".into(), "patient", 8, 366, 1),
    ];
    assert_eq!(got, want);
    assert_eq!((file.words, file.sentences, file.headings), (68, 3, 1));
    let worst: Vec<(usize, u32)> = file.worst.iter().map(|w| (w.line, w.score)).collect();
    println!("worst {worst:?}");
    assert_eq!(worst, vec![(6, 12), (8, 11), (4, 1)]);
}

#[test]
fn same_bytes_in_same_bytes_out() {
    let first = golden_json();
    let second = golden_json();
    assert_eq!(first, second);
    let engine = engine();
    let text = |e: &Engine| {
        let file = e.check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3);
        e.report(vec![file], None).text()
    };
    assert_eq!(text(&engine), text(&engine));
    // Findings name their atoms by CID.
    let report: serde_json::Value = serde_json::from_str(&first).unwrap();
    let refs: Vec<&str> = report["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["ref"].as_str().unwrap())
        .collect();
    for finding in report["files"][0]["findings"].as_array().unwrap() {
        assert!(refs.contains(&finding["ruleRef"].as_str().unwrap()));
    }
}

#[test]
fn net_new_counts_only_added_lines() {
    let engine = engine();
    let prior = "We utilize it.\n\nPlain.\n";
    let post = "We utilize it.\n\nPlain.\n\nThey utilize it in order to win.\n";
    let all = engine.check_text("n.md", post, DocKind::Markdown, None, 5);
    let new = engine.check_text("n.md", post, DocKind::Markdown, Some(prior), 5);
    assert_eq!(all.findings.len(), 3);
    assert_eq!(new.findings.len(), 2);
    assert!(new.findings.iter().all(|f| f.line == 5));
    // A new file (no prior) is all added.
    let fresh = engine.check_text("n.md", post, DocKind::Markdown, Some(""), 5);
    assert_eq!(fresh.findings, all.findings);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    id: String,
    #[serde(rename = "source")]
    _source: String,
    #[serde(rename = "licence")]
    _licence: String,
    before: String,
    after: String,
}

/// Weight per word compared by cross-multiplication: is `a` strictly denser than `b`?
fn denser(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 * b.1 > b.0 * a.1
}

/// Reads `prose-rules/eval/pairs.jsonl` when present and reports, per rule and overall, for how
/// many pairs the "before" carries more finding weight per word than the "after". It asserts
/// only that the file parses and the scoring runs; the score is printed.
#[test]
fn eval_pairs_score() {
    // gate-reads: elohim/sdk/schemas/v1/prose-rules
    let live_dir = repo_root().join(super::rules::PROSE_RULES_DIR);
    let pairs_path: PathBuf = live_dir.join("eval/pairs.jsonl");
    // Without the live pairs, the fixture pairs keep the parse and the scoring exercised.
    let live_pairs = pairs_path.is_file();
    let (pairs_path, raw) = match std::fs::read_to_string(&pairs_path) {
        Ok(raw) => (pairs_path, raw),
        Err(_) => {
            let fixture = fixture_dir().join("eval/pairs.jsonl");
            println!(
                "eval: {} absent; scoring the fixture pairs",
                pairs_path.display()
            );
            let raw = std::fs::read_to_string(&fixture).expect("the fixture pairs read");
            (fixture, raw)
        }
    };
    println!("eval: pairs from {}", pairs_path.display());
    let pairs: Vec<Pair> = raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
        .map(|(n, line)| {
            serde_json::from_str(line).unwrap_or_else(|e| panic!("pairs.jsonl line {}: {e}", n + 1))
        })
        .collect();
    let live = RuleSet::load(&repo_root(), &live_dir, &folder()).expect("live atoms load");
    let live_rules = !live.rules.is_empty();
    let (rules, which) = if !live_rules {
        (fixture_rules(), fixture_dir().display().to_string())
    } else {
        (live, live_dir.display().to_string())
    };
    let ids: Vec<String> = rules.rules.iter().map(|r| r.atom.id.clone()).collect();
    let ontology_ref = elohim_epr::cid::compute_cid(b"hermetic test ontology");
    let engine = Engine::from_parts(folder(), ontology_ref, rules);
    let score = |text: &str| {
        let file = engine.check_text("pair.txt", text, DocKind::Text, None, 0);
        let mut by_rule: BTreeMap<String, u64> = BTreeMap::new();
        for f in &file.findings {
            *by_rule.entry(f.rule_id.clone()).or_default() += u64::from(f.weight);
        }
        (by_rule, file.words as u64)
    };
    let mut overall = 0;
    let mut ties = 0;
    let mut per_rule: BTreeMap<String, usize> = BTreeMap::new();
    for pair in &pairs {
        let (before, nb) = score(&pair.before);
        let (after, na) = score(&pair.after);
        if nb == 0 || na == 0 {
            println!("eval: pair {} has an empty side; not scored", pair.id);
            continue;
        }
        let total = |m: &BTreeMap<String, u64>| m.values().sum::<u64>();
        if denser((total(&before), nb), (total(&after), na)) {
            overall += 1;
        } else if !denser((total(&after), na), (total(&before), nb)) {
            ties += 1;
        }
        for id in &ids {
            let get = |m: &BTreeMap<String, u64>| m.get(id).copied().unwrap_or(0);
            if denser((get(&before), nb), (get(&after), na)) {
                *per_rule.entry(id.clone()).or_default() += 1;
            }
        }
    }
    println!("eval: rules from {which}; {} pairs", pairs.len());
    for id in &ids {
        println!(
            "eval: {id}: before worse in {}/{}",
            per_rule.get(id).copied().unwrap_or(0),
            pairs.len()
        );
    }
    println!(
        "eval: overall: before worse in {overall}/{} ({ties} ties)",
        pairs.len()
    );
    if live_pairs && live_rules {
        assert!(
            overall >= EVAL_FLOOR,
            "the live rule set scores {overall}, below its floor {EVAL_FLOOR}"
        );
    }
}

#[test]
fn advice_lists_only_what_an_edit_adds_and_is_empty_for_a_clean_edit() {
    let engine = engine();
    let prior = "A plain line.\n";
    let text = "A plain line.\nWe utilize the substrate in order to win.\n";
    let file = engine.check_text("doc.md", text, DocKind::Markdown, Some(prior), ADVICE_LIMIT);
    let block = report::advice(&file, ADVICE_LIMIT);
    assert!(block.starts_with("prose advice for doc.md ("), "{block}");
    assert!(block.contains("  L2 score "), "{block}");
    assert!(
        block.contains("substitution \"utilize\" → use [prose-plain-words]"),
        "{block}"
    );
    let same = engine.check_text("doc.md", text, DocKind::Markdown, Some(text), ADVICE_LIMIT);
    assert_eq!(report::advice(&same, ADVICE_LIMIT), "");
}
