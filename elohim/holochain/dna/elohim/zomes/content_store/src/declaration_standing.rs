//! Who declared one head of an id, and whether any of those declarations holds
//! earned standing. Read-only and coordinator-only: no entry, no link, no
//! commit, so it ships on the `update_coordinators` hot-swap with no DNA-hash
//! move.
//!
//! A reader asks this about the exact head it is about to act on, not on every
//! sweep, so the general head plane pays nothing for it.
use super::*;

/// Input for [`read_declaration_standing`].
#[derive(Serialize, Deserialize, Debug)]
pub struct DeclarationStandingInput {
    pub id: String,
    /// The Content action whose declarations are asked about.
    pub target: holo_hash::ActionHashB64,
}

/// What this conductor's local view says about the declarations of one head.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct DeclarationStanding {
    /// The author of the id's identity root, when this conductor holds it.
    pub root_author: Option<holo_hash::AgentPubKeyB64>,
    /// Every agent that signed a declaration of `target`, in the election's
    /// own order, without repeats. Empty when no declaration of it is held.
    pub declarers: Vec<holo_hash::AgentPubKeyB64>,
    /// True when at least one declaration of `target` is by an agent holding
    /// earned standing: an authenticated earned declaration, or one signed by
    /// the root author or the bootstrap steward.
    pub has_standing: bool,
}

/// PURE. Whether one declaration holds earned standing. An earned declaration
/// reaching this point has already been authenticated by the candidate gather
/// (an unauthorised earned claim is read there as staging). A staging
/// declaration carries no delegation, so only the root author or the bootstrap
/// steward holds standing through it.
pub(crate) fn declaration_holds_standing<K: PartialEq>(
    declarer: &K,
    is_earned: bool,
    root_author: Option<&K>,
    progenitor: Option<&K>,
) -> bool {
    is_earned
        || progenitor == Some(declarer)
        || holds_authoring_standing(declarer, declarer, root_author, false)
}

/// PURE. Fold the declarations of one target into its standing answer.
pub(crate) fn fold_declaration_standing<K: PartialEq + Clone>(
    declarations: &[(K, bool)],
    root_author: Option<&K>,
    progenitor: Option<&K>,
) -> (Vec<K>, bool) {
    let mut declarers: Vec<K> = Vec::new();
    let mut has_standing = false;
    for (declarer, is_earned) in declarations {
        if !declarers.contains(declarer) {
            declarers.push(declarer.clone());
        }
        has_standing |= declaration_holds_standing(declarer, *is_earned, root_author, progenitor);
    }
    (declarers, has_standing)
}

/// Answer who declared `target` for `id` and whether any declaration of it
/// holds earned standing, from this conductor's LOCAL view. `has_standing:
/// false` with no declarers means this conductor holds no declaration of the
/// target, never that the network holds none.
#[hdk_extern]
pub fn read_declaration_standing(
    input: DeclarationStandingInput,
) -> ExternResult<DeclarationStanding> {
    let target = ActionHash::from(input.target);
    let candidates = gather_election_candidates(&input.id, GetStrategy::Local)?;
    let standing = earned_standing_for_id(&input.id, GetStrategy::Local)?;
    let declarations: Vec<(AgentPubKey, bool)> = candidates
        .iter()
        .filter(|c| c.target == target)
        .map(|c| (c.author.clone(), c.is_earned))
        .collect();
    let (declarers, has_standing) = fold_declaration_standing(
        &declarations,
        standing.root_author.as_ref(),
        standing.progenitor.as_ref(),
    );
    Ok(DeclarationStanding {
        root_author: standing.root_author.map(holo_hash::AgentPubKeyB64::from),
        declarers: declarers
            .into_iter()
            .map(holo_hash::AgentPubKeyB64::from)
            .collect(),
        has_standing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staging_declaration_by_another_agent_holds_no_standing() {
        assert!(!declaration_holds_standing(
            &"other",
            false,
            Some(&"root"),
            Some(&"steward")
        ));
    }

    #[test]
    fn the_root_author_and_the_bootstrap_steward_hold_standing_through_staging() {
        assert!(declaration_holds_standing(
            &"root",
            false,
            Some(&"root"),
            Some(&"steward")
        ));
        assert!(declaration_holds_standing(
            &"steward",
            false,
            Some(&"root"),
            Some(&"steward")
        ));
    }

    #[test]
    fn an_authenticated_earned_declaration_holds_standing() {
        assert!(declaration_holds_standing(
            &"delegate",
            true,
            Some(&"root"),
            None
        ));
    }

    #[test]
    fn with_no_root_and_no_steward_only_earned_holds_standing() {
        assert!(!declaration_holds_standing(&"root", false, None, None));
    }

    #[test]
    fn the_fold_keeps_each_declarer_once_and_any_standing_counts() {
        let (declarers, has) = fold_declaration_standing(
            &[("other", false), ("root", false), ("other", false)],
            Some(&"root"),
            None,
        );
        assert_eq!(declarers, vec!["other", "root"]);
        assert!(has);
        let (declarers, has) = fold_declaration_standing(&[("other", false)], Some(&"root"), None);
        assert_eq!(declarers, vec!["other"]);
        assert!(!has);
        let (declarers, has) = fold_declaration_standing::<&str>(&[], Some(&"root"), None);
        assert!(declarers.is_empty());
        assert!(!has);
    }
}
