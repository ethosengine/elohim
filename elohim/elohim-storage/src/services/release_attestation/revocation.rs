//! Which of an issuer's own attestations is its vote, after its withdrawals.
//!
//! It depends on `std` alone, so the decision can be tested without this crate.

/// How `revoke_attestation` titled a revocation while it stored no `revocation`
/// block: this, then the title of what it revoked.
const TITLE_PREFIX: &str = "Revocation: ";

/// How it began the description of such a revocation, before the reason.
const DESCRIPTION_PREFIX: &str = "Revoked: ";

/// What a revoking entry says it revokes. A revoking entry is never a vote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Revocation {
    /// It has a `revocation` block. The block names the revoked entry, unless it is
    /// malformed.
    Named(Option<String>),
    /// An older coordinator wrote it without the block. This is the title of what it
    /// revoked. It copied the evidence of what it revoked, and named nothing else.
    Titled(String),
}

impl Revocation {
    /// Reads one entry. `block` is its `revocation` block, reduced to what it names.
    /// `None` when the entry revokes nothing.
    ///
    /// `has_other_terms` says whether the metadata holds a term that the older
    /// coordinator never wrote on a revocation. Such an entry, or one with another
    /// description, is an ordinary one that only has the title.
    pub(crate) fn read(
        block: Option<Option<String>>,
        title: &str,
        description: &str,
        has_other_terms: bool,
    ) -> Option<Self> {
        if let Some(supersedes_cid) = block {
            return Some(Self::Named(supersedes_cid));
        }
        if has_other_terms || !description.starts_with(DESCRIPTION_PREFIX) {
            return None;
        }
        let revoked = title.strip_prefix(TITLE_PREFIX)?;
        Some(Self::Titled(revoked.to_string()))
    }
}

/// One attestation of an issuer. `E` is the evidence that an old revocation copied.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Own<'a, E> {
    pub(crate) cid: &'a str,
    /// The place on the issuer's chain.
    pub(crate) seq: u32,
    pub(crate) title: &'a str,
    pub(crate) evidence: &'a E,
    /// Whether the issuer deleted it.
    pub(crate) withdrawn: bool,
    pub(crate) revocation: Option<&'a Revocation>,
}

/// What the newest of an issuer's candidates is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Newest<'a> {
    /// It stands. This is its cid.
    Stands(&'a str),
    /// The issuer withdrew it. An earlier one never takes its place.
    Withdrawn,
    /// Which one is the newest, or whether it was withdrawn, cannot be told.
    Unresolved,
}

/// Decides over the attestations of one issuer. `is_candidate` picks those that can
/// speak for it. `None` when there are none.
///
/// A withdrawn revocation still revokes: the issuer has to report again.
pub(crate) fn newest<'a, E: PartialEq>(
    own: &[Own<'a, E>],
    is_candidate: impl Fn(&Own<'a, E>) -> bool,
) -> Option<Newest<'a>> {
    let candidates = || {
        own.iter()
            .filter(|entry| entry.revocation.is_none() && is_candidate(entry))
    };
    let newest = candidates().max_by_key(|entry| entry.seq)?;
    if candidates().any(|entry| entry.seq == newest.seq && entry.cid != newest.cid) {
        return Some(Newest::Unresolved);
    }
    if newest.withdrawn {
        return Some(Newest::Withdrawn);
    }
    let mut found = Newest::Stands(newest.cid);
    for revoking in own {
        let effect = match revoking.revocation {
            Some(Revocation::Named(Some(cid))) => named_effect(own, newest, revoking.seq, cid),
            Some(Revocation::Titled(title)) => titled_effect(own, newest, revoking, title),
            // It revokes nothing.
            Some(Revocation::Named(None)) | None => continue,
        };
        match effect {
            Newest::Withdrawn => return Some(Newest::Withdrawn),
            Newest::Unresolved => found = Newest::Unresolved,
            Newest::Stands(_) => {}
        }
    }
    Some(found)
}

/// What a revocation of `cid`, made at `seq`, does to `newest`.
fn named_effect<'a, E>(own: &[Own<'a, E>], newest: &Own<'a, E>, seq: u32, cid: &str) -> Newest<'a> {
    if cid == newest.cid {
        Newest::Withdrawn
    } else if seq >= newest.seq && own.iter().all(|entry| entry.cid != cid) {
        // What it revoked is not known here, and may be newer than `newest`. At one
        // place the order of the two cannot be told.
        Newest::Unresolved
    } else {
        Newest::Stands(newest.cid)
    }
}

