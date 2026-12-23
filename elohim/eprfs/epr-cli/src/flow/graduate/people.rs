//! Whose a key is: the identity closure, the groups and the builder's side (the contract's §3.2 and
//! §3.4).
//!
//! A right to act for someone is not being them. A key counts as a person only when it is shown to
//! be that person's own and is tied to nobody else. A key tied to several people counts as nobody
//! and joins them into one group, which has one voice at most. Joining can only lower the count.

use std::collections::{BTreeMap, BTreeSet};

use elohim_epr_rea::standing::{Signer, Uncounted};

use super::evidence::{
    Grant, IdentityReader, KeyHolder, KeyTies, Members, Membership, RootKeys, RosterTie,
};
use super::frame::{KeyEntry, Raw, RootEntry};
use super::refusal::Short;
use super::request::ActionHash;

/// Everyone a graduation touches, read until no new key or identity appears.
#[derive(Debug)]
pub(super) struct People {
    keys: BTreeMap<Signer, KeyTies>,
    roots: BTreeMap<ActionHash, Root>,
    /// Each key and every identity it is tied to, by its own ties or by the identity's key set.
    tied: BTreeMap<Signer, BTreeSet<ActionHash>>,
    /// Each identity and the name of its group: the group's lowest identity in byte order.
    groups: BTreeMap<ActionHash, ActionHash>,
}

#[derive(Debug)]
struct Root {
    keys: RootKeys,
    members: Option<Members>,
}

impl People {
    /// Ask both questions in turn, from `keys` and `roots`, until nothing new appears. One answer
    /// that is not whole makes the whole reading short: a missing tie could split one voice in two.
    pub(super) fn read(
        reader: &dyn IdentityReader,
        keys: BTreeSet<Signer>,
        roots: BTreeSet<ActionHash>,
    ) -> Result<Self, Short> {
        let (mut next_keys, mut next_roots) = (keys, roots);
        let mut keys: BTreeMap<Signer, KeyTies> = BTreeMap::new();
        let mut roots: BTreeMap<ActionHash, Root> = BTreeMap::new();
        loop {
            if let Some(key) = next_keys.pop_first() {
                if keys.contains_key(&key) {
                    continue;
                }
                let ties = reader.roots_of(&key).whole()?;
                next_roots.extend(own_ties(&ties));
                keys.insert(key, ties);
            } else if let Some(root) = next_roots.pop_first() {
                if roots.contains_key(&root) {
                    continue;
                }
                let held = reader.keys_of(&root).whole()?;
                let members = reader.members_of(&root).whole()?;
                next_keys.extend(held.keys.iter().cloned());
                next_roots.extend(held.same_as.iter().cloned());
                next_roots.extend(members.iter().flat_map(|held| held.members.iter().cloned()));
                roots.insert(
                    root,
                    Root {
                        keys: held,
                        members,
                    },
                );
            } else {
                break;
            }
        }
        let mut tied: BTreeMap<Signer, BTreeSet<ActionHash>> = keys
            .iter()
            .map(|(key, ties)| (key.clone(), own_ties(ties)))
            .collect();
        for (root, held) in &roots {
            for key in &held.keys.keys {
                tied.entry(key.clone()).or_default().insert(root.clone());
            }
        }
        let links = roots
            .iter()
            .map(|(root, held)| {
                let mut link = held.keys.same_as.clone();
                link.insert(root.clone());
                link
            })
            .chain(tied.values().cloned());
        let groups = grouped(links);
        Ok(Self {
            keys,
            roots,
            tied,
            groups,
        })
    }

    /// The identity `key` counts as, or why it counts as nobody.
    pub(super) fn person(&self, key: &Signer) -> Result<ActionHash, Uncounted> {
        let Some(ties) = self.keys.get(key) else {
            return Err(Uncounted::UnboundSigner);
        };
        match ties.holder {
            KeyHolder::Member => {}
            KeyHolder::ElohimAgent => return Err(Uncounted::AgentKind),
            KeyHolder::SponsoredRunner => return Err(Uncounted::SponsoredRunner),
        }
        if ties.roster == RosterTie::Contested {
            return Err(Uncounted::Contested);
        }
        let mut tied = self.tied.get(key).into_iter().flatten();
        match (tied.next(), tied.next()) {
            (Some(root), None) if is_shown_to_be(ties, root) => Ok(root.clone()),
            (Some(_), None) => Err(Uncounted::NoAgentBinding),
            (Some(_), Some(_)) => Err(Uncounted::Contested),
            (None, _) => Err(match (key, &ties.roster) {
                (_, RosterTie::Named { .. }) | (Signer::HolochainAgent(_), _) => {
                    Uncounted::NoAgentBinding
                }
                (Signer::BritKey(_), _) => Uncounted::UnboundSigner,
                (Signer::Device(_), _) => Uncounted::DeviceNotInRoster,
            }),
        }
    }

    /// The builder, who must be one person. A key tied to several is still the builder when it
    /// created exactly one of them. Two roster rows for the key leave no builder at all.
    pub(super) fn builder(&self, key: &Signer) -> Result<ActionHash, Uncounted> {
        self.person(key).or_else(|reason| {
            let Some(ties) = self.keys.get(key) else {
                return Err(reason);
            };
            let mut created = ties.created.iter();
            match (created.next(), created.next()) {
                (Some(own), None)
                    if reason == Uncounted::Contested && ties.roster != RosterTie::Contested =>
                {
                    Ok(own.clone())
                }
                _ => Err(reason),
            }
        })
    }

