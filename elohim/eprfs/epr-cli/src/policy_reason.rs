//! The reason each bound policy stands on, and where that reason was authored.
//!
//! `epr flow context` prints it on the GOVERNANCE lines and `epr explain --json` carries it, so a
//! policy bound without its own `why` reads the reason its policy carries rather than `null`.
//!
//! The reason text is the one `eprfs_meta::evaluate_path` expands each bound rule with, so an
//! imported policy's reason comes from its verified content as the evaluator reads it. What the
//! evaluator does not expose is added here: where the reason was authored, and whether a rule's
//! `when` admits a write ([`when_matches`], held against the evaluator's verdicts below).

use std::path::Path;

use eprfs_core::{EprMetaResolution, GovernancePolicyBinding};
use eprfs_meta::GovernanceWrite;
use serde::Serialize;
use serde_json::Value;

use crate::flow::measures::POLICIES_REL;

/// Where a bound policy's reason was authored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyWhyOrigin {
    /// The binding's own `why:` in the `.epr-meta` that binds the policy.
    Binding,
    /// The policy the binding names: its registry row, or the verified content that row imports.
    Registry,
}

/// One bound policy with the reason it stands on and the address that reason was read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundPolicyReason {
    /// The `.epr-meta` rule id that binds the policy.
    pub rule_id: String,
    /// The bound registry key, `id@version`.
    pub policy: String,
    /// The reason the evaluator expanded the rule with, or `None` when it carries none.
    pub why: Option<String>,
    pub origin: Option<PolicyWhyOrigin>,
    /// `<manifest>#<rule id>` for a binding's own reason, `<registry>#<id@version>` for the policy's.
    pub source: Option<String>,
}

/// The reason of every bound policy at `write.path`, in the resolution's order. With `matching`,
/// only the bindings whose expanded `when` admits that write; a binding the evaluator did not
/// expand (a refused import, a failed pin) is then left out, and without `matching` it carries no
/// reason. An evaluation that fails yields nothing, so a screen that prints these never fails on
/// them.
pub fn bound_policy_reasons(
    root: &Path,
    write: &GovernanceWrite,
    matching: bool,
) -> Vec<BoundPolicyReason> {
    let Ok(evaluation) = eprfs_meta::evaluate_path(root, root.join(&write.path), write) else {
        return Vec::new();
    };
    let resolution = &evaluation.resolution;
    resolution
        .effective_policies
        .iter()
        .filter_map(|binding| {
            let expanded = evaluation.rules.iter().find(|rule| {
                rule.id == binding.id && rule.policy_ref.as_deref() == Some(binding.policy.as_str())
            });
            if matching && !expanded.is_some_and(|rule| when_matches(&rule.when, write)) {
                return None;
            }
            let why = expanded.and_then(|rule| rule.why.clone());
            let origin = why.as_ref().map(|_| {
                if binding.why.is_some() {
                    PolicyWhyOrigin::Binding
                } else {
                    PolicyWhyOrigin::Registry
                }
            });
            let source = origin.map(|origin| match origin {
                PolicyWhyOrigin::Binding => format!(
                    "{}#{}",
                    binding_manifest(resolution, binding).unwrap_or_else(|| ".epr-meta".into()),
                    binding.id
                ),
                PolicyWhyOrigin::Registry => format!("{POLICIES_REL}#{}", binding.policy),
            });
            Some(BoundPolicyReason {
                rule_id: binding.id.clone(),
                policy: binding.policy.clone(),
                why,
                origin,
                source,
            })
        })
        .collect()
}

/// The manifest whose binding the resolver kept: the nearest declaring one, which resolution
/// inserts last.
fn binding_manifest(
    resolution: &EprMetaResolution,
    binding: &GovernancePolicyBinding,
) -> Option<String> {
    resolution
        .records
        .iter()
        .rev()
        .find(|record| {
            record.governance.as_ref().is_some_and(|governance| {
                governance
                    .bindings
                    .iter()
                    .any(|candidate| candidate.policy.as_ref() == Some(binding))
            })
        })
        .and_then(|record| record.source.path.as_ref())
        .map(|path| path.as_path().to_string_lossy().replace('\\', "/"))
}

