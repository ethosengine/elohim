//! The standing read for counting: which principal a signer counts as, and how many principals
//! stand behind a set of records.
//!
//! One human with two devices and an agent holds several keys. Counted by key, that human is
//! several voices, so the count is kept on the PRINCIPAL a signer resolves to, read through a
//! [`StandingResolver`]. The interface is section 5 of
//! `genesis/docs/superpowers/specs/2026-12-18-standing-read-claude-ruling-review.md`, as ruled by
//! the steward on 2026-12-18 (rulings S2, S5, S9).
//!
//! Two acts count by this one rule: release promotion (`elohim-storage`, which re-exports these
//! names) and graduation (`epr flow graduate`). Everything here is pure: no conductor, no store,
//! no clock.

use std::collections::BTreeSet;

/// Which namespace a signer is in. Never compared across variants by string.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signer {
    /// `ed01…` multikey hex, as `epr peer verdicts` prints it.
    BritKey(String),
    /// `did:key:…`.
    Device(String),
    /// `uhCAk…`, as the attestation link walk yields it.
    HolochainAgent(String),
}

impl Signer {
    /// The namespace tag and the key, kept apart so no caller compares keys
    /// across namespaces.
    pub fn parts(&self) -> (&'static str, &str) {
        match self {
            Signer::BritKey(k) => ("brit", k),
            Signer::Device(k) => ("device", k),
            Signer::HolochainAgent(k) => ("agent", k),
        }
    }
}

/// The principal a signer counts as: a chain root (native) or an identity root
/// (DNA).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Principal(pub String);

/// Why one record counts zero. Each is a per-record reason, never a refusal of
/// the whole count (that is [`CountRefusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Uncounted {
    UnboundSigner,
    DeviceNotInRoster,
    Contested,
    NoAgentBinding,
    NotAMember,
    UnauthenticatedMembership,
    SpaceMismatch,
    Withdrawn,
    AgentKind,
    GrantInvalid,
    SponsoredRunner,
}

impl Uncounted {
    /// The reason as the standing-read design spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Uncounted::UnboundSigner => "unbound-signer",
            Uncounted::DeviceNotInRoster => "device-not-in-roster",
            Uncounted::Contested => "contested",
            Uncounted::NoAgentBinding => "no-agent-binding",
            Uncounted::NotAMember => "not-a-member",
            Uncounted::UnauthenticatedMembership => "unauthenticated-membership",
            Uncounted::SpaceMismatch => "space-mismatch",
            Uncounted::Withdrawn => "withdrawn",
            Uncounted::AgentKind => "agent-kind",
            Uncounted::GrantInvalid => "grant-invalid",
            Uncounted::SponsoredRunner => "sponsored-runner",
        }
    }
}

/// What one signer resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Counts as `principal`. `represents` names the principals it acts for
    /// under cited grants (S9): a builder excludes all of them.
    Counted {
        principal: Principal,
        represents: Vec<Principal>,
    },
    /// Counts zero, for this reason.
    Uncounted(Uncounted),
}

/// Reads which principal a signer counts as.
pub trait StandingResolver {
    /// Pure over the resolver's own snapshot; `space` and `head` name what it
    /// read.
    fn resolve(&self, signer: &Signer, space: &str, head: &str) -> Resolution;

    /// A name for the reading, carried on every count it produces, so that a
    /// default implementor is always labelled as what it is.
    fn label(&self) -> &'static str;
}

/// Refusals that apply to the whole count, kept apart from per-record reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountRefusal {
    /// The builder's own principal did not resolve, so no record can be shown
    /// not to be the builder's (S9).
    BuilderUnresolved(Uncounted),
    /// The witness could not certify the closure it read (S7). This reader is
    /// not a witness and never returns it.
    NoCertifiedClosure,
}

impl CountRefusal {
    /// The refusal as one stable line.
    pub fn reason(&self) -> String {
        match self {
            CountRefusal::BuilderUnresolved(u) => format!("builder-unresolved:{}", u.as_str()),
            CountRefusal::NoCertifiedClosure => "no-certified-closure".to_string(),
        }
    }
}

/// What a count found. A caller may not drop `uncounted`: it is what makes a
/// short count legible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Count<R> {
    /// Distinct principals that count. This set's size is the number of voices.
    pub principals: BTreeSet<Principal>,
    /// Each counted record with the principal it counted as, in input order.
    pub counted: Vec<(R, Principal)>,
    /// Each record that counts zero, with its reason.
    pub uncounted: Vec<(R, Uncounted)>,
    /// Records that resolve to the builder's principal, to a principal the
    /// builder represents, or to a signer acting for the builder.
    pub builder_excluded: Vec<R>,
}

