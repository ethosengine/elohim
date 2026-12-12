//! The offer: what share of its governing limit a device offers to carried work.
//!
//! A device's steward declares a share, in parts per thousand of the governing limit, one number
//! for every resource. This module turns that share and the limit chain's [`Governing`] answer
//! into the capacity the device offers to work carried for others. It is pure: the share comes
//! from the device's own record and the governing limits from one sensing, both read elsewhere.
//!
//! Four rules bind the offer:
//!
//! - **Undeclared is not zero, but both offer nothing.** With no share declared the offer is
//!   nothing and [`Offer::share`] is `None`; a share declared 0 also offers nothing, and says so.
//!   The device's own work is not sized by the offer at all.
//! - **An unknown stays unknown.** A resource whose governing limit is unknown is offered as
//!   unknown (`None`), never zero and never the machine's number.
//! - **An incomplete limit gives an incomplete offer.** When a tighter limit may exist unseen,
//!   the offer is still computed and carries [`Offered::incomplete`], so a later reader can refuse
//!   carried work on it.
//! - **Rounding is down.** The device never offers more than its share.
//!
//! Like the chain, nothing here is `Serialize`: the declaration is device-private and only its
//! effect, the offered capacity, may cross to a peer through the placement posture.

use crate::{
    limits::{Enforcer, Governed, Governing, Knob, Level},
    manifest::ResourceQuota,
};

/// The whole of a governing limit, in parts per thousand.
pub const SHARE_WHOLE: u16 = 1000;

/// A declared share of the governing limit, in parts per thousand (0 to 1000 inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Share(u16);

impl Share {
    /// A share of `per_mille` thousandths, refused above [`SHARE_WHOLE`].
    pub fn per_mille(per_mille: u16) -> Result<Self, ShareOutOfRange> {
        if per_mille <= SHARE_WHOLE {
            Ok(Self(per_mille))
        } else {
            Err(ShareOutOfRange(u64::from(per_mille)))
        }
    }

    /// The share in thousandths.
    pub fn get(self) -> u16 {
        self.0
    }

    /// `value` scaled by this share, rounded down. Never more than `value`.
    fn of(self, value: u64) -> u64 {
        let scaled = u128::from(value) * u128::from(self.0) / u128::from(SHARE_WHOLE);
        // The share is at most the whole, so the product never exceeds `value`.
        u64::try_from(scaled).unwrap_or(value)
    }
}

impl TryFrom<u64> for Share {
    type Error = ShareOutOfRange;

    fn try_from(per_mille: u64) -> Result<Self, Self::Error> {
        u16::try_from(per_mille)
            .map_err(|_| ShareOutOfRange(per_mille))
            .and_then(Self::per_mille)
    }
}

/// A share above the whole of the governing limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareOutOfRange(pub u64);

impl std::fmt::Display for ShareOutOfRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "share {} is out of range; a share is 0 to {SHARE_WHOLE} parts per thousand",
            self.0
        )
    }
}

impl std::error::Error for ShareOutOfRange {}

/// The capacity offered for one resource, and the limit it is a share of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offered<T> {
    /// The amount offered to carried work.
    pub value: T,
    /// True when the governing limit may hide a tighter one unseen; a reader may refuse carried
    /// work on it.
    pub incomplete: bool,
    /// Who enforces the limit this is a share of.
    pub enforcer: Enforcer,
    /// Which kernel file stated that limit.
    pub knob: Knob,
    /// Where in the chain that limit sits.
    pub at: Level,
}

/// What this device offers to carried work, per resource. `None` for a resource is unknown,
/// never zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The declared share; `None` when the steward declared none (the offer is then nothing).
    pub share: Option<Share>,
    /// Memory, in bytes.
    pub memory_bytes: Option<Offered<u64>>,
    /// Processor time, in thousandths of a core.
    pub cpu_millis: Option<Offered<u32>>,
    /// Process count.
    pub pids: Option<Offered<u32>>,
}

impl Offer {
    /// The offer in the envelope's quota shape. Disk is not offered here.
    pub fn quota(&self) -> ResourceQuota {
        ResourceQuota {
            memory_bytes: self.memory_bytes.map(|memory| memory.value),
            cpu_millis: self.cpu_millis.map(|cpu| cpu.value),
            pids: self.pids.map(|pids| pids.value),
            disk_bytes: None,
        }
    }

    /// Whether any offered amount rests on a limit that may hide a tighter one.
    pub fn incomplete(&self) -> bool {
        self.memory_bytes.is_some_and(|offered| offered.incomplete)
            || self.cpu_millis.is_some_and(|offered| offered.incomplete)
            || self.pids.is_some_and(|offered| offered.incomplete)
    }
}

/// The capacity a device offers to carried work: `share` of each governing limit, rounded down.
///
/// An undeclared share offers nothing (each known resource offers 0, and [`Offer::share`] is
/// `None`); an unknown governing limit is offered as unknown; an incomplete one is offered and
/// marked incomplete.
pub fn offer(governing: &Governing, share: Option<Share>) -> Offer {
    let take = share.unwrap_or(Share(0));
    Offer {
        share,
        memory_bytes: governing
            .memory
            .map(|limit| offered(limit, take.of(limit.value))),
        cpu_millis: governing.cpu_millis.map(|limit| {
            let value = u32::try_from(take.of(u64::from(limit.value))).unwrap_or(limit.value);
            offered(limit, value)
        }),
        pids: governing.pids.map(|limit| {
            let value = u32::try_from(take.of(u64::from(limit.value))).unwrap_or(limit.value);
            offered(limit, value)
        }),
    }
}

