//! Whole-engine tests: the golden fixture, determinism, net-new, and the eval reading.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

use super::extract::DocKind;
use super::profile::{ProfileSet, SelectedBy, DEFAULT_PROFILE, PROFILES_DIR};
use super::rules::RuleSet;
use super::tests_support::{fixture_dir, fixture_profiles, fixture_rules, folder, repo_root};
use super::{report, Engine, ADVICE_LIMIT};
use crate::repository_validators::ElohimRepositoryValidators;
use eprfs_core::{GovernanceRule, GovernanceRuleClass, GovernanceRulePredicate};
use eprfs_meta::{GovernanceWrite, ValidatorOutcome, ValidatorProvider, ValidatorRequest};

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
    (
        "prose-style-benchmark",
        "bafyreic5cbysnzfjgtpav6pt5mr3iz7ogbm3ftgajyhgqqprcz66xnklha",
    ),
];

/// The live rule set's eval floor: in how many of the live pairs (`prose-rules/eval/pairs.jsonl`)
/// the "before" carries strictly more finding weight per word than the "after". History:
/// 4/43 with `prose-rare-words` skipped (2026-12-21, before and after the gloss check was
/// tightened); 8/43 with the rare-word rule live on wordfreq 3.1.1 at floor 3000 (13 pairs
/// carry a finding on either side; floor 3300 measured 10/43 but flagged common words in the
/// style guide). A rule-set version bump must not lower this score; raise the floor when a
/// version raises it.
const EVAL_FLOOR: usize = 8;

const GOLDEN: &str = "---\ntitle: Golden prose fixture\n---\n# Golden prose fixture\n\n\
The substrate holds every attestation in order to keep a number of records very safe. It is \
notarized (recorded and witnessed) before anyone reads it.\n\n\
We utilize the protocol, and the substrate is shared; peculiarly, the leverage of one \
unexplained sentence that keeps going and going far beyond what any patient reader would ever \
want to hold in mind at once wears everyone out, `in order to` aside.\n";

fn engine() -> Engine {
    let ontology_ref = elohim_epr::cid::compute_cid(b"hermetic test ontology");
    Engine::from_parts(folder(), ontology_ref, fixture_rules(), fixture_profiles())
}

fn golden_json() -> String {
    let engine = engine();
    let file = engine
        .check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3, None)
        .expect("the document checks");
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
    let file = engine
        .check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3, None)
        .expect("the document checks");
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
        let file = e
            .check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3, None)
            .expect("the document checks");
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
    let all = engine
        .check_text("n.md", post, DocKind::Markdown, None, 5, None)
        .expect("the document checks");
    let new = engine
        .check_text("n.md", post, DocKind::Markdown, Some(prior), 5, None)
        .expect("the document checks");
    assert_eq!(all.findings.len(), 3);
    assert_eq!(new.findings.len(), 2);
    assert!(new.findings.iter().all(|f| f.line == 5));
    // A new file (no prior) is all added.
    let fresh = engine
        .check_text("n.md", post, DocKind::Markdown, Some(""), 5, None)
        .expect("the document checks");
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
    let profiles = if live_rules {
        ProfileSet::load(&live_dir.join(PROFILES_DIR)).expect("the live profiles load")
    } else {
        fixture_profiles()
    };
    let engine = Engine::from_parts(folder(), ontology_ref, rules, profiles);
    let score = |text: &str| {
        let file = engine
            .check_text("pair.txt", text, DocKind::Text, None, 0, None)
            .expect("the document checks");
        let mut by_rule: BTreeMap<String, u64> = BTreeMap::new();
        for f in &file.findings {
            *by_rule.entry(f.rule_id.clone()).or_default() += u64::from(f.weight);
        }
        (by_rule, file.words as u64)
    };
    let mut overall = 0;
    let mut ties = 0;
    let mut touched = 0;
    let mut per_rule: BTreeMap<String, usize> = BTreeMap::new();
    for pair in &pairs {
        let (before, nb) = score(&pair.before);
        let (after, na) = score(&pair.after);
        if nb == 0 || na == 0 {
            println!("eval: pair {} has an empty side; not scored", pair.id);
            continue;
        }
        let total = |m: &BTreeMap<String, u64>| m.values().sum::<u64>();
        if !before.is_empty() || !after.is_empty() {
            touched += 1;
        }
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
        "eval: overall: before worse in {overall}/{} ({ties} ties; {touched} pairs with a finding \
         on either side)",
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
    let file = engine
        .check_text(
            "doc.md",
            text,
            DocKind::Markdown,
            Some(prior),
            ADVICE_LIMIT,
            None,
        )
        .expect("the document checks");
    let block = report::advice(&file, ADVICE_LIMIT);
    assert!(block.starts_with("prose advice: "), "{block}");
    assert!(block.contains("  L2 score "), "{block}");
    assert!(
        block.contains("substitution \u{2192} use [prose-plain-words]"),
        "{block}"
    );
    assert!(!block.contains("utilize"), "{block}");
    let quoted = report::quoted(&file, ADVICE_LIMIT);
    assert!(quoted["worst"][0]["findings"]
        .as_array()
        .expect("its findings")
        .iter()
        .any(|f| f["text"] == "utilize" && f["suggest"][0] == "use"));
    let same = engine
        .check_text(
            "doc.md",
            text,
            DocKind::Markdown,
            Some(text),
            ADVICE_LIMIT,
            None,
        )
        .expect("the document checks");
    assert_eq!(report::advice(&same, ADVICE_LIMIT), "");
}