/// Count the distinct principals behind `records`, excluding the builder's.
///
/// Records are collapsed by principal, so one human's several keys are one
/// voice and a signer that appears twice is one voice. An unresolved signer
/// counts zero under its own reason (S2). An unresolved builder refuses the
/// whole count (S9). Pure: no conductor, no store, no clock.
pub fn count<R: Clone>(
    records: &[(R, Signer)],
    space: &str,
    head: &str,
    builder: &Signer,
    resolver: &dyn StandingResolver,
) -> Result<Count<R>, CountRefusal> {
    let (builder_principal, builder_represents) = match resolver.resolve(builder, space, head) {
        Resolution::Counted {
            principal,
            represents,
        } => (principal, represents),
        Resolution::Uncounted(reason) => return Err(CountRefusal::BuilderUnresolved(reason)),
    };
    let mut excluded: BTreeSet<Principal> = builder_represents.into_iter().collect();
    excluded.insert(builder_principal.clone());

    let mut out = Count {
        principals: BTreeSet::new(),
        counted: Vec::new(),
        uncounted: Vec::new(),
        builder_excluded: Vec::new(),
    };
    for (record, signer) in records {
        match resolver.resolve(signer, space, head) {
            Resolution::Uncounted(reason) => out.uncounted.push((record.clone(), reason)),
            Resolution::Counted {
                principal,
                represents,
            } => {
                if excluded.contains(&principal) || represents.contains(&builder_principal) {
                    out.builder_excluded.push(record.clone());
                } else {
                    out.principals.insert(principal.clone());
                    out.counted.push((record.clone(), principal));
                }
            }
        }
    }
    Ok(out)
}

/// Today's count, labelled as such: every signer is its own principal, so one
/// human's several agent keys still count as several voices. It reproduces the
/// agent-key count this reader made before principals existed, and it decides
/// promotion until the steward switches resolvers. An empty key is unbound.
#[derive(Debug, Clone, Copy, Default)]
pub struct EachSignerIsItsOwnPrincipal;

impl StandingResolver for EachSignerIsItsOwnPrincipal {
    fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
        let (namespace, key) = signer.parts();
        if key.trim().is_empty() {
            return Resolution::Uncounted(Uncounted::UnboundSigner);
        }
        Resolution::Counted {
            principal: Principal(format!("{namespace}:{key}")),
            represents: Vec::new(),
        }
    }

    fn label(&self) -> &'static str {
        "each-signer-is-its-own-principal"
    }
}

/// S2 on a node that has no agent-to-principal read: nothing is shown to be a
/// principal, so every signer counts zero and the builder cannot be resolved.
/// The shadow beside today's count; it decides nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStandingRead;

impl StandingResolver for NoStandingRead {
    fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
        Resolution::Uncounted(match signer {
            Signer::BritKey(_) => Uncounted::UnboundSigner,
            Signer::Device(_) => Uncounted::DeviceNotInRoster,
            Signer::HolochainAgent(_) => Uncounted::NoAgentBinding,
        })
    }

    fn label(&self) -> &'static str {
        "s2-no-standing-read"
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A map from a key to what it resolves to. An absent key has no agent binding (S2).
    struct FakeStanding(BTreeMap<&'static str, Resolution>);

    impl StandingResolver for FakeStanding {
        fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
            self.0
                .get(signer.parts().1)
                .cloned()
                .unwrap_or(Resolution::Uncounted(Uncounted::NoAgentBinding))
        }

        fn label(&self) -> &'static str {
            "fake-standing"
        }
    }

    fn counts_as(name: &str, represents: &[&str]) -> Resolution {
        Resolution::Counted {
            principal: Principal(name.to_string()),
            represents: represents
                .iter()
                .map(|name| Principal(name.to_string()))
                .collect(),
        }
    }

    fn agent(key: &str) -> Signer {
        Signer::HolochainAgent(key.to_string())
    }

    #[test]
    fn several_keys_of_one_principal_are_one_voice_and_the_builders_side_is_excluded() {
        let resolver = FakeStanding(BTreeMap::from([
            ("builder", counts_as("ana", &["coop"])),
            ("laptop", counts_as("ben", &[])),
            ("phone", counts_as("ben", &[])),
            ("coop", counts_as("coop", &[])),
            ("runner", counts_as("runner", &["ana"])),
        ]));
        let records: Vec<(&str, Signer)> = ["laptop", "phone", "coop", "runner", "stranger"]
            .map(|key| (key, agent(key)))
            .to_vec();
        let found = count(&records, "space", "head", &agent("builder"), &resolver)
            .expect("the builder resolves");
        assert_eq!(
            found.principals,
            BTreeSet::from([Principal("ben".to_string())])
        );
        assert_eq!(found.builder_excluded, ["coop", "runner"]);
        assert_eq!(found.uncounted, [("stranger", Uncounted::NoAgentBinding)]);
    }

    #[test]
    fn an_unresolved_builder_refuses_the_whole_count() {
        let resolver = FakeStanding(BTreeMap::from([("laptop", counts_as("ben", &[]))]));
        assert_eq!(
            count(
                &[("laptop", agent("laptop"))],
                "space",
                "head",
                &agent("builder"),
                &resolver
            ),
            Err(CountRefusal::BuilderUnresolved(Uncounted::NoAgentBinding))
        );
    }
}
