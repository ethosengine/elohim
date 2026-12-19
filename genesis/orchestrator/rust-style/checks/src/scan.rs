use crate::repository::{self, Report, Snapshot};
pub use elohim_rust_style::scan::Finding;
use proc_macro2::Span;
use quote::ToTokens;
use std::cell::Cell;
use syn::{punctuated::Punctuated, visit::Visit, Meta, Token};

#[derive(Clone, Copy, PartialEq)]
pub enum Rule {
    Safety,
    Format,
}

// The shared synchronous evaluator takes a plain scanner function. Bind one rule
// for one comparison so a formatter cleanup cannot pay down unsafe-code debt.
thread_local! {
    static ACTIVE: Cell<Option<Rule>> = const { Cell::new(None) };
    static PARSES: Cell<usize> = const { Cell::new(0) };
}

pub fn parse_count() -> usize {
    PARSES.get()
}

impl Rule {
    pub fn id(self) -> &'static str {
        match self {
            Self::Safety => "RS-SAF-01",
            Self::Format => "RS-FMT-02",
        }
    }
    pub fn compare(
        self,
        before: &Snapshot,
        after: &Snapshot,
        base: &str,
        head: &str,
    ) -> Result<Report, String> {
        let prior = ACTIVE.replace(Some(self));
        let result = repository::compare(before, after, base.into(), head.into());
        ACTIVE.set(prior);
        result
    }

    fn inspect(self, path: &str, source: &str) -> Result<Vec<Finding>, String> {
        // A negative token prefilter only. Comments and strings cannot create findings.
        if !source.contains(match self {
            Self::Safety => "unsafe",
            Self::Format => "rustfmt",
        }) {
            return Ok(Vec::new());
        }
        PARSES.set(PARSES.get() + 1);
        let file = syn::parse_file(source).map_err(|e| format!("{path}: {e}"))?;
        let mut visitor = Checks {
            rule: self,
            path,
            lines: source.lines().collect(),
            findings: Vec::new(),
            scope: Vec::new(),
        };
        visitor.visit_file(&file);
        Ok(visitor.findings)
    }
}

pub fn active_rule() -> Option<Rule> {
    ACTIVE.get()
}

pub fn scan(path: &str, source: &str) -> Result<Vec<Finding>, String> {
    active_rule()
        .ok_or("missing style rule")?
        .inspect(path, source)
}

struct Checks<'a> {
    rule: Rule,
    path: &'a str,
    lines: Vec<&'a str>,
    findings: Vec<Finding>,
    scope: Vec<String>,
}

impl Checks<'_> {
    fn check(&mut self, span: Span, identity: String) {
        let line = span.start().line;
        let comments = self.lines[..line - 1]
            .iter()
            .rev()
            .map_while(|s| s.trim_start().strip_prefix("//").map(str::trim));
        let explained = comments.filter(|s| !s.starts_with(['/', '!'])).any(|s| {
            let reason = match self.rule {
                Rule::Safety => s.strip_prefix("SAFETY:").unwrap_or_default(),
                Rule::Format => s,
            };
            reason.chars().any(char::is_alphanumeric)
        });
        if !explained {
            self.findings.push(Finding {
                rule: self.rule.id().into(),
                path: self.path.into(),
                line,
                scope: self.scope.join("::"),
                attribute: identity,
                detail: match self.rule {
                    Rule::Safety => "explain the preconditions in an adjacent // SAFETY: comment",
                    Rule::Format => "explain the deliberate layout immediately above rustfmt::skip",
                }
                .into(),
            });
        }
    }
    fn formatter(&mut self, meta: &Meta, span: Span) {
        if meta.path().is_ident("cfg_attr") {
            if let Meta::List(list) = meta {
                if let Ok(parts) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                {
                    for nested in parts.iter().skip(1) {
                        self.formatter(nested, span);
                    }
                }
            }
        } else if meta
            .path()
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .eq(["rustfmt", "skip"])
        {
            self.check(span, "rustfmt::skip".into());
        }
    }
}