/// Profile atoms written to a fresh directory, loaded as a set.
fn profiles_from(atoms: &[serde_json::Value]) -> (tempfile::TempDir, Result<ProfileSet, String>) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for atom in atoms {
        let id = atom["id"].as_str().expect("an id");
        std::fs::write(dir.path().join(format!("{id}.json")), atom.to_string())
            .expect("the profile atom writes");
    }
    let set = ProfileSet::load(dir.path());
    (dir, set)
}

fn profile_atom(id: &str, extends: Option<&str>, rules: serde_json::Value) -> serde_json::Value {
    let mut atom = serde_json::json!({
        "id": id, "version": 1, "title": "t", "audience": "Someone who reads this.",
        "rules": rules, "established_by": "test",
    });
    if let Some(base) = extends {
        atom["extends"] = serde_json::Value::String(base.into());
    }
    atom
}

fn engine_with(profiles: ProfileSet) -> Engine {
    let ontology_ref = elohim_epr::cid::compute_cid(b"hermetic test ontology");
    Engine::from_parts(folder(), ontology_ref, fixture_rules(), profiles)
}

#[test]
fn the_default_profile_composes_every_rule_unchanged_and_is_named() {
    let engine = engine();
    let file = engine
        .check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3, None)
        .expect("the document checks");
    let profile = file.profile.expect("a profile is named");
    assert_eq!(
        (profile.id.as_str(), profile.version, profile.selected_by),
        (DEFAULT_PROFILE, 2, SelectedBy::Default)
    );
    assert_eq!(
        profile.cid, "bafyreigndu7bfwx3b6vxxoeugdt3ehllulmlrlyf2stuyx2haukv3ib73u",
        "the fixture default profile's CID"
    );
    // Same findings as the rule set run as authored: the default changes nothing.
    let bare = Engine::from_parts(
        folder(),
        elohim_epr::cid::compute_cid(b"hermetic test ontology"),
        fixture_rules(),
        ProfileSet::default(),
    );
    let authored = bare
        .check_text("golden.md", GOLDEN, DocKind::Markdown, None, 3, None)
        .expect("the document checks");
    assert!(authored.profile.is_none());
    assert_eq!(file.findings, authored.findings);
    assert_eq!(file.worst, authored.worst);
    let json = golden_json();
    assert!(json.contains("\"selectedBy\": \"default\""), "{json}");
}

