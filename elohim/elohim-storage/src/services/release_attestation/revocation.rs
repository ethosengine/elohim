//! Which of an issuer's own attestations is its vote, after its withdrawals.
//!
//! It depends on `std` alone, so the decision can be tested without this crate.

/// How `revoke_attestation` titled a revocation while it stored no `revocation`
/// block: this, then the title of what it revoked.
const TITLE_PREFIX: &str = "Revocation: ";

/// How it began the description of such a revocation, before the reason.
const DESCRIPTION_PREFIX: &str = "Revoked: ";

/// What an entry that revokes, or may revoke, says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Revocation {
    /// It has a `revocation` block. The block names the revoked entry, unless it is
    /// malformed. Such an entry is never a vote.
    Named(Option<String>),
    /// It has no block and the shape that an older coordinator gave a revocation. An
    /// ordinary report can have that shape too, and nothing tells the two apart.
    Ambiguous,
}

impl Revocation {
    /// Reads one entry. `block` is its `revocation` block, reduced to what it names.
    /// `None` when the entry is an ordinary one.
    ///
    /// `has_other_terms` says whether the metadata holds a term that the older
    /// coordinator never wrote on a revocation. The title alone tells nothing.
    pub(crate) fn read(
        block: Option<Option<String>>,
        title: &str,
        description: &str,
        has_other_terms: bool,
    ) -> Option<Self> {
        if let Some(supersedes_cid) = block {
            return Some(Self::Named(supersedes_cid));
        }
        let has_old_shape = !has_other_terms
            && title.starts_with(TITLE_PREFIX)
            && description.starts_with(DESCRIPTION_PREFIX);
        has_old_shape.then_some(Self::Ambiguous)
    }
}

/// One attestation of an issuer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Own<'a> {
    pub(crate) cid: &'a str,
    /// The place on the issuer's chain.
    pub(crate) seq: u32,
    /// Whether the issuer deleted it.
    pub(crate) withdrawn: bool,
    /// Whether the issuer may have reported something later that was not read.
    pub(crate) newer_unread: bool,
    pub(crate) revocation: Option<&'a Revocation>,
}

