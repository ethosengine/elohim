//! Whether the agent an attestation names as its issuer reported it, and when.
//!
//! `Content.author_id` names the issuer. The issuer reports an entry with two acts of
//! its own: it creates the entry and then links it from the subject. This module
//! reads the report from those acts. It depends on `std` alone, so the decision can
//! be tested without a conductor or a WASM build.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    hash::{DefaultHasher, Hash, Hasher},
};

/// The most links one subject read follows.
///
/// Together with [`MAX_ENTRY_BYTES`] this bounds the whole answer, which has to
/// fit one websocket frame of the client (16 MiB by default).
///
/// Anyone can add keys that link to a subject. With `h` keys whose links are to be
/// read among `n` linking keys, the newest link of each of the `h` is read with a
/// chance of about `MAX_LINKS_READ / n` in one call, drawn again in the next (see
/// [`in_turns`]). So many keys can delay a count but not settle it. This is no full
/// bound: that takes a read that selects admitted issuers (station F6).
///
/// So another agent's links can take the room of an issuer's report. The entry is
/// then counted as unproven, and no older report of that issuer stands in for it
/// (see [`Unsettled`]).
pub(crate) const MAX_LINKS_READ: usize = 128;

/// The largest encoded attestation that is issued or reported. A soak report is
/// a few KiB; larger evidence belongs in a blob that the attestation names.
pub(crate) const MAX_ENTRY_BYTES: usize = 64 * 1024;

/// The most create actions by the named issuer that are checked on one entry, and
/// the most of the issuer's deletes that are checked for each.
///
/// An issuer normally creates an entry once: `issue_attestation` dates every entry, so
/// issuing or revoking again writes another entry and not another create of this one.
pub(crate) const MAX_CREATES_CHECKED: usize = 16;

/// One accepted action by the named issuer that wrote an entry, before any
/// signature is checked.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IssuerAction<K, A> {
    pub(crate) hash: K,
    /// The action's place on the issuer's chain.
    pub(crate) seq: u32,
    /// Whether the action updates an earlier entry instead of creating one.
    pub(crate) is_update: bool,
    pub(crate) action: A,
}

/// Picks the create actions to check: the issuer's newest `limit`, each with the
/// issuer's deletes that name it. `deletes` pairs each delete with the action it
/// names. Also returns the places of the creates that were left out.
///
/// An update is not a create and is never picked. A create that more than `limit`
/// deletes name is left out, so that it stays unproven. The work grows with the
/// number of actions plus deletes, not with their product.
pub(crate) fn newest_creates<K: Copy + Eq + Hash, A, D>(
    actions: impl IntoIterator<Item = IssuerAction<K, A>>,
    deletes: impl IntoIterator<Item = (K, D)>,
    limit: usize,
) -> (Vec<(A, Vec<D>)>, Vec<u32>) {
    let mut creates: Vec<_> = actions
        .into_iter()
        .filter(|action| !action.is_update)
        .collect();
    creates.sort_by_key(|create| Reverse(create.seq));
    let mut left_out: Vec<u32> = creates
        .iter()
        .skip(limit)
        .map(|create| create.seq)
        .collect();
    creates.truncate(limit);
    let mut deletes_of: HashMap<K, Vec<D>> = creates
        .iter()
        .map(|create| (create.hash, Vec::new()))
        .collect();
    for (hash, delete) in deletes {
        if let Some(naming) = deletes_of.get_mut(&hash) {
            naming.push(delete);
        }
    }
    let mut picked = Vec::with_capacity(creates.len());
    for create in creates {
        match deletes_of.remove(&create.hash) {
            Some(naming) if naming.len() <= limit => picked.push((create.action, naming)),
            _ => left_out.push(create.seq),
        }
    }
    (picked, left_out)
}

/// Whether `author` is the issuer an entry names. Both are the form `AgentPubKey`
/// displays.
///
/// `named` is text that any agent can write. It is compared and never parsed: the
/// key parser panics on an empty text and on one that starts with a multibyte
/// character.
pub(crate) fn is_named(named: Option<&str>, author: &str) -> bool {
    named.is_some_and(|named| !named.is_empty() && named == author)
}

/// What a check of the signature on an action found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignatureCheck {
    Valid,
    /// The agent the action names did not sign it, so it says nothing about that agent.
    Invalid,
    /// The check itself failed, so the action may be genuine.
    Unavailable,
}

impl SignatureCheck {
    /// Reads the answer of the host.
    pub(crate) fn of<E>(answer: &Result<bool, E>) -> Self {
        match answer {
            Ok(true) => Self::Valid,
            Ok(false) => Self::Invalid,
            Err(_) => Self::Unavailable,
        }
    }
}

/// What is known of one create action or one link by the issuer.
///
/// The order decides between two acts at one place: the less certain one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ActState {
    /// The issuer signed it, and no delete of it by the issuer is known.
    Stands,
    /// The issuer signed it and deleted it.
    Withdrawn,
    /// It was not checked, or the check of it or of its delete failed.
    Open,
}

/// One create action or one link by the issuer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Act {
    /// The action's place on the issuer's chain.
    pub(crate) seq: u32,
    pub(crate) state: ActState,
}

/// The state of an act, from the check of its own signature and of the deletes by the
/// same author that name it. `None` when that author did not sign it.
///
/// Another agent's delete must not be among `deletes`. They are checked until one is
/// valid.
pub(crate) fn act_state(
    signature: SignatureCheck,
    deletes: impl IntoIterator<Item = SignatureCheck>,
) -> Option<ActState> {
    match signature {
        SignatureCheck::Invalid => return None,
        SignatureCheck::Unavailable => return Some(ActState::Open),
        SignatureCheck::Valid => {}
    }
    let mut state = ActState::Stands;
    for delete in deletes {
        match delete {
            SignatureCheck::Valid => return Some(ActState::Withdrawn),
            SignatureCheck::Unavailable => state = ActState::Open,
            SignatureCheck::Invalid => {}
        }
    }
    Some(state)
}

/// What the issuer's own acts on one entry show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Report {
    /// The issuer created the entry and then linked it from the subject.
    Made {
        /// Where the creation is on the issuer's chain. It dates the report.
        seq: u32,
        /// Where the newest link is.
        linked_seq: u32,
        /// Whether the issuer deleted that creation or that link.
        withdrawn: bool,
    },
    /// No link by the issuer is known. It may never have reported the entry.
    NotLinked,
    /// The issuer linked the entry, and no creation of it before that link is known.
    NotCreated { linked_seq: u32 },
    /// The newest link, or the creation it follows, was not checked.
    Unchecked { linked_seq: u32 },
}