#[test]
fn selection_runs_the_named_profile_then_frontmatter_then_default() {
    let engine = engine();
    let pick = |text: &str, named: Option<&str>| {
        let file = engine
            .check_text("s.md", text, DocKind::Markdown, None, 3, named)
            .expect("the document checks");
        let p = file.profile.expect("a profile");
        (p.id, p.selected_by)
    };
    let fronted = "---\ntitle: x\nprose-profile: prose-profile-early-reader\n---\nShort words.\n";
    assert_eq!(
        pick(fronted, None),
        ("prose-profile-early-reader".into(), SelectedBy::Frontmatter)
    );
    assert_eq!(
        pick(fronted, Some(DEFAULT_PROFILE)),
        (DEFAULT_PROFILE.into(), SelectedBy::Binding)
    );
    assert_eq!(
        pick("Short words.\n", None),
        (DEFAULT_PROFILE.into(), SelectedBy::Default)
    );
    // Frontmatter is read only from markdown, and an unknown choice refuses.
    let txt = engine
        .check_text("s.txt", fronted, DocKind::Text, None, 3, None)
        .expect("the document checks");
    assert_eq!(
        txt.profile.expect("a profile").selected_by,
        SelectedBy::Default
    );
    let err = engine
        .check_text(
            "s.md",
            "x\n",
            DocKind::Markdown,
            None,
            3,
            Some("prose-profile-nope"),
        )
        .unwrap_err();
    assert!(err.contains("no profile `prose-profile-nope`"), "{err}");
}

#[test]
fn extends_overrides_params_by_rule() {
    let engine = engine();
    // 20 words, under public-plain's 25 and over early-reader's 15.
    let text = "The cat and the dog sat in the sun on a mat by the door and then they ran \
                home.\nThe protocol helps people contribute.\n";
    let under = |profile: &str| {
        let file = engine
            .check_text("e.md", text, DocKind::Markdown, None, 5, Some(profile))
            .expect("the document checks");
        let mut got: Vec<(String, String)> = file
            .findings
            .iter()
            .map(|f| (f.check.clone(), f.text.to_lowercase()))
            .collect();
        got.sort();
        got
    };
    assert!(
        under(DEFAULT_PROFILE).is_empty(),
        "{:?}",
        under(DEFAULT_PROFILE)
    );
    let early = under("prose-profile-early-reader");
    let checks: Vec<&str> = early.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(
        checks,
        ["rare-word", "rare-word", "sentence-words"],
        "{early:?}"
    );
    assert_eq!(early[0].1, "contribute");
    assert_eq!(early[1].1, "protocol");
    // The child's rows replace the base's; the base's other rows are inherited.
    let set = fixture_profiles();
    let resolved = set
        .resolve("prose-profile-early-reader")
        .expect("it resolves");
    assert_eq!(resolved.rows.len(), 5);
    assert_eq!(
        resolved.rows["prose-sentence-shape"].1.params["max_sentence_words"],
        15
    );
    assert!(set.resolve("prose-profile-early-reader@2").is_err());
}

