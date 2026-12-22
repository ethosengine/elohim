//! Whether the agent an attestation names as its issuer signed it.
//!
//! `Content.author_id` names the issuer, and the author of a create action signed
//! it. An attestation counts when the two are the same agent. This module makes
//! that comparison. It depends on `std` alone, so the decision can be tested
//! without a conductor or a WASM build.

use std::{
    cmp::Reverse,
    collections::HashMap,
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
/// names. Also returns how many creates were left out.
///
/// An update is not a create and is never picked. A create that more than `limit`
/// deletes name is left out, so that it stays unproven. The work grows with the
/// number of actions plus deletes, not with their product.
pub(crate) fn newest_creates<K: Copy + Eq + Hash, A, D>(
    actions: impl IntoIterator<Item = IssuerAction<K, A>>,
    deletes: impl IntoIterator<Item = (K, D)>,
    limit: usize,
) -> (Vec<(A, Vec<D>)>, usize) {
    let mut creates: Vec<_> = actions
        .into_iter()
        .filter(|action| !action.is_update)
        .collect();
    let known = creates.len();
    creates.sort_by_key(|create| Reverse(create.seq));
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
    let picked: Vec<_> = creates
        .into_iter()
        .filter_map(|create| {
            let naming = deletes_of.remove(&create.hash)?;
            (naming.len() <= limit).then_some((create.action, naming))
        })
        .collect();
    let left_out = known - picked.len();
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

/// One create action that wrote an entry, reduced to what the decision reads.
/// The caller has checked the signature of the action and of each delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreatingAction {
    /// The key that signed the action, in the encoding `AgentPubKey` displays.
    pub(crate) author: String,
    /// The action's place on its author's chain.
    pub(crate) seq: u32,
    /// The author of each delete that names this action.
    pub(crate) deleted_by: Vec<String>,
}

/// What the known creating actions show about a named issuer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IssuerStanding {
    /// The named issuer created the entry and has not deleted that action.
    Proven {
        /// Where the newest such action is on the issuer's chain.
        seq: u32,
    },
    /// The entry names no issuer.
    Unnamed,
    /// No create action known here is by the named issuer. One may still reach
    /// this conductor.
    NotAnAuthor,
    /// The named issuer created the entry and deleted every such action.
    Withdrawn,
    /// No create action that was checked stands, and others were left out.
    PartlyChecked,
}

/// Reads the standing of `named`, the entry's `author_id`, from the checked
/// create actions that wrote the entry. `left_out` counts the issuer's create
/// actions that were not checked.
///
/// Several agents may create the same entry. Only a create action by the named
/// issuer counts; one by another agent changes nothing. An action that was left
/// out never proves the issuer: it only keeps the answer open when none stands.
///
/// Keys are compared exactly. A key has one displayed form, so any other
/// spelling is a different claim and stays unproven. An entry that names a key
/// its issuer no longer signs with stays unproven too.
pub(crate) fn issuer_standing(
    named: Option<&str>,
    creators: &[CreatingAction],
    left_out: usize,
) -> IssuerStanding {
    let Some(named) = named.filter(|named| !named.is_empty()) else {
        return IssuerStanding::Unnamed;
    };
    let mut standing = IssuerStanding::NotAnAuthor;
    let mut newest = None;
    for creator in creators {
        if !is_named(Some(named), &creator.author) {
            continue;
        }
        if withdrawn_by_author(&creator.author, &creator.deleted_by) {
            standing = IssuerStanding::Withdrawn;
        } else {
            newest = newest.max(Some(creator.seq));
        }
    }
    match newest {
        Some(seq) => IssuerStanding::Proven { seq },
        None if left_out > 0 => IssuerStanding::PartlyChecked,
        None => standing,
    }
}

/// Whether the agent that wrote an action is among those that deleted it.
///
/// Only the author's own delete withdraws an action.
pub(crate) fn withdrawn_by_author(author: &str, deleted_by: &[String]) -> bool {
    deleted_by.iter().any(|deleter| deleter == author)
}