// The single shared function belongs in eprfs-meta and moves there with the next eprfs-meta version bump, because a bump today moves the two bridge lockfiles and selects Edge.
/// Whether a rule's `when` admits the write: a basename glob `write`, `new`, `contains` and
/// `contains-any`, each case-folded as the evaluator folds them. A `when` that is not a mapping
/// admits every write.
fn when_matches(when: &Value, write: &GovernanceWrite) -> bool {
    let Some(when) = when.as_object() else {
        return true;
    };
    if let Some(pattern) = when.get("write").and_then(Value::as_str) {
        let basename = write.path.rsplit(['/', '\\']).next().unwrap_or(&write.path);
        if !wildcard(pattern, basename) {
            return false;
        }
    }
    if when.get("new").and_then(Value::as_bool) == Some(true) && !write.is_new {
        return false;
    }
    let content = write.content.as_deref().unwrap_or("");
    if let Some(needle) = when.get("contains").and_then(Value::as_str) {
        if !content.contains(needle) {
            return false;
        }
    }
    if let Some(needles) = when.get("contains-any").and_then(Value::as_array) {
        if !needles
            .iter()
            .filter_map(Value::as_str)
            .any(|needle| content.contains(needle))
        {
            return false;
        }
    }
    true
}

/// `*` and `?` over the lower-cased bytes, the evaluator's glob.
fn wildcard(pattern: &str, text: &str) -> bool {
    let pattern = pattern.to_lowercase().into_bytes();
    let text = text.to_lowercase().into_bytes();
    let (mut p, mut t, mut star, mut checkpoint) = (0, 0, None, 0);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            checkpoint = t;
        } else if let Some(star_at) = star {
            p = star_at + 1;
            checkpoint += 1;
            t = checkpoint;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn repo(rules: &str, registry: &str) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join(".epr-meta"),
            format!("---\nepr-meta-version: 1\nid: root\nroot: true\nrules:\n{rules}\n---\n"),
        )
        .unwrap();
        fs::create_dir_all(dir.path().join(".claude/epr-meta")).unwrap();
        fs::write(
            dir.path().join(POLICIES_REL),
            format!("epr-meta-policies-version: 1\npolicies:\n{registry}"),
        )
        .unwrap();
        dir
    }

    /// The three reason outcomes: the binding's own, the policy's, and none, each with the address
    /// it was authored at.
    #[test]
    fn a_reason_names_the_binding_when_it_wrote_one_else_the_policy() {
        let dir = repo(
            "  - id: own\n    policy: with-why@1\n    why: the binding's reason\n  \
             - id: row\n    policy: with-why@1\n  \
             - id: none\n    policy: no-why@1",
            "  - id: with-why\n    version: 1\n    class: inject\n    why: the row's\n      reason\n    require-frontmatter: [id]\n  \
             - id: no-why\n    version: 1\n    class: inject\n    require-frontmatter: [id]\n",
        );
        let root = dir.path();
        let ours = bound_policy_reasons(root, &GovernanceWrite::new("note.md"), false);
        // rule id, why, origin, source
        type Outcome<'a> = (
            &'a str,
            Option<&'a str>,
            Option<PolicyWhyOrigin>,
            Option<&'a str>,
        );
        let outcomes: Vec<Outcome<'_>> = ours
            .iter()
            .map(|r| {
                (
                    r.rule_id.as_str(),
                    r.why.as_deref(),
                    r.origin,
                    r.source.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            outcomes,
            // The resolver keeps effective policies in rule-id order, not authored order.
            vec![
                ("none", None, None, None),
                (
                    "own",
                    Some("the binding's reason"),
                    Some(PolicyWhyOrigin::Binding),
                    Some(".epr-meta#own")
                ),
                (
                    "row",
                    Some("the row's reason"),
                    Some(PolicyWhyOrigin::Registry),
                    Some(".claude/epr-meta/policies.yaml#with-why@1")
                ),
            ]
        );
    }

    /// An imported policy's reason lives in its verified portable content; the evaluator refuses a
    /// `why` on the local import row, so a reader of that row alone would print no reason.
    #[test]
    fn an_imported_policys_reason_is_the_one_its_verified_content_carries() {
        use sha2::Digest;

        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::write(
            root.join(".epr-meta"),
            "---\nepr-meta-version: 1\nid: root\nroot: true\nrules:\n  - id: imported\n    policy: shared@1\n---\n",
        )
        .unwrap();
        fs::create_dir_all(root.join(".claude/epr-meta")).unwrap();
        fs::create_dir(root.join("objects")).unwrap();
        let portable = eprfs_meta::portable_policy::PortablePolicy {
            format: eprfs_meta::portable_policy::PORTABLE_POLICY_FORMAT.into(),
            semantics: serde_yaml::from_str(
                "id: shared\nversion: 1\nwhy: the imported reason\nrequire-frontmatter: [id]\n",
            )
            .unwrap(),
        };
        let cid = portable.cid().unwrap();
        fs::write(
            root.join("objects/policy.json"),
            portable.canonical_bytes().unwrap(),
        )
        .unwrap();
        let mut row: serde_yaml::Value = serde_yaml::from_str(&format!(
            "id: shared\nversion: 1\nclass: inject\nscope: {{ write: '*.md' }}\ncontent: {{ cid: {cid}, path: objects/policy.json }}\n"
        ))
        .unwrap();
        let body = eprfs_meta::canonical_body(row.as_mapping().unwrap()).unwrap();
        let pin = format!(
            "sha256:{}",
            eprfs_meta::hex_lower(&sha2::Sha256::digest(body))
        );
        row.as_mapping_mut()
            .unwrap()
            .insert("contentHash".into(), pin.into());
        let registry = serde_json::json!({"epr-meta-policies-version": 1, "policies": [row]});
        fs::write(
            root.join(POLICIES_REL),
            serde_yaml::to_string(&registry).unwrap(),
        )
        .unwrap();

        let write = GovernanceWrite::new("note.md");
        let evaluation = eprfs_meta::evaluate_path(root, root.join("note.md"), &write).unwrap();
        assert!(
            evaluation.diagnostics.is_empty(),
            "the fixture imports cleanly: {:?}",
            evaluation.diagnostics
        );
        let ours = bound_policy_reasons(root, &write, true);
        assert_eq!(ours.len(), 1, "{ours:?}");
        assert_eq!(ours[0].why.as_deref(), Some("the imported reason"));
        assert_eq!(ours[0].origin, Some(PolicyWhyOrigin::Registry));
        assert_eq!(
            ours[0].source.as_deref(),
            Some(".claude/epr-meta/policies.yaml#shared@1")
        );
        let rs = GovernanceWrite::new("lib.rs");
        assert!(
            bound_policy_reasons(root, &rs, true).is_empty(),
            "the imported row's scope still decides which writes it governs"
        );
    }

    /// A route-to rule fires exactly when its `when` admits the write, so the evaluator's verdicts
    /// say, through its public output, which rules match.
    #[test]
    fn the_when_match_agrees_with_the_evaluators_verdicts() {
        let whens = [
            ("any", "{}"),
            ("md", "{ write: '*.MD' }"),
            ("rs", "{ write: '*.rs' }"),
            ("fresh", "{ new: true }"),
            ("needle", "{ contains: needle }"),
            ("either", "{ contains-any: [alpha, beta] }"),
            ("both", "{ write: 'n?te.*', contains: beta }"),
        ];
        let rules: String = whens
            .iter()
            .map(|(id, when)| format!("  - id: {id}\n    policy: routed@1\n    when: {when}\n"))
            .collect();
        let dir = repo(
            rules.trim_end(),
            "  - id: routed\n    version: 1\n    class: inject\n    route-to: { dest: elsewhere }\n",
        );
        let root = dir.path();
        let writes = [
            GovernanceWrite::new("note.md"),
            GovernanceWrite {
                content: Some("has a needle and beta".into()),
                is_new: true,
                ..GovernanceWrite::new("dir/note.rs")
            },
            GovernanceWrite {
                content: Some("alpha".into()),
                ..GovernanceWrite::new("other.txt")
            },
        ];
        for write in &writes {
            let mut ours: Vec<String> = bound_policy_reasons(root, write, true)
                .into_iter()
                .map(|r| r.rule_id)
                .collect();
            let evaluation =
                eprfs_meta::evaluate_path(root, root.join(&write.path), write).unwrap();
            let mut theirs: Vec<String> = evaluation
                .verdicts
                .iter()
                .map(|verdict| verdict.rule_id.clone())
                .collect();
            ours.sort();
            theirs.sort();
            assert_eq!(ours, theirs, "{write:?}");
        }
    }
}