#[test]
fn off_weight_and_allow_compose_one_rule() {
    let base = |row: serde_json::Value| {
        let rules = serde_json::json!([
            row,
            {"rule": "prose-insider-terms@1"},
            {"rule": "prose-rare-words@1"},
            {"rule": "prose-sentence-shape@1"},
        ]);
        profile_atom(DEFAULT_PROFILE, None, rules)
    };
    let text = "We utilize it in order to win.\n";
    let run = |row: serde_json::Value| {
        let (_dir, set) = profiles_from(&[base(row)]);
        let file = engine_with(set.expect("the profiles load"))
            .check_text("w.md", text, DocKind::Markdown, None, 5, None)
            .expect("the document checks");
        file.findings
            .iter()
            .map(|f| (f.rule_id.clone(), f.text.to_lowercase(), f.weight))
            .collect::<Vec<_>>()
    };
    let plain = "prose-plain-words".to_string();
    assert_eq!(
        run(serde_json::json!({"rule": "prose-plain-words@1"})),
        [
            (plain.clone(), "utilize".into(), 2),
            (plain.clone(), "in order to".into(), 2)
        ]
    );
    // Off: the rule is gone, so its words are no longer listed and the rare-word rule speaks.
    assert_eq!(
        run(serde_json::json!({"rule": "prose-plain-words@1", "off": true})),
        [("prose-rare-words".into(), "utilize".into(), 1)]
    );
    // Allowed: the phrase leaves the rule and is never a rare word either.
    assert_eq!(
        run(serde_json::json!({"rule": "prose-plain-words@1", "weight": 5, "allow": ["utilize"]})),
        [(plain, "in order to".into(), 5)]
    );
    // A rule the profile does not name does not run.
    let (_dir, set) = profiles_from(&[profile_atom(
        DEFAULT_PROFILE,
        None,
        serde_json::json!([{"rule": "prose-sentence-shape@1"}]),
    )]);
    let file = engine_with(set.expect("the profiles load"))
        .check_text("w.md", text, DocKind::Markdown, None, 5, None)
        .expect("the document checks");
    assert!(file.findings.is_empty());
}

#[test]
fn unknown_rules_bad_params_and_extends_cycles_refuse() {
    let check = |atoms: &[serde_json::Value], cli: Option<&str>| -> String {
        let (_dir, set) = profiles_from(atoms);
        match set {
            Err(e) => e,
            Ok(set) => engine_with(set)
                .check_text("r.md", "Words.\n", DocKind::Markdown, None, 5, cli)
                .map(|_| "checked".to_string())
                .unwrap_or_else(|e| e),
        }
    };
    let one = |rule: serde_json::Value| check(&[profile_atom(DEFAULT_PROFILE, None, rule)], None);
    let err = one(serde_json::json!([{"rule": "prose-nope@1"}]));
    assert!(err.contains("names rule `prose-nope@1`"), "{err}");
    let err = one(serde_json::json!([{"rule": "prose-plain-words@2"}]));
    assert!(err.contains("the rule atom is version 1"), "{err}");
    let err = one(serde_json::json!([{"rule": "prose-plain-words@1", "params": {"min_len": 3}}]));
    assert!(err.contains("takes no param `min_len`"), "{err}");
    let err = one(serde_json::json!([{"rule": "prose-sentence-shape@1", "allow": ["x"]}]));
    assert!(err.contains("no phrase to allow"), "{err}");
    let err = one(serde_json::json!([{"rule": "prose-plain-words@1", "bogus": 1}]));
    assert!(err.contains("unknown field `bogus`"), "{err}");
    let err = one(serde_json::json!([{"rule": "prose-plain-words@1", "allow": ["Utilize"]}]));
    assert!(err.contains("must be lowercase"), "{err}");
    let err =
        one(serde_json::json!([{"rule": "prose-plain-words@1"}, {"rule": "prose-plain-words@1"}]));
    assert!(err.contains("named twice"), "{err}");
    let a = profile_atom(
        "prose-profile-a",
        Some("prose-profile-b@1"),
        serde_json::json!([]),
    );
    let b = profile_atom(
        "prose-profile-b",
        Some("prose-profile-a@1"),
        serde_json::json!([]),
    );
    let err = check(&[a, b], Some("prose-profile-a"));
    assert!(
        err.contains("cycle: prose-profile-a → prose-profile-b → prose-profile-a"),
        "{err}"
    );
}