/// Reads the issuer's report of one entry from its create actions and its links.
///
/// The newest link decides, with the newest creation before it. So creating the
/// same entry again without linking it again does not re-date the report, and
/// withdrawing the newest report of an entry does not bring back an earlier one.
fn report(creates: &[Act], links: &[Act]) -> Report {
    let place = |act: &&Act| (act.seq, act.state);
    let Some(link) = links.iter().max_by_key(place) else {
        return Report::NotLinked;
    };
    let linked_seq = link.seq;
    let before_link = creates.iter().filter(|create| create.seq < linked_seq);
    let Some(create) = before_link.max_by_key(place) else {
        return Report::NotCreated { linked_seq };
    };
    match create.state.max(link.state) {
        ActState::Open => Report::Unchecked { linked_seq },
        state => Report::Made {
            seq: create.seq,
            linked_seq,
            withdrawn: state == ActState::Withdrawn,
        },
    }
}

/// The entries that leave open which report of an issuer is its newest.
#[derive(Debug)]
struct Unsettled<K> {
    by_issuer: HashMap<String, UnsettledOf<K>>,
}

#[derive(Debug)]
struct UnsettledOf<K> {
    /// The two newest links to entries that were not settled.
    open: Vec<(u32, K)>,
    /// From the creation to the newest link of each reported entry.
    reported: Vec<(u32, u32, K)>,
}

impl<K: PartialEq> Unsettled<K> {
    fn new() -> Self {
        Self {
            by_issuer: HashMap::new(),
        }
    }

    fn of(&mut self, issuer: String) -> &mut UnsettledOf<K> {
        self.by_issuer.entry(issuer).or_insert_with(|| UnsettledOf {
            open: Vec::new(),
            reported: Vec::new(),
        })
    }

    /// Notes that the newest link by `issuer` to `entry`, at `linked_seq`, leads to
    /// something not known here. Call it once for each entry.
    fn open(&mut self, issuer: String, linked_seq: u32, entry: K) {
        // One of the two is about another entry than the one asked for.
        let open = &mut self.of(issuer).open;
        open.push((linked_seq, entry));
        open.sort_by_key(|(seq, _)| Reverse(*seq));
        open.truncate(2);
    }

    /// Notes a report of `entry` that was created at `seq` and last linked at
    /// `linked_seq`.
    fn reported(&mut self, issuer: String, seq: u32, linked_seq: u32, entry: K) {
        let reported = &mut self.of(issuer).reported;
        reported.push((seq, linked_seq, entry));
    }

    /// Whether the issuer's report of `entry`, dated `seq`, may not be its newest.
    ///
    /// It may not be when the issuer has a later link to another entry that was not
    /// settled. It also may not be when it lies between the creation of another
    /// entry and a link to it: a second creation of that entry may be missing here.
    /// Another agent's links never count.
    fn may_replace(&self, issuer: &str, seq: u32, entry: &K) -> bool {
        self.by_issuer.get(issuer).is_some_and(|unsettled| {
            let mut open = unsettled.open.iter();
            let mut reported = unsettled.reported.iter();
            open.any(|(linked_seq, other)| other != entry && seq <= *linked_seq)
                || reported.any(|(created, linked_seq, other)| {
                    other != entry && *created < seq && seq < *linked_seq
                })
        })
    }
}

/// What the read of one linked entry found. `C` is the content of the entry.
#[derive(Debug)]
pub(crate) enum EntryRead<C> {
    /// An attestation about the subject.
    Attestation {
        /// The agent it names.
        issuer: String,
        /// The create actions by that agent.
        creates: Vec<Act>,
        content: C,
    },
    /// Not an attestation about the subject, or it names no issuer.
    Unrelated,
    /// Above [`MAX_ENTRY_BYTES`], so its content was not decoded.
    TooLarge,
    NotFound,
    /// The read failed, or a limit was reached first.
    Unread,
}

impl<C> EntryRead<C> {
    /// Reads the answer to a read. One that failed says nothing about the entry.
    pub(crate) fn of<E>(answer: Result<Self, E>) -> Self {
        answer.unwrap_or(Self::Unread)
    }

    /// What is known after a second read. One that failed takes nothing back.
    pub(crate) fn then(self, second: Self) -> Self {
        match second {
            Self::Unread => self,
            second => second,
        }
    }
}

/// The links from one subject, by the entry they lead to and the agent that made them.
#[derive(Debug)]
pub(crate) struct Linked<K> {
    entries: HashMap<K, HashMap<String, Vec<Act>>>,
}

/// An attestation that its named issuer reported.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reported<K, C> {
    pub(crate) entry: K,
    pub(crate) issuer: String,
    pub(crate) content: C,
    /// Where the creation is on the issuer's chain.
    pub(crate) seq: u32,
    pub(crate) withdrawn: bool,
    /// Whether the issuer may have reported something later that is not known here.
    pub(crate) newer_unread: bool,
}

/// What the links and the entries of one subject come to.
#[derive(Debug)]
pub(crate) struct Settled<K, C> {
    pub(crate) reported: Vec<Reported<K, C>>,
    /// The entries that were read and are not in `reported`, each with the reason.
    pub(crate) withheld: Vec<(K, String)>,
    /// How many linked entries are not proven, each counted once.
    pub(crate) unproven: usize,
}

impl<K: Clone + Eq + Hash> Linked<K> {
    pub(crate) fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Notes a link by `author`, at `seq` on its chain, that a limit left out.
    pub(crate) fn add_unchecked(&mut self, entry: K, author: String, seq: u32) {
        self.add(entry, author, seq, Some(ActState::Open));
    }

    /// Notes a link by `author`, at `seq` on its chain. `state` is `None` when that
    /// agent did not sign it: the entry is linked, and nothing is known of the agent.
    pub(crate) fn add(&mut self, entry: K, author: String, seq: u32, state: Option<ActState>) {
        let authors = self.entries.entry(entry).or_default();
        if let Some(state) = state {
            authors.entry(author).or_default().push(Act { seq, state });
        }
    }

    /// The report by `issuer` of `entry`, which it created with `creates`.
    fn report_by(&self, issuer: &str, creates: &[Act], entry: &K) -> Report {
        let authors = self.entries.get(entry);
        let links = authors.and_then(|authors| authors.get(issuer));
        report(creates, links.map(Vec::as_slice).unwrap_or_default())
    }

    /// Whether an action or an entry that is not held here yet could prove `entry`.
    pub(crate) fn may_be_known_later<C>(&self, entry: &K, read: &EntryRead<C>) -> bool {
        match read {
            EntryRead::NotFound => true,
            EntryRead::Attestation {
                issuer, creates, ..
            } => matches!(
                self.report_by(issuer, creates, entry),
                Report::NotCreated { .. }
            ),
            _ => false,
        }
    }

