use super::*;

fn args(raw: &[&str]) -> Outcome<Args> {
    parse(&raw.iter().map(|s| (*s).to_string()).collect::<Vec<_>>())
}

#[test]
fn arguments_are_read_or_refused_by_name() {
    let read = args(&["show", "apps", "--way", "harbour", "--json"]).unwrap();
    assert_eq!(read.target.as_deref(), Some("apps"));
    assert_eq!(read.way.as_deref(), Some("harbour"));
    assert!(read.json);
    assert!(args(&[]).is_err());
    assert!(args(&["show", "a", "b"]).is_err());
    assert!(args(&["show", "a", "--way"]).is_err());
    assert!(args(&["show", "--score"]).is_err());
}

#[test]
fn record_text_cannot_start_a_line_of_its_own() {
    assert_eq!(plain("a\nshown: b\u{1b}[2J"), "a shown: b [2J");
    let gap = format!("a{}\u{202e}shown: b", " ".repeat(120));
    assert_eq!(words(&gap), "a shown: b");
    let json = json_text(&serde_json::json!({ "a": "b\u{9b}\u{202e}c" })).unwrap();
    assert!(!json.contains(['\u{9b}', '\u{202e}']), "{json}");
    let back: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(back["a"], "b\u{9b}\u{202e}c");
    let why = complaint(&format!("no\nshown: b\n{USAGE}"));
    assert_eq!(why, format!("no shown: b\n{USAGE}"));
}

#[test]
fn a_difference_names_the_command_and_leaves_the_choice() {
    let none = BTreeMap::new();
    let not_followed = |name: &str| drift_words(&Drift::NotFollowed { name: name.into() }, &none);
    assert!(not_followed("bin:epr").ends_with("epr device follow bin:epr"));
    assert!(not_followed("app:lamad-spa").ends_with("runtime:app-bundle:<name>"));
}