#[test]
fn profile_atoms_match_their_schema() {
    // gate-reads: elohim/sdk/schemas/v1/prose-rules
    let live = repo_root().join(super::rules::PROSE_RULES_DIR);
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(live.join("prose-profile.schema.json")).expect("the schema reads"),
    )
    .expect("the schema parses");
    let validator = jsonschema::validator_for(&schema).expect("the schema compiles");
    let mut seen = 0;
    for dir in [live.join(PROFILES_DIR), fixture_dir().join(PROFILES_DIR)] {
        for entry in std::fs::read_dir(&dir).expect("the profiles directory reads") {
            let path = entry.expect("an entry").path();
            let atom: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&path).expect("it reads"))
                    .expect("it parses");
            let errors: Vec<String> = validator
                .iter_errors(&atom)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{}: {errors:?}", path.display());
            seen += 1;
        }
    }
    assert!(seen >= 3, "the live default and both fixture profiles");
    let live_set = ProfileSet::load(&live.join(PROFILES_DIR)).expect("the live profiles load");
    let live_rules = RuleSet::load(&repo_root(), &live, &folder()).expect("the live atoms load");
    let resolved = live_set
        .resolve(DEFAULT_PROFILE)
        .expect("the live default resolves");
    let applied = super::profile::apply(&resolved, &live_rules, &folder())
        .expect("the live default composes the live atoms");
    assert_eq!(applied.rules.len(), live_rules.rules.len());
    assert_eq!(applied.skipped, live_rules.skipped);
}

#[test]
fn the_sample_sentence_glosses_none_of_its_terms() {
    // gate-reads: elohim/sdk/schemas/v1/prose-rules
    let live = repo_root().join(super::rules::PROSE_RULES_DIR);
    let rules = RuleSet::load(&repo_root(), &live, &folder()).expect("the live atoms load");
    let profiles = ProfileSet::load(&live.join(PROFILES_DIR)).expect("the live profiles load");
    let ontology_ref = elohim_epr::cid::compute_cid(b"hermetic test ontology");
    let engine = Engine::from_parts(folder(), ontology_ref, rules, profiles);
    let text = "In order to utilize the substrate, a steward runs a conductor on the household \
                mesh, which is notarized by peers who check each entry before it joins the shared \
                record that everyone else reads later.\n";
    let file = engine
        .check_text("sample.txt", text, DocKind::Text, None, 5, None)
        .expect("the document checks");
    let terms: Vec<String> = file
        .findings
        .iter()
        .filter(|f| f.check == "term-needs-gloss")
        .map(|f| f.text.to_lowercase())
        .collect();
    // "the substrate, a steward …" reads as an appositive marker (", a "), so it passes.
    assert_eq!(
        terms,
        ["steward", "conductor", "household mesh", "notarized"]
    );
}

#[test]
fn the_fixture_benchmark_rebuilds_byte_for_byte() {
    let dir = fixture_dir().join("benchmarks");
    let lists = super::rules::style_lists(&fixture_dir()).expect("the fixture lists them");
    let built = super::corpus::rebuild(
        &dir.join("manifest.jsonl"),
        "prose-benchmark-fixture",
        "fixture",
        &lists,
        &folder(),
    )
    .expect("the manifest measures");
    let stored = std::fs::read_to_string(dir.join("prose-benchmark-fixture.json"))
        .expect("the fixture benchmark reads");
    assert_eq!(built.file_text().expect("it serialises"), stored);
}

/// 320 words in short plain sentences, with `dashes` em dashes.
fn dashed(dashes: usize) -> String {
    let mut out = String::new();
    for n in 0..40 {
        let dash = if n < dashes { " \u{2014}" } else { "" };
        out.push_str(&format!("The cat sat{dash} by the old door.\n\n"));
    }
    out.push_str(&"We will go home when it is done.\n\n".repeat(5));
    out
}

fn style_findings(engine: &Engine, text: &str) -> Vec<String> {
    let file = engine
        .check_text("d.md", text, DocKind::Markdown, None, 5, None)
        .expect("the document checks");
    file.style
        .iter()
        .flat_map(|b| b.findings.iter().map(|f| f.compared.feature.clone()))
        .collect()
}