fn offered<T, U>(limit: Governed<T>, value: U) -> Offered<U> {
    Offered {
        value,
        incomplete: limit.incomplete,
        enforcer: limit.enforcer,
        knob: limit.knob,
        at: limit.at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Unseen;

    fn governed<T>(value: T, incomplete: bool) -> Governed<T> {
        Governed {
            value,
            at: Level::Boundary(0),
            enforcer: Enforcer::ServiceManager,
            knob: Knob::MemoryMax,
            incomplete,
            unseen: Unseen {
                hidden_ancestors: incomplete,
                ..Unseen::default()
            },
        }
    }

    fn all_known() -> Governing {
        Governing {
            memory: Some(governed(1_048_577, false)),
            cpu_millis: Some(governed(8_001, false)),
            pids: Some(governed(4_999, false)),
        }
    }

    fn share(per_mille: u16) -> Option<Share> {
        Some(Share::per_mille(per_mille).unwrap())
    }

    fn values(offer: &Offer) -> (Option<u64>, Option<u32>, Option<u32>) {
        let quota = offer.quota();
        (quota.memory_bytes, quota.cpu_millis, quota.pids)
    }

    #[test]
    fn a_share_of_zero_offers_nothing_and_says_it_was_declared() {
        let made = offer(&all_known(), share(0));
        assert_eq!(values(&made), (Some(0), Some(0), Some(0)));
        assert_eq!(made.share, share(0));
    }

    #[test]
    fn an_undeclared_share_offers_nothing_and_stays_undeclared() {
        let made = offer(&all_known(), None);
        assert_eq!(values(&made), (Some(0), Some(0), Some(0)));
        assert_eq!(made.share, None, "undeclared is not a share of zero");
    }

    #[test]
    fn the_whole_share_offers_the_governing_limit() {
        let made = offer(&all_known(), share(1000));
        assert_eq!(values(&made), (Some(1_048_577), Some(8_001), Some(4_999)));
    }

    #[test]
    fn half_of_odd_numbers_rounds_down() {
        let made = offer(&all_known(), share(500));
        assert_eq!(values(&made), (Some(524_288), Some(4_000), Some(2_499)));
        let made = offer(&all_known(), share(333));
        // 1_048_577 * 0.333 = 349_176.141; 8_001 * 0.333 = 2_664.333; 4_999 * 0.333 = 1_664.667.
        assert_eq!(values(&made), (Some(349_176), Some(2_664), Some(1_664)));
    }

    #[test]
    fn an_unknown_governing_limit_is_offered_as_unknown_never_zero() {
        for (governing, which) in [
            (
                Governing {
                    memory: None,
                    ..all_known()
                },
                "memory",
            ),
            (
                Governing {
                    cpu_millis: None,
                    ..all_known()
                },
                "cpu",
            ),
            (
                Governing {
                    pids: None,
                    ..all_known()
                },
                "pids",
            ),
        ] {
            for declared in [None, share(0), share(1000)] {
                let made = offer(&governing, declared);
                let (memory, cpu, pids) = values(&made);
                match which {
                    "memory" => {
                        assert_eq!((memory, cpu.is_some(), pids.is_some()), (None, true, true))
                    }
                    "cpu" => {
                        assert_eq!((cpu, memory.is_some(), pids.is_some()), (None, true, true))
                    }
                    _ => assert_eq!((pids, memory.is_some(), cpu.is_some()), (None, true, true)),
                }
            }
        }
    }

    #[test]
    fn an_incomplete_governing_limit_gives_a_computed_offer_marked_incomplete() {
        let governing = Governing {
            memory: Some(governed(2_000, true)),
            ..all_known()
        };
        let made = offer(&governing, share(250));
        let memory = made.memory_bytes.unwrap();
        assert_eq!(memory.value, 500, "computed, not withheld");
        assert!(memory.incomplete);
        assert!(!made.cpu_millis.unwrap().incomplete);
        assert!(made.incomplete());
        assert!(!offer(&all_known(), share(250)).incomplete());
    }

    #[test]
    fn large_byte_counts_do_not_overflow() {
        let governing = Governing {
            memory: Some(governed(u64::MAX, false)),
            cpu_millis: Some(governed(u32::MAX, false)),
            pids: Some(governed(u32::MAX, false)),
        };
        let whole = offer(&governing, share(1000));
        assert_eq!(
            values(&whole),
            (Some(u64::MAX), Some(u32::MAX), Some(u32::MAX))
        );
        let most = offer(&governing, share(999));
        assert_eq!(
            most.memory_bytes.unwrap().value,
            u64::try_from(u128::from(u64::MAX) * 999 / 1000).unwrap()
        );
        assert_eq!(
            most.pids.unwrap().value,
            u32::try_from(u64::from(u32::MAX) * 999 / 1000).unwrap()
        );
    }

    #[test]
    fn the_offer_names_the_limit_it_is_a_share_of() {
        let made = offer(&all_known(), share(500));
        let memory = made.memory_bytes.unwrap();
        assert_eq!(
            (memory.enforcer, memory.knob, memory.at),
            (
                Enforcer::ServiceManager,
                Knob::MemoryMax,
                Level::Boundary(0)
            )
        );
    }

    #[test]
    fn a_share_above_the_whole_is_refused() {
        assert_eq!(Share::per_mille(1001), Err(ShareOutOfRange(1001)));
        assert_eq!(Share::try_from(70_000u64), Err(ShareOutOfRange(70_000)));
        assert_eq!(Share::try_from(1000u64).map(Share::get), Ok(1000));
        assert_eq!(Share::per_mille(0).map(Share::get), Ok(0));
    }
}
