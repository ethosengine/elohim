//! Whose declaration a peer is about to install, checked before any vehicle
//! runs.
//!
//! Two facts decide it. The first is the root author this device's follow entry
//! names for the channel, compared with the root author the conductor reports
//! ([`ark_core::declaration::check_root_author`]). The second, for a head that
//! is not earned, is whether any declaration of that exact head was signed by
//! an agent holding earned standing: the root author or the bootstrap steward
//! (`content_store::read_declaration_standing`). An earned head was
//! authenticated by the election itself.
//!
//! The check is read once per apply decision, after verify, so a converged
//! sweep pays nothing for it. Its posture comes from the process environment
//! only (`ELOHIM_RELEASE_PUBLISHER_CHECK`), never from a settings release, so
//! a release cannot switch off the check that judges releases.

use ark_core::declaration::RootAuthorCheck;

use super::state::HeadTier;
use super::{AdoptionRefusal, RefusalReason};

/// The environment variable that sets the posture.
pub const POSTURE_ENV: &str = "ELOHIM_RELEASE_PUBLISHER_CHECK";

/// What a failed check does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublisherPosture {
    /// Report the finding and install anyway. The default, so a fleet whose
    /// follow entries carry no root author yet keeps taking releases while
    /// it learns which pins to set.
    Report,
    /// Refuse the release. The peer keeps what it runs.
    Enforce,
}

impl PublisherPosture {
    pub fn label(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Enforce => "enforce",
        }
    }
}

/// Parse a posture value. Anything but an exact `enforce` reads as `report`, so
/// a typo never starts refusing releases; the value in force is logged with
/// every finding, so a typo is visible.
pub fn parse_posture(value: Option<&str>) -> PublisherPosture {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "enforce" => PublisherPosture::Enforce,
        _ => PublisherPosture::Report,
    }
}

/// The posture this process runs under.
pub fn publisher_posture() -> PublisherPosture {
    parse_posture(std::env::var(POSTURE_ENV).ok().as_deref())
}

/// Wire mirror of `content_store::DeclarationStandingInput`.
#[derive(Debug, serde::Serialize)]
pub struct DeclarationStandingInput {
    pub id: String,
    pub target: String,
}

/// Wire mirror of `content_store::DeclarationStanding`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct DeclarationStandingWire {
    #[serde(default)]
    pub root_author: Option<crate::signals::HoloHashB64>,
    #[serde(default)]
    pub declarers: Vec<crate::signals::HoloHashB64>,
    #[serde(default)]
    pub has_standing: bool,
}

/// What the conductor answered about the head, as the decision reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StandingAnswer {
    /// The conductor answered.
    Read {
        root_author: Option<String>,
        declarers: Vec<String>,
        has_standing: bool,
    },
    /// The conductor could not be asked, or its answer did not decode.
    Unread(String),
}

impl StandingAnswer {
    pub fn root_author(&self) -> Option<&str> {
        match self {
            Self::Read { root_author, .. } => root_author.as_deref(),
            Self::Unread(_) => None,
        }
    }
}

impl From<DeclarationStandingWire> for StandingAnswer {
    fn from(wire: DeclarationStandingWire) -> Self {
        Self::Read {
            root_author: wire.root_author.map(|k| k.0),
            declarers: wire.declarers.into_iter().map(|k| k.0).collect(),
            has_standing: wire.has_standing,
        }
    }
}

/// The outcome of the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublisherDecision {
    /// Every fact held.
    Proceed,
    /// A fact failed under `report`: install, and say what would have refused.
    ProceedReported(AdoptionRefusal),
    /// A fact failed under `enforce`.
    Refuse(AdoptionRefusal),
}

/// The four reasons the check can name, for pre-touching its series.
const FINDINGS: [RefusalReason; 4] = [
    RefusalReason::RootAuthorUnpinned,
    RefusalReason::RootAuthorMismatch,
    RefusalReason::RootAuthorUnreported,
    RefusalReason::DeclarerWithoutStanding,
];

/// Pre-touch every (reason, posture) series, so a zero reads as measured.
pub fn pretouch_metrics() {
    use seam_contracts::ReasonLabel;
    for reason in FINDINGS {
        for posture in [PublisherPosture::Report, PublisherPosture::Enforce] {
            crate::metrics::RELEASE_PUBLISHER_FINDINGS
                .with_label_values(&[reason.label(), posture.label()])
                .inc_by(0);
        }
    }
}

