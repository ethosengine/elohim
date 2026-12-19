//! The reason each bound policy stands on, and where that reason was authored.
//!
//! `epr flow context` prints it on the GOVERNANCE lines and `epr explain --json` carries it, so a
//! policy bound without its own `why` reads its registry row's reason rather than `null`.
//!
//! Two rules here restate private rules of `eprfs-meta`'s evaluator: the reason fallback
//! ([`policy_binding_why`]) and the `when` match ([`when_matches`]). The unit tests below hold
//! each against what `eprfs_meta::evaluate_path` itself surfaces for the same fixture.

use std::collections::BTreeMap;
use std::path::Path;

use eprfs_core::{EprMetaResolution, GovernancePolicyBinding};
use eprfs_meta::GovernanceWrite;
use serde::Serialize;
use serde_json::Value;

use crate::flow::concern::{scalar, yaml_rows};
use crate::flow::measures::POLICIES_REL;

/// Where a bound policy's reason was authored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyWhyOrigin {
    /// The binding's own `why:` in the `.epr-meta` that binds the policy.
    Binding,
    /// The `why:` of the registry row the binding names.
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
    /// The resolved reason, or `None` when neither the binding nor the registry row carries one.
    pub why: Option<String>,
    pub origin: Option<PolicyWhyOrigin>,
    /// `<manifest>#<rule id>` for a binding's own reason, `<registry>#<id@version>` for the row's.
    pub source: Option<String>,
}

/// One registry row, as far as a reason read needs it.
struct RegistryRow {
    why: Option<String>,
    scope: Option<Value>,
}

// The single shared function belongs in eprfs-meta and moves there with the next eprfs-meta version bump, because a bump today moves the two bridge lockfiles and selects Edge.
/// The reason a policy binding stands on: the binding's own `why` when its author wrote one, else
/// the registry row's.
pub fn policy_binding_why(
    binding: &GovernancePolicyBinding,
    registry_why: Option<&str>,
) -> Option<(String, PolicyWhyOrigin)> {
    match &binding.why {
        Some(why) => Some((why.clone(), PolicyWhyOrigin::Binding)),
        None => registry_why.map(|why| (why.to_owned(), PolicyWhyOrigin::Registry)),
    }
}

/// The reason of every bound policy in `resolution`, in its order. With `write`, only the bindings
/// whose `when` (the binding's, else the registry row's `scope`) matches that write.
pub fn bound_policy_reasons(
    root: &Path,
    resolution: &EprMetaResolution,
    write: Option<&GovernanceWrite>,
) -> Vec<BoundPolicyReason> {
    let registry = registry_rows(root);
    resolution
        .effective_policies
        .iter()
        .filter_map(|binding| {
            let row = registry.get(&binding.policy);
            if let Some(write) = write {
                let when = binding
                    .when
                    .clone()
                    .or_else(|| row.and_then(|row| row.scope.clone()))
                    .unwrap_or(Value::Null);
                if !when_matches(&when, write) {
                    return None;
                }
            }
            let resolved = policy_binding_why(binding, row.and_then(|row| row.why.as_deref()));
            let source = resolved.as_ref().map(|(_, origin)| match origin {
                PolicyWhyOrigin::Binding => format!(
                    "{}#{}",
                    binding_manifest(resolution, binding).unwrap_or_else(|| ".epr-meta".into()),
                    binding.id
                ),
                PolicyWhyOrigin::Registry => format!("{POLICIES_REL}#{}", binding.policy),
            });
            let (why, origin) =
                resolved.map_or((None, None), |(why, origin)| (Some(why), Some(origin)));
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

/// The registry's rows keyed `id@version`; a later duplicate wins, as in the evaluator's load.
fn registry_rows(root: &Path) -> BTreeMap<String, RegistryRow> {
    yaml_rows(root, POLICIES_REL, "policies")
        .iter()
        .filter_map(|row| {
            let key = format!("{}@{}", scalar(row, "id")?, scalar(row, "version")?);
            let why = row
                .get("why")
                .and_then(serde_yaml::Value::as_str)
                .map(str::to_owned);
            let scope = row
                .get("scope")
                .and_then(|scope| serde_json::to_value(scope).ok());
            Some((key, RegistryRow { why, scope }))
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

    /// The three reason outcomes, held against the reason eprfs-meta's own evaluation expands
    /// each bound policy with.
    #[test]
    fn the_reason_fallback_agrees_with_the_evaluators_expanded_policy() {
        let dir = repo(
            "  - id: own\n    policy: with-why@1\n    why: the binding's reason\n  \
             - id: row\n    policy: with-why@1\n  \
             - id: none\n    policy: no-why@1",
            "  - id: with-why\n    version: 1\n    class: inject\n    why: the row's\n      reason\n    require-frontmatter: [id]\n  \
             - id: no-why\n    version: 1\n    class: inject\n    require-frontmatter: [id]\n",
        );
        let root = dir.path();
        let resolution = eprfs_meta::resolve_path(root, root.join("note.md")).unwrap();
        let ours = bound_policy_reasons(root, &resolution, None);
        let outcomes: Vec<(&str, Option<&str>, Option<PolicyWhyOrigin>)> = ours
            .iter()
            .map(|r| (r.rule_id.as_str(), r.why.as_deref(), r.origin))
            .collect();
        assert_eq!(
            outcomes,
            // The resolver keeps effective policies in rule-id order, not authored order.
            vec![
                ("none", None, None),
                (
                    "own",
                    Some("the binding's reason"),
                    Some(PolicyWhyOrigin::Binding)
                ),
                (
                    "row",
                    Some("the row's reason"),
                    Some(PolicyWhyOrigin::Registry)
                ),
            ]
        );

        let evaluation =
            eprfs_meta::evaluate_path(root, root.join("note.md"), &GovernanceWrite::new("note.md"))
                .unwrap();
        for reason in &ours {
            let expanded = evaluation
                .rules
                .iter()
                .find(|rule| rule.id == reason.rule_id)
                .unwrap_or_else(|| panic!("{} expanded", reason.rule_id));
            assert_eq!(expanded.why, reason.why, "{}", reason.rule_id);
        }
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
            let resolution = eprfs_meta::resolve_path(root, root.join(&write.path)).unwrap();
            let mut ours: Vec<String> = bound_policy_reasons(root, &resolution, Some(write))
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