    /// Decides over every linked entry. `read` holds what was read, each entry once.
    ///
    /// Any other linked entry was not read. It may be a report by any agent that linked
    /// it, so it is unproven and puts the earlier reports of those agents in doubt. When
    /// the issuer of an entry is known, only that issuer's links to it count.
    pub(crate) fn settle<C>(mut self, read: Vec<(K, EntryRead<C>)>) -> Settled<K, C> {
        let mut reported = Vec::new();
        let mut withheld = Vec::new();
        let mut unsettled = Unsettled::new();
        let mut unproven = 0;
        for (entry, found) in read {
            let why = match found {
                EntryRead::Attestation {
                    issuer,
                    creates,
                    content,
                } => {
                    let found = self.report_by(&issuer, &creates, &entry);
                    self.entries.remove(&entry);
                    match found {
                        Report::Made {
                            seq,
                            linked_seq,
                            withdrawn,
                        } => {
                            unsettled.reported(issuer.clone(), seq, linked_seq, entry.clone());
                            reported.push(Reported {
                                entry,
                                issuer,
                                content,
                                seq,
                                withdrawn,
                                newer_unread: false,
                            });
                            continue;
                        }
                        Report::NotCreated { linked_seq } | Report::Unchecked { linked_seq } => {
                            unsettled.open(issuer, linked_seq, entry.clone());
                        }
                        Report::NotLinked => {}
                    }
                    unproven += 1;
                    format!("{found:?}")
                }
                EntryRead::Unrelated => {
                    self.entries.remove(&entry);
                    "no attestation about the subject".to_string()
                }
                EntryRead::TooLarge => "too large".to_string(),
                EntryRead::NotFound => "not found".to_string(),
                EntryRead::Unread => "not read".to_string(),
            };
            withheld.push((entry, why));
        }

        unproven += self.entries.len();
        for (entry, authors) in self.entries {
            for (author, links) in authors {
                if let Some(linked_seq) = links.iter().map(|link| link.seq).max() {
                    unsettled.open(author, linked_seq, entry.clone());
                }
            }
        }
        for row in &mut reported {
            row.newer_unread = unsettled.may_replace(&row.issuer, row.seq, &row.entry);
        }
        Settled {
            reported,
            withheld,
            unproven,
        }
    }
}

/// How long a read may take: at most `most_ms`, and no longer than what is left of
/// `budget_ms` after `elapsed_ms`. `None` when nothing is left.
pub(crate) fn time_left_ms(elapsed_ms: u32, budget_ms: u32, most_ms: u32) -> Option<u64> {
    let left = budget_ms.checked_sub(elapsed_ms).filter(|left| *left > 0)?;
    Some(u64::from(left.min(most_ms)))
}

/// Takes at most `limit` items, letting authors take turns: the newest item of
/// each author, then the next newest of each, and so on. Also returns the items
/// left out. An item is `(author, place on the author's chain, item)`.
///
/// Which author goes first depends on `salt` and on nothing an author controls: a
/// place on one chain says nothing about another chain. A caller that draws a new
/// salt for each read leaves out no author for good.
///
/// Of one author's own items it never takes an older one and leaves out a newer.
pub(crate) fn in_turns<T>(
    mut items: Vec<(String, u32, T)>,
    limit: usize,
    salt: &[u8],
) -> (Vec<T>, Vec<T>) {
    items.sort_by_key(|(_, seq, _)| Reverse(*seq));
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut turns: Vec<((usize, u64), T)> = items
        .into_iter()
        .map(|(author, _, item)| {
            let mut rank = DefaultHasher::new();
            (salt, &author).hash(&mut rank);
            let count = counts.entry(author).or_default();
            *count += 1;
            ((*count, rank.finish()), item)
        })
        .collect();
    turns.sort_by_key(|(turn, _)| *turn);
    let mut turns = turns.into_iter().map(|(_, item)| item);
    let taken = turns.by_ref().take(limit).collect();
    (taken, turns.collect())
}

/// Whether an entry is an attestation about `subject`, by its own content.
///
/// The entry decides its type and subject, not the link that led to it.
pub(crate) fn is_attestation_about(
    content_type: &str,
    entry_subject: Option<&str>,
    subject: &str,
) -> bool {
    content_type.starts_with("attestation:") && entry_subject == Some(subject)
}

/// One proven attestation linked from a governance action. `V` is what a reader lists.
#[derive(Debug, Clone)]
pub(crate) struct LinkedVote<V> {
    pub(crate) cid: String,
    /// The issuer and the attestation kind. One caster has one standing vote.
    pub(crate) caster: (String, String),
    /// The place on the issuer's chain.
    pub(crate) seq: u32,
    pub(crate) withdrawn: bool,
    pub(crate) newer_unread: bool,
    /// Set when it revokes an earlier attestation and is not itself a vote. It holds the
    /// cid of that attestation, unless the entry is malformed.
    pub(crate) revokes: Option<Option<String>>,
    pub(crate) vote: V,
}

/// The newest vote of each caster, when it stands. Also returns how many casters have a
/// newest vote that is in doubt.
///
/// This is the rule by which storage counts the reports on a release
/// (`release_attestation/revocation.rs`). An older vote never takes the place of a newest
/// one that was revoked, withdrawn or put in doubt. A revocation applies to what the same
/// issuer made at or before it.
pub(crate) fn standing_votes<V>(linked: impl IntoIterator<Item = LinkedVote<V>>) -> (Vec<V>, u32) {
    let mut by_caster: BTreeMap<(String, String), Vec<LinkedVote<V>>> = BTreeMap::new();
    for vote in linked {
        by_caster.entry(vote.caster.clone()).or_default().push(vote);
    }
    let mut standing = Vec::with_capacity(by_caster.len());
    let mut in_doubt = 0;
    for mut own in by_caster.into_values() {
        match newest_vote(&own) {
            Newest::Stands(index) => standing.push(own.swap_remove(index).vote),
            Newest::InDoubt => in_doubt += 1,
            Newest::Gone => {}
        }
    }
    (standing, in_doubt)
}

/// What the newest vote of one caster is worth.
#[derive(Debug, PartialEq, Eq)]
enum Newest {
    /// It stands. This is its index.
    Stands(usize),
    /// There is none, or its issuer revoked or withdrew it.
    Gone,
    InDoubt,
}

