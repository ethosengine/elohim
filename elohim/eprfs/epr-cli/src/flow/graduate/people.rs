//! Whose a key is: the identity closure, the groups and the builder's side (the contract's §3.2 and
//! §3.4).
//!
//! A right to act for someone is not being them. A key counts as a person only when it is shown to
//! be that person's own and is tied to nobody else. A key tied to several people counts as nobody
//! and joins them into one group, which has one voice at most. Joining can only lower the count.

use std::collections::{BTreeMap, BTreeSet};

use elohim_epr_rea::standing::{Signer, Uncounted};

use super::account::Joined;
use super::evidence::{
    is_given, Grant, IdentityReader, KeyHolder, KeyTies, Members, Membership, RootKeys, RosterTie,
};
use super::frame::{KeyEntry, Raw, RootEntry};
use super::refusal::Short;
use super::request::ActionHash;

/// The most keys and identities, together, that one graduation reads about.
pub(super) const MAX_IDENTITY_READS: usize = 4096;

/// Everyone a graduation touches, read until no new key or identity appears.
#[derive(Debug)]
pub(super) struct People {
    keys: BTreeMap<Signer, KeyTies>,
    roots: BTreeMap<ActionHash, Root>,
    /// Each key and every identity it is tied to, by its own ties or by the identity's key set.
    tied: BTreeMap<Signer, BTreeSet<ActionHash>>,
    /// Each identity and the name of its group: the group's lowest identity, in the order of
    /// [`ActionHash`].
    groups: BTreeMap<ActionHash, ActionHash>,
    /// Each group with a collective in it, and the groups that collective holds.
    inside: BTreeMap<ActionHash, BTreeSet<ActionHash>>,
    /// Each group with an identity whose complete key set nothing shows, and one such identity.
    open_keys: BTreeMap<ActionHash, ActionHash>,
    /// The same for a collective whose complete member list nothing shows.
    open_members: BTreeMap<ActionHash, ActionHash>,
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
                within_limit(keys.len() + roots.len())?;
                let ties = reader.roots_of(&key).whole()?;
                let shown = !ties.proofs.is_empty() || !says_something(&ties);
                if !shown || !ties.proofs.iter().all(|proof| is_given(proof)) {
                    return Err(Short::new(
                        key_name(&key),
                        "the record that shows whose it is was not read",
                    ));
                }
                next_roots.extend(own_ties(&ties));
                keys.insert(key, ties);
            } else if let Some(root) = next_roots.pop_first() {
                if roots.contains_key(&root) {
                    continue;
                }
                within_limit(keys.len() + roots.len())?;
                let held = reader.keys_of(&root).whole()?;
                let members = reader.members_of(&root).whole()?;
                let listed = members.iter().flat_map(|held| &held.certificate);
                if !held
                    .certificate
                    .iter()
                    .chain(listed)
                    .all(|one| is_given(one))
                {
                    return Err(Short::new(
                        root.as_str(),
                        "a certificate it is said to have was not read",
                    ));
                }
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
        let mut people = Self {
            groups: grouped(links),
            keys,
            roots,
            tied,
            inside: BTreeMap::new(),
            open_keys: BTreeMap::new(),
            open_members: BTreeMap::new(),
        };
        people.index();
        Ok(people)
    }

    /// Write what each identity says of its members and its certificates under its group's name.
    fn index(&mut self) {
        let mut inside: BTreeMap<ActionHash, BTreeSet<ActionHash>> = BTreeMap::new();
        let (mut open_keys, mut open_members) = (BTreeMap::new(), BTreeMap::new());
        for (root, held) in &self.roots {
            let own = self.group(root);
            if held.keys.certificate.is_none() {
                open_keys.entry(own.clone()).or_insert(root.clone());
            }
            if let Some(held) = &held.members {
                if held.certificate.is_none() {
                    open_members.entry(own.clone()).or_insert(root.clone());
                }
                let members = held.members.iter().map(|member| self.group(member));
                inside.entry(own).or_default().extend(members);
            }
        }
        self.inside = inside;
        self.open_keys = open_keys;
        self.open_members = open_members;
    }

    /// The identity `key` counts as, or why it counts as nobody: by every tie it has or had.
    pub(super) fn person(&self, key: &Signer) -> Result<ActionHash, Uncounted> {
        self.one_person(key, self.tied.get(key).unwrap_or(&BTreeSet::new()))
    }

    /// The one identity among `tied` that `key` is shown to be, or why it is nobody.
    fn one_person(
        &self,
        key: &Signer,
        tied: &BTreeSet<ActionHash>,
    ) -> Result<ActionHash, Uncounted> {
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
        let mut tied = tied.iter();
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

    /// Whether `root` is a collective: an identity with members, and so no single person.
    fn is_collective(&self, root: &ActionHash) -> bool {
        self.roots
            .get(root)
            .is_some_and(|held| held.members.is_some())
    }

    /// The builder, one person or one collective. A key tied to several is still the builder when it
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

    /// The groups `key` is or was tied to in any way, a right to act included.
    pub(super) fn groups_of(&self, key: &Signer) -> BTreeSet<ActionHash> {
        self.tied
            .get(key)
            .into_iter()
            .flatten()
            .map(|root| self.group(root))
            .collect()
    }

    /// Whether `key` may act for `root` now: by what its own records say today. A key that an
    /// identity's key set still lists from before joins people, and gives no authority.
    pub(super) fn acts_for(&self, key: &Signer, root: &ActionHash) -> bool {
        self.keys
            .get(key)
            .is_some_and(|ties| ties.current && own_ties(ties).contains(root))
    }

    /// The identity that `key` is today, by its own records alone, or why it is nobody's.
    pub(super) fn current_person(&self, key: &Signer) -> Result<ActionHash, Uncounted> {
        let own = self.keys.get(key).map(own_ties).unwrap_or_default();
        self.one_person(key, &own)
    }

    /// The group of the one person who holds the witness seat under `key`, or why nobody does. The
    /// person is found by what the key's own records say today; what it was tied to before is in
    /// the group, which shows two seats of one person.
    pub(super) fn seat_holder(&self, key: &Signer) -> Result<ActionHash, &'static str> {
        let root = self.current_person(key).map_err(Uncounted::as_str)?;
        if self.is_collective(&root) {
            Err("a collective holds it")
        } else if !self.acts_for(key, &root) {
            Err("its key is a former one")
        } else {
            Ok(self.group(&root))
        }
    }

    /// Every group of several identities, with what joined them.
    pub(super) fn joined(&self) -> Vec<Joined> {
        let mut groups: BTreeMap<&ActionHash, Joined> = BTreeMap::new();
        for (root, name) in &self.groups {
            let group = groups.entry(name).or_insert_with(|| Joined {
                identities: Vec::new(),
                keys: Vec::new(),
                same_as: false,
            });
            group.identities.push(root.clone());
            let others = self.roots.get(root).map(|held| &held.keys.same_as);
            group.same_as |= others.into_iter().flatten().any(|other| other != root);
        }
        for (key, roots) in &self.tied {
            let several = roots.first().filter(|_| roots.len() > 1);
            let name = several.and_then(|root| self.groups.get(root));
            if let Some(group) = name.and_then(|name| groups.get_mut(name)) {
                group.keys.push(key_name(key).into());
            }
        }
        groups
            .into_values()
            .filter(|group| group.identities.len() > 1)
            .collect()
    }

    /// The groups inside `group` when it holds a collective, through collectives inside it. Empty
    /// for a person.
    pub(super) fn members(&self, group: &ActionHash) -> BTreeSet<ActionHash> {
        let mut inside = reached(&self.inside, group);
        inside.remove(group);
        inside
    }

    /// Everyone excluded with the builder: their group, everyone inside it when the builder is a
    /// collective, whoever their group represents or is represented by under a standing grant, and
    /// every collective that holds them.
    pub(super) fn side_of(&self, builder: &ActionHash, grants: &[Grant]) -> BTreeSet<ActionHash> {
        let own = self.group(builder);
        let mut side = self.members(&own);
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
        let mut holders: BTreeMap<ActionHash, BTreeSet<ActionHash>> = BTreeMap::new();
        for (collective, members) in &self.inside {
            for member in members {
                let held_by = holders.entry(member.clone()).or_default();
                held_by.insert(collective.clone());
            }
        }
        side.extend(reached(&holders, &own));
        side
    }

    /// What nothing certifies about `group`, if anything: the complete key set of anyone in it or
    /// inside it, or the complete member list of a collective among them. Whoever is inside shares
    /// the group's side, so a key of theirs that nobody named would count as a stranger's.
    pub(super) fn uncertified(&self, group: &ActionHash) -> Option<String> {
        let inside = reached(&self.inside, group);
        [
            (&self.open_keys, "key set"),
            (&self.open_members, "member list"),
        ]
        .into_iter()
        .find_map(|(open, what)| {
            let root = inside.iter().find_map(|one| open.get(one))?;
            Some(format!("{root}: its complete {what} is not shown"))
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

fn within_limit(read: usize) -> Result<(), Short> {
    if read < MAX_IDENTITY_READS {
        Ok(())
    } else {
        Err(Short::new(
            "the identities",
            format!("more than {MAX_IDENTITY_READS} keys and identities hang together"),
        ))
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

/// Whether an answer about a key asserts anything a record has to show.
fn says_something(ties: &KeyTies) -> bool {
    ties.holder != KeyHolder::Member
        || ties.roster != RosterTie::Unnamed
        || !own_ties(ties).is_empty()
}

/// Positive evidence that the key is `root`'s own: it created that identity, or the person's roster
/// names it by a row both keys signed.
fn is_shown_to_be(ties: &KeyTies, root: &ActionHash) -> bool {
    ties.created.contains(root)
        || matches!(&ties.roster, RosterTie::Named { identity: Some(own) } if own == root)
}

/// Join identities that share a link into groups, and name each group by its lowest identity: the
/// first in the order of [`ActionHash`], which is the order of the printed text.
fn grouped(links: impl Iterator<Item = BTreeSet<ActionHash>>) -> BTreeMap<ActionHash, ActionHash> {
    let mut beside: BTreeMap<ActionHash, BTreeSet<ActionHash>> = BTreeMap::new();
    for link in links {
        let Some(first) = link.first().cloned() else {
            continue;
        };
        for root in link {
            let others = beside.entry(first.clone()).or_default();
            others.insert(root.clone());
            beside.entry(root).or_default().insert(first.clone());
        }
    }
    let mut named = BTreeMap::new();
    // The keys come in order, so the first of a group that is met is its lowest.
    for name in beside.keys() {
        if !named.contains_key(name) {
            let group = reached(&beside, name).into_iter();
            named.extend(group.map(|root| (root, name.clone())));
        }
    }
    named
}

/// `from`, and everything reached from it by following `steps`.
fn reached(
    steps: &BTreeMap<ActionHash, BTreeSet<ActionHash>>,
    from: &ActionHash,
) -> BTreeSet<ActionHash> {
    let mut seen = BTreeSet::from([from.clone()]);
    let mut next = vec![from];
    while let Some(one) = next.pop() {
        for step in steps.get(one).into_iter().flatten() {
            if seen.insert(step.clone()) {
                next.push(step);
            }
        }
    }
    seen
}