/// What the newest of an issuer's candidates is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Newest<'a> {
    /// It stands. This is its cid.
    Stands(&'a str),
    /// The issuer withdrew it. An earlier one never takes its place.
    Withdrawn,
    /// Which one is the newest, or whether it was withdrawn, cannot be told. This says
    /// why.
    Pending(&'static str),
}

/// Decides over the attestations of one issuer. `is_candidate` picks those that can
/// speak for it. `None` when there are none.
///
/// A revocation applies to what the issuer made at or before it. What it made later,
/// the same entry included, is a new report. A withdrawn revocation still revokes.
pub(crate) fn newest<'a>(
    own: &[Own<'a>],
    is_candidate: impl Fn(&Own<'a>) -> bool,
) -> Option<Newest<'a>> {
    let candidates = || {
        own.iter().filter(|entry| match entry.revocation {
            None => is_candidate(entry),
            // It may be a report, so an earlier one never speaks in its place.
            Some(Revocation::Ambiguous) => true,
            Some(Revocation::Named(_)) => false,
        })
    };
    let newest = candidates().max_by_key(|entry| entry.seq)?;
    if candidates().any(|entry| entry.seq == newest.seq && entry.cid != newest.cid) {
        return Some(Newest::Pending("two entries are at one place on its chain"));
    }
    if newest.revocation.is_some() {
        return Some(Newest::Pending(
            "its newest entry may be a report or an old revocation",
        ));
    }
    if newest.newer_unread {
        return Some(Newest::Pending(
            "it may have a later attestation that was not read",
        ));
    }
    if newest.withdrawn {
        return Some(Newest::Withdrawn);
    }
    let mut found = Newest::Stands(newest.cid);
    for later in own.iter().filter(|entry| entry.seq >= newest.seq) {
        let Some(Revocation::Named(revoked)) = later.revocation else {
            continue;
        };
        match revoked.as_deref() {
            Some(cid) if cid == newest.cid => return Some(Newest::Withdrawn),
            Some(cid) if own.iter().any(|entry| entry.cid == cid) => {}
            _ => found = Newest::Pending("it later revoked something that is not known here"),
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(cid: &str) -> Revocation {
        Revocation::Named(Some(cid.to_string()))
    }

    fn own<'a>(cid: &'a str, seq: u32, revocation: Option<&'a Revocation>) -> Own<'a> {
        Own {
            cid,
            seq,
            withdrawn: false,
            newer_unread: false,
            revocation,
        }
    }

    /// The decision, which must not depend on the order of the rows.
    fn decide<'a>(rows: &[Own<'a>]) -> Option<Newest<'a>> {
        let found = newest(rows, |_| true);
        let reversed: Vec<_> = rows.iter().rev().copied().collect();
        assert_eq!(newest(&reversed, |_| true), found, "{rows:?}");
        found
    }

    fn is_pending(rows: &[Own<'_>]) -> bool {
        matches!(decide(rows), Some(Newest::Pending(_)))
    }

    #[test]
    fn an_old_revocation_is_told_by_its_whole_shape() {
        let read = |title: &str, description: &str, other| {
            Revocation::read(None, title, description, other)
        };
        let old = Some(Revocation::Ambiguous);
        assert_eq!(read("Revocation: x", "Revoked: wrong", false), old);
        assert_eq!(read("Revocation: x", "Revoked: ", false), old);
        assert_eq!(read("Revocation: x", "soak report", false), None);
        assert_eq!(read("Revocation: x", "Revoked: wrong", true), None);
        for title in ["x", "Revocation", "", "On Revocation: x"] {
            assert_eq!(read(title, "Revoked: x", false), None, "{title:?}");
        }
    }

    #[test]
    fn a_revocation_block_decides_over_the_shape() {
        let read = |block| Revocation::read(Some(block), "Revocation: x", "Revoked: x", false);
        assert_eq!(read(Some("vote".to_string())), Some(named("vote")));
        assert_eq!(read(None), Some(Revocation::Named(None)));
    }

    #[test]
    fn the_newest_entry_decides_and_an_older_one_never_comes_back() {
        assert_eq!(decide(&[]), None);
        let (a, b) = (own("a", 3, None), own("b", 5, None));
        assert_eq!(decide(&[a, b]), Some(Newest::Stands("b")));
        let deleted = Own {
            withdrawn: true,
            ..b
        };
        assert_eq!(decide(&[a, deleted]), Some(Newest::Withdrawn));
        let of_b = named("b");
        let revocation = own("r", 7, Some(&of_b));
        assert_eq!(decide(&[a, b, revocation]), Some(Newest::Withdrawn));
        let again = own("c", 9, None);
        assert_eq!(
            decide(&[a, b, revocation, again]),
            Some(Newest::Stands("c"))
        );
    }

    #[test]
    fn a_named_revocation_of_an_older_entry_changes_nothing() {
        let of_a = named("a");
        let rows = [
            own("a", 3, None),
            own("b", 5, None),
            own("r", 7, Some(&of_a)),
        ];
        assert_eq!(decide(&rows), Some(Newest::Stands("b")));
    }

    #[test]
    fn a_revocation_applies_to_what_was_made_at_or_before_it() {
        let of_a = named("a");
        let revocation = own("r", 7, Some(&of_a));
        for (seq, expected) in [
            (3, Newest::Withdrawn),
            (7, Newest::Withdrawn),
            (8, Newest::Stands("a")),
        ] {
            assert_eq!(decide(&[own("a", seq, None), revocation]), Some(expected));
        }
    }

    #[test]
    fn what_was_made_at_or_before_an_unclear_revocation_is_pending() {
        let (gone, nothing) = (named("gone"), Revocation::Named(None));
        for revocation in [&gone, &nothing, &Revocation::Ambiguous] {
            let revocation = own("r", 7, Some(revocation));
            assert!(is_pending(&[own("a", 3, None), revocation]));
            assert!(is_pending(&[own("a", 7, None), revocation]));
            let later = own("a", 8, None);
            assert_eq!(decide(&[later, revocation]), Some(Newest::Stands("a")));
        }
    }

    #[test]
    fn two_entries_at_one_place_are_pending() {
        let rows = [own("a", 3, None), own("b", 3, None)];
        assert!(is_pending(&rows));
        assert_eq!(decide(&[rows[0], rows[0]]), Some(Newest::Stands("a")));
    }

    #[test]
    fn something_later_unread_makes_the_newest_pending_and_not_an_older_one() {
        let doubted = |cid, seq| Own {
            newer_unread: true,
            ..own(cid, seq, None)
        };
        assert!(is_pending(&[doubted("a", 3)]));
        let withdrawn = Own {
            withdrawn: true,
            ..doubted("a", 3)
        };
        assert!(is_pending(&[withdrawn]));
        let rows = [doubted("a", 3), own("b", 5, None)];
        assert_eq!(decide(&rows), Some(Newest::Stands("b")));
    }

    #[test]
    fn only_a_candidate_speaks() {
        let rows = [own("a", 3, None), own("other", 5, None)];
        let found = newest(&rows, |entry| entry.cid == "a");
        assert_eq!(found, Some(Newest::Stands("a")));
        assert_eq!(newest(&rows, |_| false), None);
        // An entry that may be a report always does.
        let unclear = own("u", 7, Some(&Revocation::Ambiguous));
        let found = newest(&[rows[0], unclear], |entry| entry.cid == "a");
        assert!(matches!(found, Some(Newest::Pending(_))));
    }
}