fn newest_vote<V>(own: &[LinkedVote<V>]) -> Newest {
    let votes = || {
        own.iter()
            .enumerate()
            .filter(|(_, vote)| vote.revokes.is_none())
    };
    let Some((index, newest)) = votes().max_by_key(|(_, vote)| vote.seq) else {
        return Newest::Gone;
    };
    let shares_place =
        |(_, vote): (usize, &LinkedVote<V>)| vote.seq == newest.seq && vote.cid != newest.cid;
    if newest.newer_unread || votes().any(shares_place) {
        return Newest::InDoubt;
    }
    if newest.withdrawn {
        return Newest::Gone;
    }
    let mut found = Newest::Stands(index);
    for later in own.iter().filter(|later| later.seq >= newest.seq) {
        match &later.revokes {
            None => {}
            Some(Some(cid)) if *cid == newest.cid => return Newest::Gone,
            Some(Some(cid)) if own.iter().any(|vote| vote.cid == *cid) => {}
            // It revokes something that is not known here, or does not say what.
            Some(_) => found = Newest::InDoubt,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use ActState::{Open, Stands, Withdrawn};
    use SignatureCheck::{Invalid, Unavailable, Valid};

    const ISSUER: &str = "uhCAkIssuer";
    const OTHER: &str = "uhCAkOther";

    fn vote(issuer: &str, cid: &str, seq: u32) -> LinkedVote<String> {
        LinkedVote {
            cid: cid.to_string(),
            caster: (issuer.to_string(), "attestation:vote".to_string()),
            seq,
            withdrawn: false,
            newer_unread: false,
            revokes: None,
            vote: cid.to_string(),
        }
    }

    fn revocation(issuer: &str, seq: u32, revokes: Option<&str>) -> LinkedVote<String> {
        LinkedVote {
            revokes: Some(revokes.map(str::to_string)),
            ..vote(issuer, &format!("revocation-{seq}"), seq)
        }
    }

    /// Asserts which votes stand and how many are in doubt, in either order of the rows.
    #[track_caller]
    fn assert_standing(rows: &[LinkedVote<String>], cids: &[&str], in_doubt: u32) {
        let rows = rows.iter().cloned();
        for (found, doubted) in [standing_votes(rows.clone()), standing_votes(rows.rev())] {
            assert_eq!(found, cids);
            assert_eq!(doubted, in_doubt);
        }
    }

    #[test]
    fn each_caster_has_its_newest_vote_only() {
        let other_kind = LinkedVote {
            caster: (OTHER.to_string(), "attestation:witness".to_string()),
            ..vote(OTHER, "w", 9)
        };
        let rows = [
            vote(ISSUER, "a", 3),
            vote(ISSUER, "b", 5),
            vote(OTHER, "c", 1),
            other_kind,
        ];
        assert_standing(&rows, &["b", "c", "w"], 0);
        assert_standing(&[], &[], 0);
    }

    #[test]
    fn a_vote_its_issuer_revoked_or_withdrew_does_not_stand() {
        let (older, newest) = (vote(ISSUER, "a", 3), vote(ISSUER, "b", 5));
        let revoked = [
            older.clone(),
            newest.clone(),
            revocation(ISSUER, 7, Some("b")),
            vote(OTHER, "c", 1),
        ];
        assert_standing(&revoked, &["c"], 0);
        let withdrawn = LinkedVote {
            withdrawn: true,
            ..newest.clone()
        };
        assert_standing(&[older.clone(), withdrawn], &[], 0);
        // A revocation of the older vote leaves the newest one, and so does an earlier one.
        let of_older = revocation(ISSUER, 7, Some("a"));
        assert_standing(&[older, newest.clone(), of_older], &["b"], 0);
        assert_standing(&[newest, revocation(ISSUER, 4, Some("b"))], &["b"], 0);
    }

    #[test]
    fn an_issuer_may_vote_again_after_a_revocation() {
        let rows = [
            vote(ISSUER, "a", 3),
            revocation(ISSUER, 5, Some("a")),
            vote(ISSUER, "b", 7),
        ];
        assert_standing(&rows, &["b"], 0);
    }

    #[test]
    fn a_revocation_by_another_issuer_changes_nothing() {
        let rows = [vote(ISSUER, "a", 3), revocation(OTHER, 5, Some("a"))];
        assert_standing(&rows, &["a"], 0);
    }

    #[test]
    fn a_vote_in_doubt_is_counted_apart_and_no_older_one_stands_for_it() {
        let older = vote(ISSUER, "a", 3);
        let newest = vote(ISSUER, "b", 5);
        let unread = LinkedVote {
            newer_unread: true,
            ..newest.clone()
        };
        let other = vote(OTHER, "c", 1);
        for doubted in [
            vec![older.clone(), unread, other.clone()],
            vec![
                older.clone(),
                newest.clone(),
                revocation(ISSUER, 7, None),
                other.clone(),
            ],
            vec![
                older.clone(),
                newest.clone(),
                revocation(ISSUER, 7, Some("gone")),
                other.clone(),
            ],
            vec![older, newest, vote(ISSUER, "d", 5), other],
        ] {
            assert_standing(&doubted, &["c"], 1);
        }
    }

    /// A create by the issuer, with its chain place as its hash.
    fn create(seq: u32) -> IssuerAction<u32, u32> {
        IssuerAction {
            hash: seq,
            seq,
            is_update: false,
            action: seq,
        }
    }

    fn acts<const N: usize>(acts: [(u32, ActState); N]) -> [Act; N] {
        acts.map(|(seq, state)| Act { seq, state })
    }

    /// The report when every signature is valid and `linked_seq` is the only link.
    fn report_of(
        actions: impl IntoIterator<Item = IssuerAction<u32, u32>>,
        deletes: impl IntoIterator<Item = u32>,
        linked_seq: u32,
    ) -> Report {
        let deletes = deletes.into_iter().map(|seq| (seq, Valid));
        let (picked, left_out) = newest_creates(actions, deletes, MAX_CREATES_CHECKED);
        let checked = picked
            .into_iter()
            .filter_map(|(seq, deletes)| act_state(Valid, deletes).map(|state| Act { seq, state }));
        let left_out = left_out.into_iter().map(|seq| Act { seq, state: Open });
        let creates: Vec<_> = checked.chain(left_out).collect();
        report(&creates, &acts([(linked_seq, Stands)]))
    }

    fn made(seq: u32, linked_seq: u32) -> Report {
        Report::Made {
            seq,
            linked_seq,
            withdrawn: false,
        }
    }

    fn withdrawn(seq: u32, linked_seq: u32) -> Report {
        Report::Made {
            seq,
            linked_seq,
            withdrawn: true,
        }
    }

    #[test]
    fn a_failed_check_is_not_an_invalid_signature() {
        assert_eq!(act_state(Valid, []), Some(Stands));
        assert_eq!(act_state(Invalid, []), None);
        assert_eq!(act_state(Unavailable, []), Some(Open));
        // It may be genuine and it may be deleted.
        assert_eq!(act_state(Unavailable, [Valid]), Some(Open));
    }

    #[test]
    fn only_a_valid_delete_withdraws_and_a_failed_check_leaves_it_open() {
        for (deletes, expected) in [
            (vec![Invalid], Stands),
            (vec![Unavailable], Open),
            (vec![Invalid, Unavailable], Open),
            (vec![Unavailable, Valid], Withdrawn),
            (vec![Valid, Unavailable], Withdrawn),
        ] {
            assert_eq!(
                act_state(Valid, deletes.clone()),
                Some(expected),
                "{deletes:?}"
            );
        }
    }

    #[test]
    fn deletes_are_checked_only_until_one_is_valid() {
        let mut checked = 0;
        let deletes = [Invalid, Valid, Valid]
            .into_iter()
            .inspect(|_| checked += 1);
        assert_eq!(act_state(Valid, deletes), Some(Withdrawn));
        assert_eq!(checked, 2);
        let never = std::iter::once_with(|| panic!("the action itself is not signed"));
        assert_eq!(act_state(Invalid, never), None);
    }

    #[test]
    fn a_creation_and_a_later_link_make_a_report() {
        let link = acts([(5, Stands)]);
        assert_eq!(report(&acts([(3, Stands)]), &link), made(3, 5));
        assert_eq!(report(&acts([(3, Stands)]), &[]), Report::NotLinked);
        assert_eq!(report(&[], &link), Report::NotCreated { linked_seq: 5 });
        let after = acts([(7, Stands)]);
        assert_eq!(report(&after, &link), Report::NotCreated { linked_seq: 5 });
    }

    #[test]
    fn creating_the_entry_again_without_a_link_does_not_re_date_the_report() {
        for again in [Stands, Withdrawn, Open] {
            for creates in [[(3, Stands), (12, again)], [(12, again), (3, Stands)]] {
                let links = acts([(5, Stands)]);
                assert_eq!(report(&acts(creates), &links), made(3, 5));
            }
        }
    }

    #[test]
    fn creating_and_linking_the_entry_again_re_dates_the_report() {
        let creates = acts([(3, Stands), (12, Stands)]);
        for links in [[(5, Stands), (14, Stands)], [(14, Stands), (5, Stands)]] {
            assert_eq!(report(&creates, &acts(links)), made(12, 14));
        }
    }

    #[test]
    fn withdrawing_the_newest_report_does_not_bring_back_an_earlier_one() {
        let creates = acts([(3, Stands), (12, Stands)]);
        let links = acts([(5, Stands), (14, Withdrawn)]);
        assert_eq!(report(&creates, &links), withdrawn(12, 14));
        let creates = acts([(3, Stands), (12, Withdrawn)]);
        let links = acts([(5, Stands), (14, Stands)]);
        assert_eq!(report(&creates, &links), withdrawn(12, 14));
        // Linking it again reports it again.
        let links = acts([(5, Withdrawn), (9, Stands)]);
        assert_eq!(report(&acts([(3, Stands)]), &links), made(3, 9));
    }

    #[test]
    fn an_act_that_was_not_checked_leaves_the_report_open() {
        let unchecked = Report::Unchecked { linked_seq: 5 };
        for (create, link) in [
            (Open, Stands),
            (Open, Withdrawn),
            (Stands, Open),
            (Withdrawn, Open),
        ] {
            let found = report(&acts([(3, create)]), &acts([(5, link)]));
            assert_eq!(found, unchecked, "{create:?} {link:?}");
        }
        // Only the newest link and its creation decide.
        let creates = acts([(3, Open), (12, Stands)]);
        let links = acts([(5, Open), (14, Stands)]);
        assert_eq!(report(&creates, &links), made(12, 14));
    }

    #[test]
    fn of_two_acts_at_one_place_the_less_certain_one_decides() {
        let unchecked = Report::Unchecked { linked_seq: 5 };
        for (one, other, expected) in [
            (Stands, Stands, made(3, 5)),
            (Stands, Withdrawn, withdrawn(3, 5)),
            (Stands, Open, unchecked),
            (Withdrawn, Open, unchecked),
        ] {
            for states in [[one, other], [other, one]] {
                let twice = |seq| acts(states.map(|state| (seq, state)));
                let once = |seq| acts([(seq, Stands)]);
                assert_eq!(report(&once(3), &twice(5)), expected, "{states:?}");
                assert_eq!(report(&twice(3), &once(5)), expected, "{states:?}");
            }
        }
    }

    #[test]
    fn an_update_is_never_picked_and_uses_up_no_place() {
        let update = |seq| IssuerAction {
            is_update: true,
            ..create(seq)
        };
        let updates = (100..200).map(update);
        assert_eq!(
            report_of(updates.clone(), [], 300),
            Report::NotCreated { linked_seq: 300 }
        );
        assert_eq!(report_of(updates.chain([create(7)]), [], 300), made(7, 300));
    }

    #[test]
    fn a_creation_beyond_the_limit_is_never_reported_as_checked() {
        // The newest 16 of 5000 are checked: 4984 and later.
        let creates = || (0..5000).map(create);
        assert_eq!(report_of(creates(), [], 4985), made(4984, 4985));
        assert_eq!(report_of(creates(), [4990], 4991), withdrawn(4990, 4991));
        assert_eq!(
            report_of(creates(), [], 4984),
            Report::Unchecked { linked_seq: 4984 }
        );
    }

    #[test]
    fn a_create_named_by_more_deletes_than_the_limit_is_left_out() {
        let within = std::iter::repeat_n(9, MAX_CREATES_CHECKED);
        assert_eq!(report_of([create(9)], within.clone(), 10), withdrawn(9, 10));
        let beyond = within.chain([9]);
        assert_eq!(
            report_of([create(9)], beyond, 10),
            Report::Unchecked { linked_seq: 10 }
        );
    }

    #[test]
    fn the_newest_creates_are_picked_with_the_deletes_that_name_them() {
        let (picked, left_out) = newest_creates(
            [2, 8, 5, 1].map(create),
            [(8, "a"), (1, "b"), (5, "c"), (8, "d"), (77, "e")],
            3,
        );
        assert_eq!(picked, [(8, vec!["a", "d"]), (5, vec!["c"]), (2, vec![])]);
        assert_eq!(left_out, [1]);
    }

    #[test]
    fn a_create_listed_twice_does_not_lose_its_delete() {
        assert_eq!(
            report_of([create(9), create(9)], [9], 10),
            Report::Unchecked { linked_seq: 10 }
        );
    }

    #[test]
    fn authors_take_turns_each_newest_first() {
        let mut items: Vec<_> = (100..1100)
            .map(|seq| (OTHER.to_string(), seq, (OTHER, seq)))
            .collect();
        items.push((ISSUER.to_string(), 4, (ISSUER, 4)));
        items.push((ISSUER.to_string(), 9, (ISSUER, 9)));
        for salt in 0..50_u8 {
            let (mut taken, left_out) = in_turns(items.clone(), 5, &[salt]);
            // The order between authors within one turn is drawn from the salt.
            taken[..2].sort_unstable();
            taken[2..4].sort_unstable();
            let mut turns = [[(OTHER, 1099), (ISSUER, 9)], [(OTHER, 1098), (ISSUER, 4)]];
            for turn in &mut turns {
                turn.sort_unstable();
            }
            assert_eq!(taken[..2], turns[0]);
            assert_eq!(taken[2..4], turns[1]);
            assert_eq!(taken[4..], [(OTHER, 1097)]);
            assert_eq!(left_out.len(), 997);
        }
    }

    /// This is about many reads. One read can leave out any author, and any author's
    /// older report: see the next test.
    #[test]
    fn many_keys_on_long_chains_leave_out_no_author_for_good() {
        let hostile = (0..128_u32).map(|n| (format!("hostile-{n}"), 5000 + n));
        let honest = (0..3_u32).map(|n| (format!("honest-{n}"), 4000));
        let items: Vec<_> = hostile
            .chain(honest)
            .map(|(author, seq)| (author.clone(), seq, author))
            .collect();
        let mut reached = std::collections::BTreeSet::new();
        for salt in 0..200_u32 {
            let (taken, _) = in_turns(items.clone(), MAX_LINKS_READ, &salt.to_le_bytes());
            assert_eq!(taken.len(), MAX_LINKS_READ);
            reached.extend(taken.into_iter().filter(|who| who.starts_with("honest")));
        }
        assert_eq!(reached.len(), 3, "{reached:?}");
    }

    #[test]
    fn a_report_that_another_agents_links_push_out_is_left_out_and_nothing_older_is_read() {
        // The issuer reported at place 0 and then linked 64 other entries.
        let own = (0..=64_u32).map(|n| (ISSUER.to_string(), n, (ISSUER, n)));
        let (_, left_out) = in_turns(own.clone().collect(), MAX_LINKS_READ, b"salt");
        assert!(left_out.is_empty(), "alone, everything is read");

        let others = (0..64_u32).map(|n| (OTHER.to_string(), n, (OTHER, n)));
        let items: Vec<_> = own.chain(others).collect();
        for salt in 0..50_u8 {
            let (_, left_out) = in_turns(items.clone(), MAX_LINKS_READ, &[salt]);
            assert_eq!(left_out, [(ISSUER, 0)]);
        }
    }

    #[test]
    fn each_author_is_read_newest_first_for_every_salt() {
        let items: Vec<_> = (0..60_u32)
            .map(|n| (format!("author-{}", n % 7), n, (n % 7, n)))
            .collect();
        for salt in 0..200_u8 {
            let (taken, left_out) = in_turns(items.clone(), 25, &[salt]);
            let mut last = HashMap::new();
            for (author, seq) in taken.into_iter().chain(left_out) {
                let newer = last.insert(author, seq);
                assert!(newer.is_none_or(|newer| newer > seq), "salt {salt}");
            }
        }
    }

    #[test]
    fn a_limit_leaves_out_an_authors_oldest_items() {
        for seqs in [[1, 2, 3, 4], [3, 1, 4, 2]] {
            let items = seqs.map(|seq| (ISSUER.to_string(), seq, seq)).to_vec();
            assert_eq!(
                in_turns(items.clone(), 2, b"salt"),
                (vec![4, 3], vec![2, 1])
            );
            assert_eq!(in_turns(items, 9, b"salt"), (vec![4, 3, 2, 1], vec![]));
        }
    }

    #[test]
    fn a_name_that_is_no_key_names_nobody() {
        for named in [
            None,
            Some(""),
            Some("é"),
            Some("u"),
            Some("uhCAkissuer"),
            Some(" uhCAkIssuer"),
            Some("AgentPubKey(uhCAkIssuer)"),
        ] {
            assert!(!is_named(named, ISSUER), "{named:?}");
        }
        assert!(!is_named(Some(""), ""));
        assert!(is_named(Some(ISSUER), ISSUER));
    }

    #[test]
    fn only_the_issuers_own_later_open_link_puts_its_report_in_doubt() {
        for (links, in_doubt) in [
            (vec![], false),
            (vec![(OTHER, 90, "b")], false),
            (vec![(ISSUER, 6, "b")], false),
            (vec![(ISSUER, 8, "b")], true),
            (
                vec![(ISSUER, 8, "b"), (ISSUER, 6, "c"), (OTHER, 90, "d")],
                true,
            ),
            // What is open about the entry itself says nothing of another report.
            (vec![(ISSUER, 90, "a")], false),
            (vec![(ISSUER, 6, "b"), (ISSUER, 90, "a")], false),
            (
                vec![(ISSUER, 90, "a"), (ISSUER, 80, "b"), (ISSUER, 4, "c")],
                true,
            ),
        ] {
            let mut unsettled = Unsettled::new();
            for (author, seq, entry) in links {
                unsettled.open(author.to_string(), seq, entry);
            }
            let found = unsettled.may_replace(ISSUER, 7, &"a");
            assert_eq!(found, in_doubt, "{unsettled:?}");
        }
    }

    #[test]
    fn a_report_inside_the_acts_of_another_one_is_in_doubt() {
        // Created at 3 and linked at 14: a creation at 12 may be missing here.
        let mut unsettled = Unsettled::new();
        unsettled.reported(ISSUER.to_string(), 3, 14, "a");
        unsettled.reported(ISSUER.to_string(), 8, 10, "b");
        assert!(unsettled.may_replace(ISSUER, 8, &"b"));
        assert!(!unsettled.may_replace(ISSUER, 3, &"a"));
        assert!(!unsettled.may_replace(OTHER, 8, &"b"));

        // Reports made one after the other leave no doubt.
        let mut unsettled = Unsettled::new();
        unsettled.reported(ISSUER.to_string(), 3, 5, "a");
        unsettled.reported(ISSUER.to_string(), 8, 10, "b");
        assert!(!unsettled.may_replace(ISSUER, 3, &"a"));
        assert!(!unsettled.may_replace(ISSUER, 8, &"b"));
    }

    /// Entry, place of the creation, withdrawn, newer unread.
    type Row = (&'static str, u32, bool, bool);

    /// Links as `(entry, author, place, state)`.
    fn linked<const N: usize>(
        links: [(&'static str, &str, u32, Option<ActState>); N],
    ) -> Linked<&'static str> {
        let mut linked = Linked::new();
        for (entry, author, seq, state) in links {
            linked.add(entry, author.to_string(), seq, state);
        }
        linked
    }

    /// An attestation that names `issuer`, which created it at `creates`.
    fn by<const N: usize>(issuer: &str, creates: [(u32, ActState); N]) -> EntryRead<()> {
        EntryRead::Attestation {
            issuer: issuer.to_string(),
            creates: acts(creates).to_vec(),
            content: (),
        }
    }

    /// The rows, oldest first, and how many entries are unproven.
    fn settled<const N: usize>(
        linked: Linked<&'static str>,
        read: [(&'static str, EntryRead<()>); N],
    ) -> (Vec<Row>, usize) {
        let settled = linked.settle(Vec::from(read));
        let mut rows: Vec<_> = settled
            .reported
            .iter()
            .map(|row| (row.entry, row.seq, row.withdrawn, row.newer_unread))
            .collect();
        rows.sort_by_key(|row| (row.1, row.0));
        (rows, settled.unproven)
    }

    #[test]
    fn the_answer_of_the_host_is_read_as_one_of_three_outcomes() {
        assert_eq!(SignatureCheck::of::<()>(&Ok(true)), Valid);
        assert_eq!(SignatureCheck::of::<()>(&Ok(false)), Invalid);
        assert_eq!(SignatureCheck::of(&Err("host")), Unavailable);
    }

    #[test]
    fn each_report_is_a_row_and_a_withdrawn_one_is_listed_too() {
        for (state, is_withdrawn) in [(Stands, false), (Withdrawn, true)] {
            let linked = linked([
                ("a", ISSUER, 5, Some(Stands)),
                ("b", ISSUER, 8, Some(state)),
            ]);
            let read = [
                ("a", by(ISSUER, [(3, Stands)])),
                ("b", by(ISSUER, [(6, Stands)])),
            ];
            let rows = vec![("a", 3, false, false), ("b", 6, is_withdrawn, false)];
            assert_eq!(settled(linked, read), (rows, 0));
        }
    }

    #[test]
    fn a_row_has_the_issuer_and_the_content_of_its_entry() {
        let read = EntryRead::Attestation {
            issuer: ISSUER.to_string(),
            creates: acts([(3, Stands)]).to_vec(),
            content: "text",
        };
        let settled = linked([("a", ISSUER, 5, Some(Stands))]).settle(vec![("a", read)]);
        let row = Reported {
            entry: "a",
            issuer: ISSUER.to_string(),
            content: "text",
            seq: 3,
            withdrawn: false,
            newer_unread: false,
        };
        assert_eq!(settled.reported, [row]);
        assert!(settled.withheld.is_empty());
    }

    #[test]
    fn a_later_link_that_was_not_checked_holds_back_the_earlier_report() {
        let linked = linked([
            ("a", ISSUER, 5, Some(Stands)),
            ("b", ISSUER, 8, act_state(Unavailable, [])),
        ]);
        let read = [
            ("a", by(ISSUER, [(3, Stands)])),
            ("b", by(ISSUER, [(6, Stands)])),
        ];
        assert_eq!(settled(linked, read), (vec![("a", 3, false, true)], 1));
    }

    /// "a" was made, revoked by "r" and made again. A count has to leave the second "a"
    /// alone when it reads "r", because an unread "r" puts it in no doubt.
    #[test]
    fn a_report_made_again_is_dated_after_its_revocation_read_or_not() {
        let made_again = || ("a", by(ISSUER, [(3, Stands), (12, Stands)]));
        let links = |of_revocation| {
            linked([
                ("a", ISSUER, 5, Some(Stands)),
                ("r", ISSUER, 8, Some(of_revocation)),
                ("a", ISSUER, 14, Some(Stands)),
            ])
        };
        let a = ("a", 12, false, false);
        let r = ("r", by(ISSUER, [(6, Stands)]));
        let read = settled(links(Stands), [made_again(), r]);
        assert_eq!(read, (vec![("r", 6, false, false), a], 0));
        for state in [Stands, Open] {
            let unread = settled(links(state), [made_again()]);
            assert_eq!(unread, (vec![a], 1), "{state:?}");
        }
    }

    #[test]
    fn a_link_that_its_author_did_not_sign_is_counted_and_holds_back_nobody() {
        let links = || {
            linked([
                ("a", ISSUER, 5, Some(Stands)),
                ("b", ISSUER, 8, act_state(Invalid, [])),
            ])
        };
        let a = || ("a", by(ISSUER, [(3, Stands)]));
        let expected = (vec![("a", 3, false, false)], 1);
        assert_eq!(settled(links(), [a()]), expected);
        let b = ("b", by(ISSUER, [(6, Stands)]));
        assert_eq!(settled(links(), [a(), b]), expected);
    }

    #[test]
    fn an_entry_that_was_not_read_holds_back_only_the_agents_that_linked_it() {
        for (link, read) in [
            (Open, None),
            (Stands, None),
            (Stands, Some(EntryRead::of(Err("host")))),
            (Stands, Some(EntryRead::NotFound)),
            (Stands, Some(EntryRead::TooLarge)),
        ] {
            let linked = linked([
                ("a", ISSUER, 5, Some(Stands)),
                ("b", OTHER, 5, Some(Stands)),
                ("c", ISSUER, 8, Some(link)),
            ]);
            let mut all = vec![
                ("a", by(ISSUER, [(3, Stands)])),
                ("b", by(OTHER, [(3, Stands)])),
            ];
            all.extend(read.map(|read| ("c", read)));
            let settled = linked.settle(all);
            let doubts: HashMap<_, _> = settled
                .reported
                .iter()
                .map(|row| (row.entry, row.newer_unread))
                .collect();
            assert_eq!(doubts, HashMap::from([("a", true), ("b", false)]));
            assert_eq!(settled.unproven, 1);
        }
    }

    #[test]
    fn the_newest_link_of_an_unread_entry_decides_what_it_holds_back() {
        let linked = linked([
            ("a", ISSUER, 7, Some(Stands)),
            ("b", ISSUER, 5, Some(Stands)),
            ("b", ISSUER, 9, Some(Stands)),
        ]);
        assert_eq!(
            settled(
                linked,
                [("a", by(ISSUER, [(6, Stands)])), ("b", EntryRead::NotFound)]
            ),
            (vec![("a", 6, false, true)], 1)
        );
    }

    #[test]
    fn a_second_read_that_fails_takes_nothing_back() {
        let first = EntryRead::<()>::NotFound;
        let failed = EntryRead::of(Err("host"));
        assert!(matches!(first.then(failed), EntryRead::NotFound));
        let second =
            EntryRead::<()>::NotFound.then(EntryRead::of(Ok::<_, ()>(EntryRead::Unrelated)));
        assert!(matches!(second, EntryRead::Unrelated));
    }

    #[test]
    fn one_entry_is_counted_once_however_often_it_is_linked() {
        for read in [None, Some(EntryRead::NotFound)] {
            let mut linked = linked([("other", OTHER, 900, Some(Stands))]);
            for seq in 0..200_u32 {
                // Some links were read and others were left out.
                let state = if seq.is_multiple_of(2) { Stands } else { Open };
                linked.add("missing", OTHER.to_string(), seq, Some(state));
            }
            let read = Vec::from_iter(read.map(|read| ("missing", read)));
            assert_eq!(linked.settle::<()>(read).unproven, 2);
        }
    }

    #[test]
    fn an_entry_that_is_no_attestation_is_not_counted_and_holds_back_nobody() {
        let linked = linked([
            ("a", ISSUER, 5, Some(Stands)),
            ("b", ISSUER, 8, Some(Stands)),
        ]);
        let read = vec![
            ("a", by(ISSUER, [(3, Stands)])),
            ("b", EntryRead::Unrelated),
        ];
        let settled = linked.settle(read);
        assert!(!settled.reported[0].newer_unread);
        assert_eq!(settled.unproven, 0);
        assert_eq!(settled.withheld.len(), 1);
    }

    #[test]
    fn an_entry_that_only_another_agent_links_holds_back_nobody() {
        // The issuer created "b" or it did not, and never linked it.
        for creates in [vec![], vec![(6, Stands)]] {
            let linked = linked([
                ("a", ISSUER, 5, Some(Stands)),
                ("b", OTHER, 90, Some(Stands)),
                ("c", OTHER, 8, Some(Stands)),
            ]);
            let b = EntryRead::Attestation {
                issuer: ISSUER.to_string(),
                creates: creates
                    .into_iter()
                    .map(|(seq, state)| Act { seq, state })
                    .collect(),
                content: (),
            };
            let read = [
                ("a", by(ISSUER, [(3, Stands)])),
                ("b", b),
                ("c", by(OTHER, [(6, Stands)])),
            ];
            let rows = vec![("a", 3, false, false), ("c", 6, false, false)];
            assert_eq!(settled(linked, read), (rows, 1));
        }
    }

    #[test]
    fn a_link_whose_creation_is_missing_holds_back_the_report_before_it() {
        // "a" was linked again at 9, so a creation of it after "b" may be missing.
        let linked = linked([
            ("a", ISSUER, 5, Some(Stands)),
            ("b", ISSUER, 8, Some(Stands)),
            ("a", ISSUER, 9, Some(Stands)),
        ]);
        let read = [
            ("a", by(ISSUER, [(3, Stands)])),
            ("b", by(ISSUER, [(6, Stands)])),
        ];
        let rows = vec![("a", 3, false, false), ("b", 6, false, true)];
        assert_eq!(settled(linked, read), (rows, 0));
    }

    #[test]
    fn a_link_that_was_left_out_is_counted_and_holds_back_the_reports_before_it() {
        // The issuer created "new", linked "old", 63 times "between" and then "new".
        // Another agent's links take half of the room.
        let mut links = vec![("old", ISSUER, 1), ("new", ISSUER, 65)];
        links.extend((2..65).map(|seq| ("between", ISSUER, seq)));
        links.extend((0..64).map(|seq| ("junk", OTHER, seq)));
        let links = links.into_iter();
        let links = links.map(|link| (link.1.to_string(), link.2, link));
        let (taken, left_out) = in_turns(links.collect(), MAX_LINKS_READ, b"salt");
        assert_eq!(left_out, [("old", ISSUER, 1)]);

        let mut linked = Linked::new();
        for (entry, author, seq) in taken {
            linked.add(entry, author.to_string(), seq, Some(Stands));
        }
        for (entry, author, seq) in left_out {
            linked.add_unchecked(entry, author.to_string(), seq);
        }
        let read = [
            ("new", by(ISSUER, [(0, Stands)])),
            ("between", EntryRead::Unrelated),
            ("junk", EntryRead::NotFound),
        ];
        assert_eq!(settled(linked, read), (vec![("new", 0, false, true)], 2));
    }

    #[test]
    fn only_what_may_still_arrive_is_worth_a_second_read() {
        let linked = linked([
            ("a", ISSUER, 5, Some(Stands)),
            ("b", OTHER, 5, Some(Stands)),
        ]);
        let later = |entry, read: &EntryRead<()>| linked.may_be_known_later(&entry, read);
        assert!(later("a", &EntryRead::NotFound));
        assert!(later("a", &by(ISSUER, [])));
        assert!(later("a", &by(ISSUER, [(7, Stands)])));
        assert!(!later("a", &by(ISSUER, [(3, Stands)])));
        assert!(!later("a", &by(ISSUER, [(3, Open)])));
        assert!(!later("b", &by(ISSUER, [])), "its issuer did not link it");
        for read in [EntryRead::Unrelated, EntryRead::TooLarge, EntryRead::Unread] {
            assert!(!later("a", &read), "{read:?}");
        }
    }

    #[test]
    fn time_left_ms_is_at_most_what_is_left() {
        assert_eq!(time_left_ms(0, 10_000, 2_000), Some(2_000));
        assert_eq!(time_left_ms(9_500, 10_000, 2_000), Some(500));
        assert_eq!(time_left_ms(10_000, 10_000, 2_000), None);
        assert_eq!(time_left_ms(u32::MAX, 10_000, 2_000), None);
    }

    /// An estimate: the texts of a row all come from its entry, and its hash, numbers
    /// and field names are taken to need less than 1 KiB.
    #[test]
    fn the_largest_answer_is_estimated_to_fit_one_websocket_frame() {
        let largest = MAX_LINKS_READ * (MAX_ENTRY_BYTES + 1024);
        assert!(largest < 12 * 1024 * 1024, "{largest} bytes");
    }

    #[test]
    fn only_an_attestation_naming_the_subject_is_about_it() {
        let kind = "attestation:device-health";
        assert!(is_attestation_about(kind, Some("release"), "release"));
        assert!(!is_attestation_about("concept", Some("release"), "release"));
        assert!(!is_attestation_about(kind, Some("other"), "release"));
        assert!(!is_attestation_about(kind, None, "release"));
    }
}