#[test]
fn a_style_finding_belongs_to_the_document_and_a_profile_tunes_it() {
    let engine = engine();
    let text = dashed(6);
    let file = engine
        .check_text("d.md", &text, DocKind::Markdown, None, 5, None)
        .expect("the document checks");
    assert_eq!(file.style.len(), 1);
    assert_eq!(style_findings(&engine, &text), ["em-dash"]);
    assert!(file.findings.iter().all(|f| f.check != "style-benchmark"));
    let report = engine.report(vec![file], None);
    let shown = report.text();
    assert!(
        shown.contains(
            "dashes used as asides: 18.8 per 1,000 words (6 times); benchmark mean 0.0, highest \
             chunk 0.0, limit 2.0"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("word shapes and function words not judged"),
        "{shown}"
    );
    assert_eq!(shown.matches("diagnostic, not a target").count(), 1);
    assert!(report.json().contains("\"benchmarkMaxPer1k\": 0.0"));
    // Four dashes are under the rule's five.
    assert!(style_findings(&engine, &dashed(4)).is_empty());

    let with = |row: serde_json::Value| {
        let (_dir, set) = profiles_from(&[profile_atom(
            DEFAULT_PROFILE,
            None,
            serde_json::json!([row]),
        )]);
        engine_with(set.expect("the profiles load"))
    };
    let rule = "prose-style-benchmark@1";
    let on = with(serde_json::json!({"rule": rule}));
    assert_eq!(style_findings(&on, &text), ["em-dash"]);
    for quiet in [
        serde_json::json!({"rule": rule, "off": true}),
        serde_json::json!({"rule": rule, "allow": ["em-dash"]}),
        serde_json::json!({"rule": rule, "params": {"z": 0, "slack_per_1k": 19}}),
        serde_json::json!({"rule": rule, "params": {"min_words": 400}}),
    ] {
        assert!(
            style_findings(&with(quiet.clone()), &text).is_empty(),
            "{quiet}"
        );
    }
    let err = with(serde_json::json!({"rule": rule, "params": {"z": 101}}))
        .check_text("d.md", &text, DocKind::Markdown, None, 5, None)
        .unwrap_err();
    assert!(err.contains("must lie in 0..100"), "{err}");
}

#[test]
fn advice_names_a_style_habit_only_when_the_edit_adds_to_it() {
    let engine = engine();
    let prior = dashed(6);
    let advise = |text: &str| {
        let file = engine
            .check_text("d.md", text, DocKind::Markdown, Some(&prior), 5, None)
            .expect("the document checks");
        report::advice(&file, ADVICE_LIMIT)
    };
    assert_eq!(advise(&format!("{prior}We sat down.\n")), "");
    let block = advise(&format!("{prior}We sat \u{2014} down.\n"));
    assert!(block.contains("dashes used as asides"), "{block}");
    assert!(block.contains("; L91 ["), "{block}");
    assert!(!block.contains("We sat"), "{block}");
}

#[test]
fn a_document_with_no_style_finding_says_which_kind_of_nothing_it_is() {
    let engine = engine();
    let shown = |text: &str, prior: Option<&str>| {
        let file = engine
            .check_text("d.md", text, DocKind::Markdown, prior, 0, None)
            .expect("the document checks");
        let text = engine.report(vec![file], None).text();
        assert!(!text.contains("style against"), "{text}");
        text
    };
    let clean = shown(&dashed(4), None);
    assert!(clean.contains("  style: within the benchmark ("), "{clean}");
    let short = shown("We sat down.\n", None);
    assert!(
        short.contains("  style: not judged: 3 words of prose"),
        "{short}"
    );
    // An edit that adds nothing leaves a document over its limits: that is not clean.
    let prior = dashed(6);
    let old = shown(&format!("{prior}We sat down.\n"), Some(&prior));
    assert!(
        old.contains("  style: 1 over in the whole document, none added here"),
        "{old}"
    );
}

#[test]
fn text_output_shows_a_gloss_only_once_it_is_reviewed() {
    let engine = engine();
    let text = "The substrate holds.\n";
    let mut file = engine
        .check_text("d.md", text, DocKind::Markdown, None, 5, None)
        .expect("the document checks");
    let report = engine.report(vec![file.clone()], None);
    let shown = report.text();
    assert!(
        shown.contains(
            "term-needs-gloss \u{2192} explain it where it first appears, or link its home"
        ),
        "{shown}"
    );
    assert!(!shown.contains("the shared foundation"), "{shown}");
    let json: serde_json::Value = serde_json::from_str(&report.json()).expect("it parses");
    assert_eq!(
        json["files"][0]["findings"][0]["suggestedGloss"],
        serde_json::json!({"texts": ["the shared foundation"], "reviewed": false})
    );

    let gloss = file.findings[0].suggested_gloss.as_mut();
    gloss.expect("a gloss").reviewed = true;
    let shown = engine.report(vec![file], None).text();
    assert!(
        shown.contains("(reviewed gloss: the shared foundation)"),
        "{shown}"
    );
}

#[test]
fn rule_atoms_match_their_schema() {
    // gate-reads: elohim/sdk/schemas/v1/prose-rules
    let live = repo_root().join(super::rules::PROSE_RULES_DIR);
    let read = |path: &std::path::Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(path).expect("it reads")).expect("it parses")
    };
    let schema = read(&live.join("prose-rule.schema.json"));
    let validator = jsonschema::validator_for(&schema).expect("the schema compiles");
    let atoms = super::rules::atom_paths(&live)
        .expect("the live atoms list")
        .expect("the directory is there");
    assert!(atoms.len() >= 5);
    for path in atoms {
        let errors: Vec<String> = validator
            .iter_errors(&read(&path))
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", path.display());
    }
    // Every live rule can run: its list or benchmark is present and is the pinned bytes.
    let rules = RuleSet::load(&repo_root(), &live, &folder()).expect("the live atoms load");
    assert!(rules.skipped.is_empty(), "{:?}", rules.skipped);
}