impl<'ast> Visit<'ast> for Checks<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        let name = match item {
            syn::Item::Fn(f) => Some(f.sig.ident.to_string()),
            syn::Item::Mod(m) => Some(m.ident.to_string()),
            syn::Item::Impl(i) => Some(i.self_ty.to_token_stream().to_string()),
            syn::Item::Struct(s) => Some(s.ident.to_string()),
            syn::Item::Enum(e) => Some(e.ident.to_string()),
            _ => None,
        };
        if let Some(n) = &name {
            self.scope.push(n.clone());
        }
        syn::visit::visit_item(self, item);
        if name.is_some() {
            self.scope.pop();
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.scope.push(f.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, f);
        self.scope.pop();
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        // Assertions, formatting calls and other expression-list macros contain
        // real Rust expressions. Leave custom token languages to their expander.
        if let Ok(args) = mac.parse_body_with(Punctuated::<syn::Expr, Token![,]>::parse_terminated)
        {
            for (index, arg) in args.iter().enumerate() {
                // rustfmt can put the first argument of an assertion on the
                // next line. A proof immediately above the invocation still
                // belongs to that block, never to later arguments.
                if let syn::Expr::Unsafe(e) = arg {
                    let start = mac.path.segments[0].ident.span();
                    if self.rule == Rule::Safety
                        && index == 0
                        && e.unsafe_token.span.start().line == start.start().line + 1
                    {
                        self.check(start, e.block.to_token_stream().to_string());
                        syn::visit::visit_expr_unsafe(self, e);
                        continue;
                    }
                }
                self.visit_expr(arg);
            }
        }
    }

    fn visit_expr_unsafe(&mut self, e: &'ast syn::ExprUnsafe) {
        if self.rule == Rule::Safety {
            self.check(e.unsafe_token.span, e.block.to_token_stream().to_string());
        }
        syn::visit::visit_expr_unsafe(self, e);
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        if self.rule == Rule::Safety {
            if let Some(token) = i.unsafety {
                self.check(
                    token.span,
                    i.trait_
                        .as_ref()
                        .map(|(_, p, _)| p.to_token_stream().to_string())
                        .unwrap_or_default(),
                );
            }
        }
        syn::visit::visit_item_impl(self, i);
    }
    fn visit_attribute(&mut self, a: &'ast syn::Attribute) {
        if self.rule == Rule::Format {
            self.formatter(&a.meta, a.pound_token.span);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(body: &str) -> Snapshot {
        Snapshot {
            files: [
                (
                    repository::POLICY.into(),
                    r#"{"version":1,"rules":["RS-GOV-04"],"external_roots":[]}"#.into(),
                ),
                ("demo/Cargo.toml".into(), "[package]\nname='demo'".into()),
                ("demo/src/lib.rs".into(), body.into()),
            ]
            .into(),
        }
    }

    #[test]
    fn each_rule_has_an_independent_debt_floor() {
        let before = snapshot("#[rustfmt::skip] fn f() { unsafe { work() } }");
        let after = snapshot("fn f() { unsafe { work() } }");
        let safety = Rule::Safety.compare(&before, &after, "a", "b").unwrap();
        assert_eq!(safety.crates["demo"].before, 1);
        assert_eq!(safety.crates["demo"].after, 1);
        assert!(safety.failures.iter().any(|s| s.contains("must remove")));
        let fmt = Rule::Format.compare(&before, &after, "a", "b").unwrap();
        assert!(fmt.failures.is_empty());
        assert_eq!(fmt.crates["demo"].before, 1);
        assert_eq!(fmt.crates["demo"].after, 0);
    }

    #[test]
    fn new_operations_cannot_borrow_a_removed_proof_or_another_scopes_debt() {
        let before = snapshot("fn f() { unsafe { old() } }");
        for new in ["fn g() { unsafe { old() } }", "fn f() { unsafe { new() } }"] {
            let report = Rule::Safety
                .compare(&before, &snapshot(new), "a", "b")
                .unwrap();
            assert!(report.failures.iter().any(|s| s.contains("RS-SAF-01 new")));
        }
    }

    #[test]
    fn adjacent_proofs_cover_blocks_and_impls_in_all_cfg_branches() {
        let source = r#"
// SAFETY: The type owns all its data.
// No aliases escape.
unsafe impl Send for Owned {}
#[cfg(any())]
unsafe impl Sync for Other {}
fn f() {
    // SAFETY:
    unsafe { a() }
    // SAFETY: This proof is detached.

    unsafe { b() }
    // SAFETY: The input is initialized.
    let _ = unsafe { c() };
    let _ = "unsafe { example() }";
}
"#;
        let hits = Rule::Safety.inspect("x.rs", source).unwrap();
        assert_eq!(hits.iter().map(|h| h.line).collect::<Vec<_>>(), [6, 9, 12]);
    }

    #[test]
    fn expressions_inside_assertions_still_need_proofs() {
        let source = r#"fn test() {
    assert_eq!(unsafe { read() }, 1);
    // SAFETY: The pointer references a live local.
    assert_eq!(unsafe { read() }, 2);
    // SAFETY: The pointer still references a live local.
    assert_eq!(
        unsafe { read() },
        3
    );
}"#;
        let hits = Rule::Safety.inspect("x.rs", source).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
    }

    #[test]
    fn missing_measurements_and_suppression_are_never_paydown() {
        let before = snapshot("fn f() { unsafe { work() } }");
        let after = snapshot(
            r#"#[allow(unsafe_code, reason = "test fixture")] fn f() { unsafe { work() } }"#,
        );
        let report = Rule::Safety.compare(&before, &after, "a", "b").unwrap();
        assert!(!report.failures.is_empty());
        assert!(Rule::Safety
            .compare(&before, &snapshot("fn f() { unsafe {"), "a", "b")
            .is_err());
    }

    #[test]
    fn strict_subtrees_reject_inherited_debt_and_cannot_be_demoted() {
        let src = "#[rustfmt::skip] fn f() { unsafe { work() } }";
        let mut strict = snapshot(src);
        strict.files.insert("demo/.epr-meta".into(), "---\nepr-meta-version: 1\nid: demo\nrules:\n  - id: strict\n    policy: rust-style-strict@1\n---\n".into());
        for rule in [Rule::Format, Rule::Safety] {
            let inherited = rule.compare(&strict, &strict, "a", "b").unwrap();
            assert!(inherited.failures.iter().any(|s| s.contains("strict")));
            let demoted = rule
                .compare(&strict, &snapshot("fn f() {}"), "a", "b")
                .unwrap();
            assert!(demoted.failures.iter().any(|s| s.contains("weakened")));
        }
    }

    #[test]
    fn formatter_checks_nested_cfg_and_ignores_strings() {
        let source = r##"
// Keep protocol fields aligned with the byte offsets.
#[rustfmt::skip]
const BYTES: &[u8] = &[1,2];
#[cfg_attr(test,cfg_attr(unix,rustfmt::skip))]
fn f() { let _ = "#[rustfmt::skip]"; }
"##;
        let hits = Rule::Format.inspect("x.rs", source).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].scope, "f");
    }
}