/// What one agent's links from a subject to one entry show, the weakest first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LinkState {
    /// No link by the agent is known here. One may still arrive.
    #[default]
    Unknown,
    /// The agent deleted its link.
    Withdrawn,
    /// The agent has a link that was not checked.
    Unread,
    /// The agent signed a link and has not deleted it.
    Stands,
}

impl LinkState {
    /// Whether an entry the agent created, with its own link in this state, puts
    /// the agent's earlier attestations in doubt.
    ///
    /// Only a link of its own that was not checked does. With no link known, the
    /// agent may never have reported the entry, and another agent chose to link it.
    pub(crate) fn holds_back_earlier(self) -> bool {
        self == Self::Unread
    }
}

/// The strongest state among the links that share a key. An agent that linked an
/// entry twice and deleted one link still links it.
pub(crate) fn strongest_states<K: Eq + Hash>(
    links: impl IntoIterator<Item = (K, LinkState)>,
) -> HashMap<K, LinkState> {
    let mut strongest: HashMap<K, LinkState> = HashMap::new();
    for (key, state) in links {
        let known = strongest.entry(key).or_default();
        *known = state.max(*known);
    }
    strongest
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

/// Each author's newest place among `(author, place on the author's chain)`.
pub(crate) fn newest_of_each(
    links: impl IntoIterator<Item = (String, u32)>,
) -> HashMap<String, u32> {
    let mut newest: HashMap<String, u32> = HashMap::new();
    for (author, seq) in links {
        let place = newest.entry(author).or_default();
        *place = seq.max(*place);
    }
    newest
}

/// Whether `issuer` itself linked something after `issued_seq` that was not read.
///
/// `unread` holds, for each author, the newest place of what its own unread links
/// lead to: the create action when the entry was read, and otherwise the link. A
/// link by another agent never counts, whatever it leads to.
pub(crate) fn has_newer_unread(
    unread: &HashMap<String, u32>,
    issuer: &str,
    issued_seq: u32,
) -> bool {
    unread.get(issuer).is_some_and(|seq| *seq > issued_seq)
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

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "uhCAkIssuer";
    const OTHER: &str = "uhCAkOther";

    fn by(author: &str) -> CreatingAction {
        CreatingAction {
            author: author.to_string(),
            seq: 7,
            deleted_by: Vec::new(),
        }
    }

    fn deleted(author: &str, deleter: &str) -> CreatingAction {
        CreatingAction {
            deleted_by: vec![deleter.to_string()],
            ..by(author)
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

    /// The issuer's standing when every signature is valid.
    fn standing_of(
        actions: impl IntoIterator<Item = IssuerAction<u32, u32>>,
        deletes: impl IntoIterator<Item = u32>,
    ) -> IssuerStanding {
        let deletes = deletes.into_iter().map(|seq| (seq, ISSUER.to_string()));
        let (picked, left_out) = newest_creates(actions, deletes, MAX_CREATES_CHECKED);
        let creators: Vec<_> = picked
            .into_iter()
            .map(|(seq, deleted_by)| CreatingAction {
                author: ISSUER.to_string(),
                seq,
                deleted_by,
            })
            .collect();
        issuer_standing(Some(ISSUER), &creators, left_out)
    }

    #[test]
    fn an_issuer_who_created_the_entry_is_proven() {
        assert_eq!(
            issuer_standing(Some(ISSUER), &[by(ISSUER)], 0),
            IssuerStanding::Proven { seq: 7 }
        );
    }

    #[test]
    fn an_issuer_who_did_not_create_the_entry_is_not_proven() {
        assert_eq!(
            issuer_standing(Some(ISSUER), &[by(OTHER)], 0),
            IssuerStanding::NotAnAuthor
        );
    }

    #[test]
    fn an_entry_created_again_by_another_agent_still_counts_for_its_issuer() {
        for creators in [[by(OTHER), by(ISSUER)], [by(ISSUER), by(OTHER)]] {
            assert_eq!(
                issuer_standing(Some(ISSUER), &creators, 0),
                IssuerStanding::Proven { seq: 7 }
            );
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
            standing_of(updates.clone(), []),
            IssuerStanding::NotAnAuthor
        );
        assert_eq!(
            standing_of(updates.chain([create(7)]), []),
            IssuerStanding::Proven { seq: 7 }
        );
    }

    #[test]
    fn a_standing_create_among_the_newest_proves_the_issuer() {
        // 5000 creates; all but the tenth newest are deleted.
        let deletes = (0..5000).filter(|seq| *seq != 4990);
        assert_eq!(
            standing_of((0..5000).map(create), deletes),
            IssuerStanding::Proven { seq: 4990 }
        );
    }

    #[test]
    fn an_entry_whose_newest_creates_are_deleted_stays_open() {
        // Neither a deleted create nor a standing one beyond the limit is
        // reported as checked.
        for standing in [None, Some(3), Some(4983)] {
            let deletes = (0..5000).filter(|seq| Some(*seq) != standing);
            assert_eq!(
                standing_of((0..5000).map(create), deletes),
                IssuerStanding::PartlyChecked
            );
        }
        // One place newer is within the limit.
        let deletes = (0..5000).filter(|seq| *seq != 4984);
        assert_eq!(
            standing_of((0..5000).map(create), deletes),
            IssuerStanding::Proven { seq: 4984 }
        );
    }

    #[test]
    fn an_issuer_that_deleted_every_create_within_the_limit_withdrew() {
        assert_eq!(
            standing_of([9, 4, 6].map(create), [4, 9, 6]),
            IssuerStanding::Withdrawn
        );
    }

    #[test]
    fn a_create_named_by_more_deletes_than_the_limit_is_left_out() {
        let within = std::iter::repeat_n(9, MAX_CREATES_CHECKED);
        assert_eq!(
            standing_of([create(9)], within.clone()),
            IssuerStanding::Withdrawn
        );
        let beyond = within.chain([9]);
        let (picked, left_out) = newest_creates(
            [create(9)],
            beyond.map(|seq| (seq, ())),
            MAX_CREATES_CHECKED,
        );
        assert_eq!((picked.len(), left_out), (0, 1));
    }

    #[test]
    fn the_newest_creates_are_picked_with_the_deletes_that_name_them() {
        let (picked, left_out) = newest_creates(
            [2, 8, 5, 1].map(create),
            [(8, "a"), (1, "b"), (5, "c"), (8, "d"), (77, "e")],
            3,
        );
        assert_eq!(picked, [(8, vec!["a", "d"]), (5, vec!["c"]), (2, vec![])]);
        assert_eq!(left_out, 1);
    }

    #[test]
    fn a_create_listed_twice_does_not_lose_its_delete() {
        assert_eq!(
            standing_of([create(9), create(9)], [9]),
            IssuerStanding::PartlyChecked
        );
    }

    #[test]
    fn no_known_creating_action_proves_nothing() {
        assert_eq!(
            issuer_standing(Some(ISSUER), &[], 0),
            IssuerStanding::NotAnAuthor
        );
    }

    #[test]
    fn a_missing_or_empty_issuer_is_unnamed() {
        for named in [None, Some("")] {
            assert_eq!(
                issuer_standing(named, &[by(ISSUER), by("")], 0),
                IssuerStanding::Unnamed
            );
        }
    }

    #[test]
    fn a_delete_by_another_agent_does_not_withdraw_the_issuer() {
        assert_eq!(
            issuer_standing(Some(ISSUER), &[deleted(ISSUER, OTHER)], 0),
            IssuerStanding::Proven { seq: 7 }
        );
    }

    #[test]
    fn the_issuers_own_delete_withdraws_it() {
        let mut creator = deleted(ISSUER, OTHER);
        creator.deleted_by.push(ISSUER.to_string());
        assert_eq!(
            issuer_standing(Some(ISSUER), &[creator, by(OTHER)], 0),
            IssuerStanding::Withdrawn
        );
    }

    #[test]
    fn the_newest_standing_action_dates_the_issuer() {
        let at = |seq| CreatingAction { seq, ..by(ISSUER) };
        let later_but_deleted = CreatingAction {
            seq: 30,
            ..deleted(ISSUER, ISSUER)
        };
        let later_by_another = CreatingAction {
            seq: 40,
            ..by(OTHER)
        };
        assert_eq!(
            issuer_standing(
                Some(ISSUER),
                &[at(9), at(20), later_but_deleted, later_by_another],
                0
            ),
            IssuerStanding::Proven { seq: 20 }
        );
    }

    #[test]
    fn another_spelling_of_a_key_is_not_that_key() {
        for named in ["uhCAkissuer", " uhCAkIssuer", "AgentPubKey(uhCAkIssuer)"] {
            assert_eq!(
                issuer_standing(Some(named), &[by(ISSUER)], 0),
                IssuerStanding::NotAnAuthor
            );
        }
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
    fn a_standing_link_outranks_what_the_same_agents_other_links_show() {
        use LinkState::{Stands, Unknown, Unread, Withdrawn};
        for (links, expected) in [
            (vec![], Unknown),
            (vec![Withdrawn], Withdrawn),
            (vec![Withdrawn, Stands], Stands),
            (vec![Stands, Withdrawn], Stands),
            // The unread link may stand.
            (vec![Withdrawn, Unread], Unread),
            (vec![Unread, Stands], Stands),
        ] {
            // Another agent's link to the same entry changes nothing.
            let links = links.into_iter().map(|state| ((ISSUER, "entry"), state));
            let states = strongest_states(links.chain([((OTHER, "entry"), Stands)]));
            let found = states.get(&(ISSUER, "entry")).copied();
            assert_eq!(found.unwrap_or_default(), expected);
        }
    }

    #[test]
    fn a_name_that_is_no_key_names_nobody() {
        for named in [None, Some(""), Some("é"), Some("u"), Some("uhCAkissuer")] {
            assert!(!is_named(named, ISSUER), "{named:?}");
        }
        assert!(!is_named(Some(""), ""));
        assert!(is_named(Some(ISSUER), ISSUER));
    }

    #[test]
    fn only_the_issuers_own_later_link_puts_its_attestation_in_doubt() {
        let link = |author: &str, seq| (author.to_string(), seq);
        for (links, in_doubt) in [
            (vec![], false),
            (vec![link(OTHER, 90)], false),
            (vec![link(ISSUER, 6)], false),
            (vec![link(ISSUER, 8)], true),
            (
                vec![link(ISSUER, 8), link(ISSUER, 6), link(OTHER, 90)],
                true,
            ),
        ] {
            let unread = newest_of_each(links);
            assert_eq!(has_newer_unread(&unread, ISSUER, 7), in_doubt, "{unread:?}");
        }
    }

    #[test]
    fn a_later_entry_only_another_agent_links_holds_back_no_attestation() {
        use LinkState::{Stands, Unread, Withdrawn};
        for (own_link, held_back) in [
            (None, false),
            (Some(Withdrawn), false),
            (Some(Unread), true),
            (Some(Stands), false),
        ] {
            // The issuer created the entry at place 8, and another agent links it.
            let own_link = own_link.map(|state| (ISSUER, state));
            let states = strongest_states(own_link.into_iter().chain([(OTHER, Stands)]));
            let state = states.get(ISSUER).copied().unwrap_or_default();
            let later = state.holds_back_earlier().then(|| (ISSUER.to_string(), 8));
            let unread = newest_of_each(later);
            assert_eq!(has_newer_unread(&unread, ISSUER, 7), held_back, "{state:?}");
        }
    }

    #[test]
    fn the_largest_answer_fits_one_websocket_frame() {
        // Each row also carries its hash and field names, well under 1 KiB.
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
