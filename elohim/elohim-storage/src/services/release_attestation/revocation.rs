//! Which of an issuer's own attestations its revocations cancel.
//!
//! It depends on `std` alone, so the decision can be tested without this crate.

/// How `revoke_attestation` titled a revocation while it stored no `revocation`
/// block: this, then the title of what it revoked.
const TITLE_PREFIX: &str = "Revocation: ";

/// What a revoking entry says it revokes. A revoking entry is never a vote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Revocation {
    /// It has a `revocation` block. The block names the revoked entry, unless it is
    /// malformed.
    Named(Option<String>),
    /// An older coordinator wrote it without the block. It is otherwise a copy of
    /// what it revoked, evidence included, and only the title tells the two apart.
    /// This is the title of what it revoked.
    Titled(String),
}

impl Revocation {
    /// Reads one entry. `block` is its `revocation` block, reduced to what it names.
    /// `None` when the entry revokes nothing.
    pub(crate) fn read(block: Option<Option<String>>, title: &str) -> Option<Self> {
        match block {
            Some(supersedes_cid) => Some(Self::Named(supersedes_cid)),
            None => title
                .strip_prefix(TITLE_PREFIX)
                .map(|revoked| Self::Titled(revoked.to_string())),
        }
    }

    /// Whether this revocation, issued at `revoked_seq`, cancels an attestation of
    /// the same issuer. Both places are on that issuer's chain.
    ///
    /// Several reports can share a title, and which one an old revocation meant is
    /// lost, so it cancels every earlier one. A later report still counts.
    pub(crate) fn cancels(
        &self,
        revoked_seq: u32,
        cid: &str,
        title: &str,
        issued_seq: u32,
    ) -> bool {
        match self {
            Self::Named(supersedes_cid) => supersedes_cid.as_deref() == Some(cid),
            Self::Titled(revoked) => revoked == title && issued_seq < revoked_seq,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: &str = "Release soak: release-abc on home-server";

    #[test]
    fn an_old_revocation_is_told_by_its_title() {
        let old = Revocation::read(None, &format!("Revocation: {TITLE}"));
        assert_eq!(old, Some(Revocation::Titled(TITLE.to_string())));
        for title in [TITLE, "Revocation", "", "On Revocation: x"] {
            assert_eq!(Revocation::read(None, title), None, "{title:?}");
        }
    }

    #[test]
    fn a_revocation_block_decides_over_the_title() {
        let named = Revocation::read(Some(Some("vote".to_string())), "Revocation: x");
        assert_eq!(named, Some(Revocation::Named(Some("vote".to_string()))));
        // A malformed block still makes the entry a revocation, of nothing.
        let malformed = Revocation::read(Some(None), "Revocation: x").expect("a revocation");
        assert!(!malformed.cancels(9, "vote", "x", 1));
    }

    #[test]
    fn an_old_revocation_cancels_every_earlier_report_of_its_title() {
        let old = Revocation::Titled(TITLE.to_string());
        assert!(old.cancels(5, "a", TITLE, 3));
        assert!(old.cancels(5, "b", TITLE, 4));
        assert!(!old.cancels(5, "later", TITLE, 9));
        assert!(!old.cancels(5, "other", "Release soak: other", 3));
    }

    #[test]
    fn a_named_revocation_cancels_only_what_it_names() {
        let named = Revocation::Named(Some("vote".to_string()));
        assert!(named.cancels(5, "vote", TITLE, 3));
        assert!(!named.cancels(5, "again", TITLE, 3));
    }
}