/// Count one finding.
pub fn record_finding(refusal: &AdoptionRefusal, posture: PublisherPosture) {
    crate::metrics::RELEASE_PUBLISHER_FINDINGS
        .with_label_values(&[refusal.reason.as_str(), posture.label()])
        .inc();
}

/// PURE. Decide the check from the posture, the head's tier, the root-author
/// comparison and the conductor's answer. The first failing fact is the one
/// named: the root author before the declarer, because a peer pinned to one
/// root author has no use for standing under another.
pub fn decide_publisher_standing(
    posture: PublisherPosture,
    tier: HeadTier,
    root_check: &RootAuthorCheck,
    answer: &StandingAnswer,
) -> PublisherDecision {
    let finding = root_author_finding(root_check).or_else(|| declarer_finding(tier, answer));
    match (finding, posture) {
        (None, _) => PublisherDecision::Proceed,
        (Some(refusal), PublisherPosture::Report) => PublisherDecision::ProceedReported(refusal),
        (Some(refusal), PublisherPosture::Enforce) => PublisherDecision::Refuse(refusal),
    }
}

fn root_author_finding(check: &RootAuthorCheck) -> Option<AdoptionRefusal> {
    match check {
        RootAuthorCheck::Matches => None,
        RootAuthorCheck::Unpinned => Some(AdoptionRefusal::new(
            RefusalReason::RootAuthorUnpinned,
            "this device's follow entry names no root author for the channel; its steward sets \
             one in the runtime manifest",
        )),
        RootAuthorCheck::Unreported { declared } => Some(AdoptionRefusal::new(
            RefusalReason::RootAuthorUnreported,
            format!(
                "the follow entry names root author {declared}; this conductor reports none for \
                 the channel yet"
            ),
        )),
        RootAuthorCheck::Mismatch { declared, reported } => Some(AdoptionRefusal::new(
            RefusalReason::RootAuthorMismatch,
            format!("the follow entry names root author {declared}; the channel's is {reported}"),
        )),
    }
}