    /// The name of `root`'s group. From the grouping on, every principal is written by this name.
    pub(super) fn group(&self, root: &ActionHash) -> ActionHash {
        self.groups
            .get(root)
            .cloned()
            .unwrap_or_else(|| root.clone())
    }

    /// The groups `key` is tied to in any way, a right to act included.
    pub(super) fn groups_of(&self, key: &Signer) -> BTreeSet<ActionHash> {
        self.tied
            .get(key)
            .into_iter()
            .flatten()
            .map(|root| self.group(root))
            .collect()
    }

    pub(super) fn is_tied(&self, key: &Signer, root: &ActionHash) -> bool {
        self.tied.get(key).is_some_and(|tied| tied.contains(root))
    }

    /// The groups inside `root` when it is a collective, through collectives inside it. Empty for
    /// a person.
    pub(super) fn members(&self, root: &ActionHash) -> BTreeSet<ActionHash> {
        let mut seen = BTreeSet::from([root]);
        let mut next = vec![root];
        let mut inside = BTreeSet::new();
        while let Some(one) = next.pop() {
            let held = self.roots.get(one).and_then(|held| held.members.as_ref());
            for member in held.into_iter().flat_map(|held| &held.members) {
                if seen.insert(member) {
                    inside.insert(self.group(member));
                    next.push(member);
                }
            }
        }
        inside
    }

    /// Everyone excluded with the builder: their group, whoever their group represents or is
    /// represented by under a standing grant, and every collective that holds them.
    pub(super) fn side_of(&self, builder: &ActionHash, grants: &[Grant]) -> BTreeSet<ActionHash> {
        let own = self.group(builder);
        let mut side = BTreeSet::from([own.clone()]);
        for grant in grants.iter().filter(|grant| grant.standing) {
            let grantee = self.groups_of(&grant.grantee);
            let principal = self.group(&grant.principal);
            if grantee.contains(&own) {
                side.insert(principal.clone());
            }
            if principal == own {
                side.extend(grantee);
            }
        }
        for root in self.roots.keys() {
            if self.members(root).contains(&own) {
                side.insert(self.group(root));
            }
        }
        side
    }

    /// The first identity of the group named `name` whose complete key set, or complete member
    /// list, nothing certifies.
    pub(super) fn uncertified(&self, name: &str) -> Option<String> {
        self.roots
            .iter()
            .filter(|(root, _)| self.group(root).as_str() == name)
            .find_map(|(root, held)| {
                let members_open = held
                    .members
                    .as_ref()
                    .is_some_and(|members| members.certificate.is_none());
                if held.keys.certificate.is_none() {
                    Some(format!("{root}: its complete key set is not shown"))
                } else if members_open {
                    Some(format!("{root}: its complete member list is not shown"))
                } else {
                    None
                }
            })
    }

    /// Everyone read, as the bundle carries them.
    pub(super) fn entries(
        &self,
        memberships: &BTreeMap<ActionHash, Membership>,
    ) -> (Vec<KeyEntry>, Vec<RootEntry>) {
        let keys = self
            .keys
            .iter()
            .map(|(key, ties)| KeyEntry {
                key: key_name(key),
                roots: self.tied.get(key).into_iter().flatten().cloned().collect(),
                proofs: ties.proofs.iter().cloned().map(Raw).collect(),
            })
            .collect();
        let roots = self
            .roots
            .iter()
            .map(|(root, held)| {
                let members = held.members.as_ref();
                RootEntry {
                    root: root.clone(),
                    group: self.group(root),
                    keys: held.keys.keys.iter().map(key_name).collect(),
                    key_set: held.keys.certificate.clone().map(Raw),
                    same_as: held.keys.same_as.iter().cloned().collect(),
                    members: members
                        .into_iter()
                        .flat_map(|held| held.members.iter().cloned())
                        .collect(),
                    member_set: members.and_then(|held| held.certificate.clone()).map(Raw),
                    membership: memberships
                        .get(root)
                        .and_then(|held| held.signed.clone())
                        .map(Raw),
                }
            })
            .collect();
        (keys, roots)
    }
}

/// A key with its namespace, as the bundle writes it.
fn key_name(key: &Signer) -> String {
    let (namespace, key) = key.parts();
    format!("{namespace}:{key}")
}

/// Every identity a key's own records tie it to.
fn own_ties(ties: &KeyTies) -> BTreeSet<ActionHash> {
    let rostered = match &ties.roster {
        RosterTie::Named { identity } => identity.clone(),
        RosterTie::Unnamed | RosterTie::Contested => None,
    };
    ties.created
        .iter()
        .chain(&ties.bindings)
        .cloned()
        .chain(rostered)
        .collect()
}

/// Positive evidence that the key is `root`'s own: it created that identity, or the person's roster
/// names it by a row both keys signed.
fn is_shown_to_be(ties: &KeyTies, root: &ActionHash) -> bool {
    ties.created.contains(root)
        || matches!(&ties.roster, RosterTie::Named { identity: Some(own) } if own == root)
}

/// Join identities that share a link into groups, and name each by its lowest identity.
fn grouped(links: impl Iterator<Item = BTreeSet<ActionHash>>) -> BTreeMap<ActionHash, ActionHash> {
    let mut groups: Vec<BTreeSet<ActionHash>> = Vec::new();
    for mut link in links {
        let (touching, mut apart): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|group| !group.is_disjoint(&link));
        link.extend(touching.into_iter().flatten());
        apart.push(link);
        groups = apart;
    }
    let mut named = BTreeMap::new();
    for group in &groups {
        if let Some(name) = group.first() {
            named.extend(group.iter().map(|root| (root.clone(), name.clone())));
        }
    }
    named
}