/// What an old revocation of a report titled `title` does to `newest`. It may mean each
/// entry with that title and the evidence it copied that is not after it.
fn titled_effect<'a, E: PartialEq>(
    own: &[Own<'a, E>],
    newest: &Own<'a, E>,
    revoking: &Own<'a, E>,
    title: &str,
) -> Newest<'a> {
    let may_mean = |entry: &Own<'a, E>| {
        entry.revocation.is_none()
            && entry.seq <= revoking.seq
            && entry.title == title
            && entry.evidence == revoking.evidence
    };
    let meant = own.iter().filter(|entry| may_mean(entry)).count();
    if may_mean(newest) {
        if meant == 1 && newest.seq < revoking.seq {
            Newest::Withdrawn
        } else {
            Newest::Unresolved
        }
    } else if meant == 0 && revoking.seq >= newest.seq {
        // What it revoked is not known here, and may be newer than `newest`.
        Newest::Unresolved
    } else {
        Newest::Stands(newest.cid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: &str = "Release soak: release-abc on home-server";

    fn old() -> Revocation {
        Revocation::Titled(TITLE.to_string())
    }

    fn named(cid: &str) -> Revocation {
        Revocation::Named(Some(cid.to_string()))
    }

    /// A report, or a revocation, of the evidence `evidence`.
    fn own<'a>(
        cid: &'a str,
        seq: u32,
        evidence: &'a u8,
        revocation: Option<&'a Revocation>,
    ) -> Own<'a, u8> {
        Own {
            cid,
            seq,
            title: TITLE,
            evidence,
            withdrawn: false,
            revocation,
        }
    }

    /// The decision, which must not depend on the order of the rows.
    fn decide<'a>(rows: &[Own<'a, u8>]) -> Option<Newest<'a>> {
        let found = newest(rows, |_| true);
        let reversed: Vec<_> = rows.iter().rev().copied().collect();
        assert_eq!(newest(&reversed, |_| true), found, "{rows:?}");
        found
    }

    #[test]
    fn an_old_revocation_is_told_by_its_whole_shape() {
        let title = format!("Revocation: {TITLE}");
        let read = |title: &str, description: &str, other| {
            Revocation::read(None, title, description, other)
        };
        assert_eq!(read(&title, "Revoked: probe was wrong", false), Some(old()));
        assert_eq!(read(&title, "Revoked: ", false), Some(old()));
        assert_eq!(read(&title, "soak report", false), None);
        assert_eq!(read(&title, "Revoked: probe was wrong", true), None);
        for title in [TITLE, "Revocation", "", "On Revocation: x"] {
            assert_eq!(read(title, "Revoked: x", false), None, "{title:?}");
        }
    }

    #[test]
    fn a_revocation_block_decides_over_the_shape() {
        let read = |block| Revocation::read(Some(block), "Revocation: x", "Revoked: x", true);
        assert_eq!(read(Some("vote".to_string())), Some(named("vote")));
        // A malformed block still makes the entry a revocation, of nothing.
        assert_eq!(read(None), Some(Revocation::Named(None)));
        let nothing = Revocation::Named(None);
        let rows = [own("a", 3, &1, None), own("r", 5, &1, Some(&nothing))];
        assert_eq!(decide(&rows), Some(Newest::Stands("a")));
    }

    #[test]
    fn the_newest_entry_decides_and_an_older_one_never_comes_back() {
        assert_eq!(decide(&[]), None);
        let (a, b) = (own("a", 3, &1, None), own("b", 5, &2, None));
        assert_eq!(decide(&[a, b]), Some(Newest::Stands("b")));
        let deleted = Own {
            withdrawn: true,
            ..b
        };
        assert_eq!(decide(&[a, deleted]), Some(Newest::Withdrawn));
        let of_b = named("b");
        let revocation = own("r", 7, &0, Some(&of_b));
        assert_eq!(decide(&[a, b, revocation]), Some(Newest::Withdrawn));
        let again = own("c", 9, &1, None);
        assert_eq!(
            decide(&[a, b, revocation, again]),
            Some(Newest::Stands("c"))
        );
    }

    #[test]
    fn a_named_revocation_of_an_older_entry_changes_nothing() {
        let of_a = named("a");
        let rows = [
            own("a", 3, &1, None),
            own("b", 5, &2, None),
            own("r", 7, &0, Some(&of_a)),
        ];
        assert_eq!(decide(&rows), Some(Newest::Stands("b")));
    }

    #[test]
    fn a_revocation_of_something_unknown_and_maybe_newer_is_unresolved() {
        let (gone, old) = (named("gone"), old());
        for revocation in [&gone, &old] {
            let later = [own("a", 3, &1, None), own("r", 7, &9, Some(revocation))];
            assert_eq!(decide(&later), Some(Newest::Unresolved));
            let at_its_place = [own("a", 7, &1, None), own("r", 7, &9, Some(revocation))];
            assert_eq!(decide(&at_its_place), Some(Newest::Unresolved));
            let earlier = [own("a", 8, &1, None), own("r", 7, &9, Some(revocation))];
            assert_eq!(decide(&earlier), Some(Newest::Stands("a")));
        }
    }

    #[test]
    fn two_entries_at_one_place_are_unresolved() {
        let rows = [own("a", 3, &1, None), own("b", 3, &2, None)];
        assert_eq!(decide(&rows), Some(Newest::Unresolved));
        assert_eq!(decide(&[rows[0], rows[0]]), Some(Newest::Stands("a")));
    }

    #[test]
    fn an_old_revocation_withdraws_only_the_one_entry_it_can_mean() {
        let old = old();
        let revocation = own("r", 7, &1, Some(&old));
        let (a, b) = (own("a", 3, &1, None), own("b", 5, &2, None));
        assert_eq!(decide(&[a, revocation]), Some(Newest::Withdrawn));
        assert_eq!(decide(&[a, b, revocation]), Some(Newest::Stands("b")));
        let same = own("same", 5, &1, None);
        assert_eq!(decide(&[a, same, revocation]), Some(Newest::Unresolved));
        let at_its_place = own("at", 7, &1, None);
        assert_eq!(
            decide(&[at_its_place, revocation]),
            Some(Newest::Unresolved)
        );
        let later = own("later", 9, &1, None);
        assert_eq!(
            decide(&[a, revocation, later]),
            Some(Newest::Stands("later"))
        );
    }

    #[test]
    fn only_a_candidate_speaks() {
        let rows = [own("a", 3, &1, None), own("other", 5, &2, None)];
        let found = newest(&rows, |entry| entry.cid == "a");
        assert_eq!(found, Some(Newest::Stands("a")));
        assert_eq!(newest(&rows, |_| false), None);
    }
}