fn declarer_finding(tier: HeadTier, answer: &StandingAnswer) -> Option<AdoptionRefusal> {
    if tier == HeadTier::Earned {
        return None;
    }
    match answer {
        StandingAnswer::Read {
            has_standing: true, ..
        } => None,
        StandingAnswer::Read { declarers, .. } if declarers.is_empty() => {
            Some(AdoptionRefusal::new(
                RefusalReason::RootAuthorUnreported,
                "this conductor holds no declaration of this head, so whose it is cannot be \
                 told yet",
            ))
        }
        StandingAnswer::Read { declarers, .. } => Some(AdoptionRefusal::new(
            RefusalReason::DeclarerWithoutStanding,
            format!(
                "this {} head was declared only by {}, none of whom is the channel's root author \
                 or the bootstrap steward",
                tier.label(),
                declarers.join(", ")
            ),
        )),
        StandingAnswer::Unread(why) => Some(AdoptionRefusal::new(
            RefusalReason::RootAuthorUnreported,
            format!("whose declaration this head is could not be read: {why}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "uhCAkROOT";
    const OTHER: &str = "uhCAkOTHER";

    fn read(root: Option<&str>, declarers: &[&str], has_standing: bool) -> StandingAnswer {
        StandingAnswer::Read {
            root_author: root.map(str::to_owned),
            declarers: declarers.iter().map(|d| (*d).to_owned()).collect(),
            has_standing,
        }
    }

    fn mismatch() -> RootAuthorCheck {
        RootAuthorCheck::Mismatch {
            declared: ROOT.into(),
            reported: OTHER.into(),
        }
    }

    fn reason(decision: &PublisherDecision) -> Option<RefusalReason> {
        match decision {
            PublisherDecision::Proceed => None,
            PublisherDecision::ProceedReported(r) | PublisherDecision::Refuse(r) => {
                Some(r.reason_code())
            }
        }
    }

    #[test]
    fn only_an_exact_enforce_refuses() {
        assert_eq!(parse_posture(Some("enforce")), PublisherPosture::Enforce);
        assert_eq!(parse_posture(Some(" Enforce ")), PublisherPosture::Enforce);
        for value in [
            None,
            Some(""),
            Some("report"),
            Some("enforced"),
            Some("1"),
            Some("on"),
        ] {
            assert_eq!(parse_posture(value), PublisherPosture::Report, "{value:?}");
        }
    }

    #[test]
    fn the_root_authors_own_staging_head_is_installed() {
        let decision = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::Staging,
            &RootAuthorCheck::Matches,
            &read(Some(ROOT), &[ROOT], true),
        );
        assert_eq!(decision, PublisherDecision::Proceed);
    }

    #[test]
    fn a_staging_head_declared_only_by_another_agent_is_refused_under_enforce() {
        let decision = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::Staging,
            &RootAuthorCheck::Matches,
            &read(Some(ROOT), &[OTHER], false),
        );
        assert!(matches!(decision, PublisherDecision::Refuse(_)));
        assert_eq!(
            reason(&decision),
            Some(RefusalReason::DeclarerWithoutStanding)
        );
    }

    #[test]
    fn a_head_with_no_election_is_judged_like_a_staging_head() {
        let decision = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::None,
            &RootAuthorCheck::Matches,
            &read(Some(ROOT), &[OTHER], false),
        );
        assert_eq!(
            reason(&decision),
            Some(RefusalReason::DeclarerWithoutStanding)
        );
    }

    #[test]
    fn under_report_the_same_head_is_installed_and_the_finding_is_kept() {
        let decision = decide_publisher_standing(
            PublisherPosture::Report,
            HeadTier::Staging,
            &RootAuthorCheck::Matches,
            &read(Some(ROOT), &[OTHER], false),
        );
        assert!(matches!(decision, PublisherDecision::ProceedReported(_)));
        assert_eq!(
            reason(&decision),
            Some(RefusalReason::DeclarerWithoutStanding)
        );
    }

    #[test]
    fn an_earned_head_needs_no_declarer_answer_but_still_needs_the_pinned_root() {
        let unread = StandingAnswer::Unread("conductor down".into());
        assert_eq!(
            decide_publisher_standing(
                PublisherPosture::Enforce,
                HeadTier::Earned,
                &RootAuthorCheck::Matches,
                &unread,
            ),
            PublisherDecision::Proceed
        );
        let decision = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::Earned,
            &mismatch(),
            &read(Some(OTHER), &[OTHER], true),
        );
        assert_eq!(reason(&decision), Some(RefusalReason::RootAuthorMismatch));
    }

    #[test]
    fn the_root_author_is_named_before_the_declarer() {
        let decision = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::Staging,
            &mismatch(),
            &read(Some(OTHER), &[OTHER], false),
        );
        assert_eq!(reason(&decision), Some(RefusalReason::RootAuthorMismatch));
    }

    #[test]
    fn an_unpinned_entry_is_refused_with_its_own_reason_under_enforce_only() {
        let answer = read(Some(ROOT), &[ROOT], true);
        let enforce = decide_publisher_standing(
            PublisherPosture::Enforce,
            HeadTier::Earned,
            &RootAuthorCheck::Unpinned,
            &answer,
        );
        assert!(matches!(enforce, PublisherDecision::Refuse(_)));
        assert_eq!(reason(&enforce), Some(RefusalReason::RootAuthorUnpinned));
        let report = decide_publisher_standing(
            PublisherPosture::Report,
            HeadTier::Earned,
            &RootAuthorCheck::Unpinned,
            &answer,
        );
        assert!(matches!(report, PublisherDecision::ProceedReported(_)));
    }

    #[test]
    fn an_unread_or_empty_answer_never_reads_as_standing() {
        for answer in [
            StandingAnswer::Unread("timeout".into()),
            read(Some(ROOT), &[], false),
        ] {
            let decision = decide_publisher_standing(
                PublisherPosture::Enforce,
                HeadTier::Staging,
                &RootAuthorCheck::Matches,
                &answer,
            );
            assert_eq!(reason(&decision), Some(RefusalReason::RootAuthorUnreported));
        }
    }

    #[test]
    fn the_wire_answer_decodes_from_the_conductors_msgpack() {
        #[derive(serde::Serialize)]
        struct Sent<'a> {
            root_author: Option<&'a str>,
            declarers: Vec<&'a str>,
            has_standing: bool,
        }
        let bytes = rmp_serde::to_vec_named(&Sent {
            root_author: Some(ROOT),
            declarers: vec![OTHER],
            has_standing: false,
        })
        .unwrap();
        let wire: DeclarationStandingWire = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(
            StandingAnswer::from(wire),
            read(Some(ROOT), &[OTHER], false)
        );
    }
}