#[test]
fn the_validator_reference_reaches_the_policy_and_its_pin_is_checked() {
    // gate-reads: elohim/sdk/schemas/v1/prose-rules
    let root = repo_root();
    let rule = GovernanceRule {
        id: "public-prose-style".into(),
        class: GovernanceRuleClass::Inject,
        when: serde_json::Value::Null,
        predicate: GovernanceRulePredicate::Validator,
        parameters: serde_json::json!({
            "ref": "epr:validator-prose-style",
            "arguments": {"profile": DEFAULT_PROFILE},
        }),
        policy_ref: None,
        why: None,
    };
    let mut write = GovernanceWrite::new("note.md");
    write.content = Some("We utilize the protocol.\n".into());
    let judge = |cid: Option<&str>| {
        ElohimRepositoryValidators.evaluate(&ValidatorRequest {
            repo_root: &root,
            reference: "epr:validator-prose-style",
            rule: &rule,
            write: &write,
            cid,
            fuel: None,
        })
    };
    let ValidatorOutcome::Classified { reason, evidence } = judge(None) else {
        panic!("the live profile must judge");
    };
    assert!(reason.contains("prose-plain-words"), "{reason}");
    let live = evidence["profile"]["ref"].as_str().expect("its CID");
    assert!(matches!(
        judge(Some(live)),
        ValidatorOutcome::Classified { .. }
    ));
    let ValidatorOutcome::Flag { reason } = judge(Some("bafyother")) else {
        panic!("another profile than the pinned one must refuse");
    };
    assert!(
        reason.contains("UNMEASURED") && reason.contains(live),
        "{reason}"
    );
}
