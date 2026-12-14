//! Shedding under memory pressure: the pure half.
//!
//! The supervisor reads one figure, the committed memory at the level that governs the device's
//! memory, and divides it by that level's limit. Every decision about that reading is made here:
//!
//! - [`committed_memory`]: the measure the manifest declares (`Measure::Committed`), the same sum
//!   ram-guard takes: `anon + kernel + shmem + unevictable` from one `memory.stat`. A stat that
//!   lacks any of the four is unknown, never a partial sum and never `memory.current`.
//! - [`pressure`]: the reading against the chain's governing memory limit, naming who holds that
//!   limit by kind ([`LimitHolder`]). No governing limit, a limit the chain marks incomplete (a
//!   hidden boundary may hold a tighter one), or no committed reading, is [`Pressure::Unknown`],
//!   and nothing is shed on it.
//! - [`band_for`]: which band a known reading falls in, with integer math in `u128`. The bands
//!   are ram-guard's 70/80/88 unless the manifest declares `graded` bands ([`ShedBands`]).
//! - [`shed_plan`]: which running children to shed, in order. Each `shed_order` position is a
//!   rung; `High` sheds rung 0 only and `Hard` walks every rung; within a rung the newest start
//!   goes first. A `protected` child and a child in neither list are never planned.
//! - [`keep_shedding`]: after each shed and its re-measure, whether to shed again this tick: at
//!   most [`SHEDS_PER_TICK`], and only while the band is still `High` or above.
//!
//! A shed is recorded as a [`ShedRecord`]: kinds and figures only, never a path, carried in an
//! additive optional field of the witness and the passport. Nothing here performs I/O.

use serde::{Deserialize, Serialize};

use crate::{
    limits::{Enforcer, Governed},
    manifest::{Bands, RuntimeEnvelope},
};

/// The most children shed in one tick; each shed is followed by a re-measure (ram-guard's cap).
pub const SHEDS_PER_TICK: usize = 3;

/// The bands ram-guard sheds at when the manifest declares none: soft, high, hard.
pub const DEFAULT_BANDS: Bands = Bands {
    soft_pct: 70,
    high_pct: 80,
    hard_pct: 88,
};

/// How full the governing memory limit is.
///
/// Serialized in a [`ShedRecord`]. A band this build does not know reads as [`Band::Unknown`],
/// which ranks lowest ([`Band::rank`]): the record states what was observed, and a band that
/// cannot be read never asks for a shed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Band {
    /// Below the soft band.
    Below,
    /// At or above soft: advisory, nothing is shed.
    Soft,
    /// At or above high: rung 0 of the shed order is shed.
    High,
    /// At or above hard: every rung of the shed order is walked.
    Hard,
    /// A band a newer writer recorded; ranks lowest.
    #[serde(other)]
    Unknown,
}

impl Band {
    /// Its order, lowest first; [`Band::Unknown`] is the lowest of all (the achieved side: a
    /// band that cannot be read sheds nothing).
    pub fn rank(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Below => 1,
            Self::Soft => 2,
            Self::High => 3,
            Self::Hard => 4,
        }
    }
}

/// Who holds the governing memory limit, by kind (never a path).
///
/// Serialized in a [`ShedRecord`]; a kind this build does not know reads as
/// [`LimitHolder::Unknown`]. It is a fact about the reading, and no decision reads it back.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LimitHolder {
    /// The machine as the kernel reports it.
    Machine,
    /// A cluster agent.
    ClusterAgent,
    /// The service manager (systemd or its peers).
    ServiceManager,
    /// A container runtime outside any cluster.
    ContainerRuntime,
    /// The device's own envelope.
    Envelope,
    /// Nothing sensed names who holds it, or a newer writer's kind.
    #[serde(other)]
    Unknown,
}

impl From<Enforcer> for LimitHolder {
    fn from(enforcer: Enforcer) -> Self {
        match enforcer {
            Enforcer::Machine => Self::Machine,
            Enforcer::ClusterAgent => Self::ClusterAgent,
            Enforcer::ServiceManager => Self::ServiceManager,
            Enforcer::ContainerRuntime => Self::ContainerRuntime,
            Enforcer::Envelope => Self::Envelope,
            Enforcer::Unknown => Self::Unknown,
        }
    }
}

/// The bands shedding uses: the manifest's `graded` bands, or ram-guard's defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShedBands {
    /// Soft band, percent of the governing limit.
    pub soft_pct: u8,
    /// High band, percent.
    pub high_pct: u8,
    /// Hard band, percent.
    pub hard_pct: u8,
}

impl Default for ShedBands {
    fn default() -> Self {
        Self::from_bands(&DEFAULT_BANDS)
    }
}

impl ShedBands {
    fn from_bands(bands: &Bands) -> Self {
        Self {
            soft_pct: bands.soft_pct,
            high_pct: bands.high_pct,
            hard_pct: bands.hard_pct,
        }
    }

    /// The envelope's declared bands, which replace the defaults when present, whatever their
    /// order: a declaration out of order is refused
    /// ([`RuntimeManifest::check_declared_envelope`]), and the supervisor sheds nothing on stored
    /// bands that are not [`bands_in_order`].
    pub fn from_envelope(envelope: &RuntimeEnvelope) -> Self {
        envelope
            .graded
            .as_ref()
            .map_or_else(Self::default, Self::from_bands)
    }
}

/// Whether declared bands are usable: `0 < soft < high < hard <= 100`.
pub fn bands_in_order(bands: &Bands) -> bool {
    0 < bands.soft_pct
        && bands.soft_pct < bands.high_pct
        && bands.high_pct < bands.hard_pct
        && bands.hard_pct <= 100
}

/// Why pressure is unknown. Nothing is shed while it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressureUnknown {
    /// The chain names no governing memory limit (or names a limit of zero bytes).
    NoGoverningLimit,
    /// The chain is incomplete for memory: a boundary it could not see (a namespace root's
    /// hidden ancestors, an unreadable level, a virtual machine's host, a v1 memory controller)
    /// may hold a tighter limit than the one it names, so the limit it names may not govern and
    /// a committed figure divided by it is no reading.
    HiddenLimit,
    /// The committed measure could not be read at the governing level.
    CommittedUnreadable,
    /// The driver senses no host (a stand-in driver).
    NotSensed,
}

/// One reading of memory pressure at the governing level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    /// Both figures were read at the same level.
    Known {
        /// Committed memory (`anon + kernel + shmem + unevictable`), in bytes.
        committed_bytes: u64,
        /// The governing memory limit, in bytes.
        limit_bytes: u64,
        /// Who holds that limit.
        holder: LimitHolder,
    },
    /// No figure to divide; nothing is shed.
    Unknown(PressureUnknown),
}

/// The pressure a governing memory limit and a committed reading make. Never substitutes a
/// figure: either missing is [`Pressure::Unknown`], and so is a limit the chain marks
/// [`Governed::incomplete`] ([`PressureUnknown::HiddenLimit`]): a reading is used only when use
/// and limit come from the same level and the chain above that level was seen whole.
pub fn pressure(governing: Option<&Governed<u64>>, committed: Option<u64>) -> Pressure {
    let Some(limit) = governing.filter(|limit| limit.value > 0) else {
        return Pressure::Unknown(PressureUnknown::NoGoverningLimit);
    };
    if limit.incomplete {
        return Pressure::Unknown(PressureUnknown::HiddenLimit);
    }
    let Some(committed_bytes) = committed else {
        return Pressure::Unknown(PressureUnknown::CommittedUnreadable);
    };
    Pressure::Known {
        committed_bytes,
        limit_bytes: limit.value,
        holder: limit.enforcer.into(),
    }
}

/// The band a known reading falls in: the highest band whose threshold `committed / limit`
/// reaches. A zero limit is never passed here ([`pressure`] makes it unknown).
pub fn band_for(bands: &ShedBands, committed_bytes: u64, limit_bytes: u64) -> Band {
    // committed / limit >= pct / 100, without division and without overflow.
    let reaches =
        |pct: u8| u128::from(committed_bytes) * 100 >= u128::from(pct) * u128::from(limit_bytes);
    if reaches(bands.hard_pct) {
        Band::Hard
    } else if reaches(bands.high_pct) {
        Band::High
    } else if reaches(bands.soft_pct) {
        Band::Soft
    } else {
        Band::Below
    }
}

/// The band of a reading, or `None` when pressure is unknown (nothing is shed on it).
pub fn band_of(bands: &ShedBands, reading: &Pressure) -> Option<Band> {
    match *reading {
        Pressure::Known {
            committed_bytes,
            limit_bytes,
            ..
        } => Some(band_for(bands, committed_bytes, limit_bytes)),
        Pressure::Unknown(_) => None,
    }
}

/// Committed memory from one `memory.stat`: `anon + kernel + shmem + unevictable`. `None` when
/// any of the four is absent or unparsable (an older kernel without `kernel`, say): unknown,
/// never a partial sum.
pub fn committed_memory(memory_stat: &str) -> Option<u64> {
    let field = |key: &str| {
        memory_stat.lines().find_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.next()? != key {
                return None;
            }
            fields.next()?.parse::<u64>().ok()
        })
    };
    ["anon", "kernel", "shmem", "unevictable"]
        .into_iter()
        .try_fold(0u64, |sum, key| sum.checked_add(field(key)?))
}

/// A running child the plan may consider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShedCandidate {
    /// Its manifest name.
    pub name: String,
    /// The pid ark spawned and has not reaped.
    pub pid: u32,
    /// When it started, wall clock.
    pub started_at_epoch_ms: u64,
}

/// One planned shed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedShed {
    /// The child to shed.
    pub name: String,
    /// The pid the request is for; a request for any other pid is stale.
    pub pid: u32,
    /// Its `shed_order` position.
    pub rung: u32,
}

/// Which running children to shed at `band`, in order. `High` plans rung 0 only; `Hard` walks
/// every rung; `Soft` and below plan nothing. Within a rung the newest start goes first. A child
/// named in `protected`, or in neither list, is never planned.
pub fn shed_plan(
    envelope: &RuntimeEnvelope,
    band: Band,
    running: &[ShedCandidate],
) -> Vec<PlannedShed> {
    let rungs = match band {
        Band::High => envelope.shed_order.len().min(1),
        Band::Hard => envelope.shed_order.len(),
        Band::Below | Band::Soft | Band::Unknown => 0,
    };
    let mut plan = Vec::new();
    for (rung, name) in envelope.shed_order.iter().take(rungs).enumerate() {
        if envelope.protected.contains(name) {
            continue;
        }
        let mut here: Vec<&ShedCandidate> = running
            .iter()
            .filter(|candidate| &candidate.name == name)
            .collect();
        here.sort_by_key(|candidate| std::cmp::Reverse(candidate.started_at_epoch_ms));
        let rung = u32::try_from(rung).unwrap_or(u32::MAX);
        plan.extend(here.into_iter().map(|candidate| PlannedShed {
            name: candidate.name.clone(),
            pid: candidate.pid,
            rung,
        }));
    }
    plan
}

/// Whether to shed again this tick: fewer than [`SHEDS_PER_TICK`] shed so far, and the
/// re-measured band still `High` or above.
/// BC3: the readings, one tick apart, a band must hold before a rung is shed. A spike on one
/// reading sheds nothing. A departure from ram-guard, which acts on one sample: a shed here is not
/// undone until ark next starts, so it waits for the band to hold.
pub const READINGS_TO_SHED: usize = 2;

/// One reading as [`BandHold`] keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldReading {
    /// Its band.
    pub band: Band,
    /// Committed bytes on that reading.
    pub committed_bytes: u64,
    /// The governing limit on that reading.
    pub limit_bytes: u64,
}

/// The last readings, for a band that must hold on [`READINGS_TO_SHED`] consecutive readings.
/// A reading below soft, or an unknown one, resets it.
#[derive(Clone, Debug, Default)]
pub struct BandHold {
    readings: Vec<HeldReading>,
}

impl BandHold {
    /// Takes one reading (`None` when pressure is unknown). Returns the band held on the last
    /// [`READINGS_TO_SHED`] readings, the lowest of them, or `None` while no band has held.
    pub fn observe(&mut self, reading: Option<HeldReading>) -> Option<Band> {
        let Some(reading) = reading.filter(|r| r.band.rank() > Band::Below.rank()) else {
            self.readings.clear();
            return None;
        };
        self.readings.push(reading);
        if self.readings.len() > READINGS_TO_SHED {
            self.readings.remove(0);
        }
        if self.readings.len() < READINGS_TO_SHED {
            return None;
        }
        self.readings
            .iter()
            .map(|r| r.band)
            .min_by_key(|band| band.rank())
    }

    /// Forgets every reading: pressure was unknown.
    pub fn reset(&mut self) {
        self.readings.clear();
    }

    /// The readings the band held on, oldest first.
    pub fn readings(&self) -> &[HeldReading] {
        &self.readings
    }
}

pub fn keep_shedding(band: Band, shed_this_tick: usize) -> bool {
    shed_this_tick < SHEDS_PER_TICK && band.rank() >= Band::High.rank()
}

/// BC4: what became of a shed child's leaf, on its record.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShedLeaf {
    /// Its leaf was killed whole (the leaf's own kill, never a walk of pids) and removed before the
    /// pressure step measured again: nothing it started runs on.
    Emptied,
    /// Its leaf could not be removed: something may still run in it.
    Left,
    /// It had no leaf. Its stop reached its pid and its process group only, so a descendant that
    /// left the group may outlive it.
    Absent,
    /// A kind a newer writer recorded.
    #[serde(other)]
    Unknown,
}

/// That a child was shed, and on what reading. Kinds and figures only, never a path.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct ShedRecord {
    /// The band the reading that planned it fell in.
    pub band: Band,
    /// Its `shed_order` position.
    pub rung: u32,
    /// Committed memory at the governing level, in bytes.
    pub committed_bytes: u64,
    /// The governing memory limit, in bytes.
    pub limit_bytes: u64,
    /// Who holds that limit.
    pub holder: LimitHolder,
    /// When the shed was asked, wall clock.
    pub at_epoch_ms: u64,
    /// BC4: what became of its leaf, once its death was seen; absent on a record taken before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<ShedLeaf>,
}

#[cfg(test)]
mod tests {
    fn held(band: Band, committed_bytes: u64) -> Option<super::HeldReading> {
        Some(super::HeldReading {
            band,
            committed_bytes,
            limit_bytes: 100,
        })
    }

    /// BC8: a band or a holder a newer writer recorded decodes as unknown, through JSON and
    /// dag-cbor alike.
    #[test]
    fn a_newer_band_or_holder_decodes_as_unknown_through_json_and_dag_cbor() {
        use super::{Band, LimitHolder, ShedRecord};
        #[derive(serde::Serialize)]
        struct Newer {
            band: &'static str,
            rung: u32,
            committed_bytes: u64,
            limit_bytes: u64,
            holder: &'static str,
            at_epoch_ms: u64,
        }
        let newer = Newer {
            band: "severe",
            rung: 0,
            committed_bytes: 1,
            limit_bytes: 2,
            holder: "hypervisor",
            at_epoch_ms: 3,
        };
        let json = serde_json::to_vec(&newer).unwrap();
        let cbor = serde_ipld_dagcbor::to_vec(&newer).unwrap();
        for record in [
            serde_json::from_slice::<ShedRecord>(&json).unwrap(),
            serde_ipld_dagcbor::from_slice::<ShedRecord>(&cbor).unwrap(),
        ] {
            assert_eq!(record.band, Band::Unknown);
            assert_eq!(record.holder, LimitHolder::Unknown);
            assert_eq!(record.leaf, None);
        }
    }

    /// BC3: a band sheds only once it holds on two consecutive readings; below or unknown resets.
    #[test]
    fn a_band_sheds_only_once_it_holds_on_two_consecutive_readings() {
        use super::{Band, BandHold, READINGS_TO_SHED};
        assert_eq!(READINGS_TO_SHED, 2);
        // High then below: nothing.
        let mut hold = BandHold::default();
        assert_eq!(hold.observe(held(Band::High, 85)), None);
        assert_eq!(hold.observe(held(Band::Below, 10)), None);
        // High, high: high, carrying both readings, the second last.
        let mut hold = BandHold::default();
        assert_eq!(hold.observe(held(Band::High, 85)), None);
        assert_eq!(hold.observe(held(Band::High, 90)), Some(Band::High));
        let figures: Vec<u64> = hold.readings().iter().map(|r| r.committed_bytes).collect();
        assert_eq!(figures, vec![85, 90]);
        // High, unknown, high: nothing; the unknown reading reset the count.
        let mut hold = BandHold::default();
        assert_eq!(hold.observe(held(Band::High, 85)), None);
        assert_eq!(hold.observe(None), None);
        assert_eq!(hold.observe(held(Band::High, 85)), None);
        // Hard then high holds high (the lower); a third reading at hard holds hard.
        let mut hold = BandHold::default();
        assert_eq!(hold.observe(held(Band::Hard, 95)), None);
        assert_eq!(hold.observe(held(Band::High, 85)), Some(Band::High));
        assert_eq!(hold.observe(held(Band::Hard, 95)), Some(Band::High));
        assert_eq!(hold.observe(held(Band::Hard, 96)), Some(Band::Hard));
        // Soft keeps the count but never sheds: soft then high holds soft.
        let mut hold = BandHold::default();
        assert_eq!(hold.observe(held(Band::Soft, 75)), None);
        assert_eq!(hold.observe(held(Band::High, 85)), Some(Band::Soft));
    }

    use super::*;
    use crate::limits::{Knob, Level, Unseen};

    const MIB: u64 = 1 << 20;

    fn envelope(protected: &[&str], shed_order: &[&str]) -> RuntimeEnvelope {
        RuntimeEnvelope {
            protected: protected.iter().map(|name| name.to_string()).collect(),
            shed_order: shed_order.iter().map(|name| name.to_string()).collect(),
            ..RuntimeEnvelope::default()
        }
    }

    fn running(children: &[(&str, u32, u64)]) -> Vec<ShedCandidate> {
        children
            .iter()
            .map(|(name, pid, started)| ShedCandidate {
                name: name.to_string(),
                pid: *pid,
                started_at_epoch_ms: *started,
            })
            .collect()
    }

    fn names(plan: &[PlannedShed]) -> Vec<(&str, u32)> {
        plan.iter()
            .map(|shed| (shed.name.as_str(), shed.rung))
            .collect()
    }

    fn governed(value: u64, enforcer: Enforcer) -> Governed<u64> {
        Governed {
            value,
            at: Level::Boundary(0),
            enforcer,
            knob: Knob::MemoryMax,
            incomplete: false,
            unseen: Unseen::default(),
        }
    }

    #[test]
    fn bands_default_to_ram_guards_70_80_88_and_take_the_manifests_graded() {
        let bands = ShedBands::from_envelope(&RuntimeEnvelope::default());
        assert_eq!(
            (bands.soft_pct, bands.high_pct, bands.hard_pct),
            (70, 80, 88)
        );

        let mut declared = RuntimeEnvelope::default();
        declared.graded = Some(Bands {
            soft_pct: 50,
            high_pct: 60,
            hard_pct: 95,
        });
        let bands = ShedBands::from_envelope(&declared);
        assert_eq!(
            (bands.soft_pct, bands.high_pct, bands.hard_pct),
            (50, 60, 95)
        );
        assert_eq!(band_for(&bands, 59 * MIB, 100 * MIB), Band::Soft);
        assert_eq!(band_for(&bands, 60 * MIB, 100 * MIB), Band::High);
        assert_eq!(band_for(&bands, 95 * MIB, 100 * MIB), Band::Hard);
    }

    #[test]
    fn bands_are_in_order_when_soft_is_below_high_is_below_hard_at_most_100() {
        for (soft, high, hard) in [
            (80, 70, 88),
            (70, 80, 80),
            (70, 70, 88),
            (70, 80, 101),
            (0, 80, 88),
        ] {
            assert!(
                !bands_in_order(&Bands {
                    soft_pct: soft,
                    high_pct: high,
                    hard_pct: hard
                }),
                "{soft}/{high}/{hard}"
            );
        }
        assert!(bands_in_order(&Bands {
            soft_pct: 70,
            high_pct: 85,
            hard_pct: 100
        }));
        assert!(bands_in_order(&DEFAULT_BANDS));
    }

    #[test]
    fn soft_is_advisory_and_sheds_nothing() {
        let bands = ShedBands::default();
        assert_eq!(band_for(&bands, 69 * MIB, 100 * MIB), Band::Below);
        assert_eq!(band_for(&bands, 70 * MIB, 100 * MIB), Band::Soft);
        assert_eq!(band_for(&bands, 80 * MIB - 1, 100 * MIB), Band::Soft);
        let envelope = envelope(&[], &["a", "b"]);
        let running = running(&[("a", 1, 10), ("b", 2, 20)]);
        assert!(shed_plan(&envelope, Band::Soft, &running).is_empty());
        assert!(shed_plan(&envelope, Band::Below, &running).is_empty());
        assert!(shed_plan(&envelope, Band::Unknown, &running).is_empty());
        assert!(!keep_shedding(Band::Soft, 0));
    }

    #[test]
    fn high_sheds_only_the_first_rung_and_hard_walks_every_rung() {
        let bands = ShedBands::default();
        assert_eq!(band_for(&bands, 80 * MIB, 100 * MIB), Band::High);
        assert_eq!(band_for(&bands, 88 * MIB, 100 * MIB), Band::Hard);
        // Exact at the margin for figures u64 multiplication would overflow.
        assert_eq!(
            band_for(&bands, u64::MAX / 10 * 8, u64::MAX / 10 * 10),
            Band::High
        );

        let envelope = envelope(&["keeper"], &["a", "b", "c"]);
        let running = running(&[("a", 1, 10), ("b", 2, 20), ("c", 3, 30), ("keeper", 4, 40)]);
        assert_eq!(
            names(&shed_plan(&envelope, Band::High, &running)),
            [("a", 0)]
        );
        assert_eq!(
            names(&shed_plan(&envelope, Band::Hard, &running)),
            [("a", 0), ("b", 1), ("c", 2)]
        );
        // A first rung with nothing running leaves High with nothing to shed.
        let without_a = running[1..].to_vec();
        assert!(shed_plan(&envelope, Band::High, &without_a).is_empty());
    }

    #[test]
    fn within_a_rung_the_newest_start_is_shed_first() {
        // shed_plan is pure and orders whatever it is given: a rung is one name, and instances of
        // it go newest first with each pid. A run never gives it two (the board holds one running
        // instance per name); this pins the order the plan would give.
        let envelope = envelope(&[], &["a", "b"]);
        let running = running(&[("b", 9, 900), ("a", 1, 100), ("a", 2, 200)]);
        let plan = shed_plan(&envelope, Band::Hard, &running);
        let order: Vec<(&str, u32)> = plan.iter().map(|s| (s.name.as_str(), s.pid)).collect();
        assert_eq!(order, [("a", 2), ("a", 1), ("b", 9)]);
    }

    #[test]
    fn a_protected_child_is_never_planned() {
        // Validation refuses a name in both lists; the plan still never sheds a protected one.
        let envelope = envelope(&["keeper"], &["keeper", "a"]);
        let running = running(&[("keeper", 1, 10), ("a", 2, 20)]);
        assert_eq!(
            names(&shed_plan(&envelope, Band::Hard, &running)),
            [("a", 1)]
        );
        assert!(shed_plan(&envelope, Band::High, &running).is_empty());
    }

    #[test]
    fn a_child_in_neither_list_is_never_planned() {
        let envelope = envelope(&["keeper"], &["a"]);
        let running = running(&[("bystander", 1, 999), ("keeper", 2, 10), ("a", 3, 20)]);
        let plan = shed_plan(&envelope, Band::Hard, &running);
        assert_eq!(names(&plan), [("a", 0)]);
    }

    #[test]
    fn at_most_three_per_tick_and_shedding_stops_once_below_high() {
        assert_eq!(SHEDS_PER_TICK, 3);
        assert!(keep_shedding(Band::Hard, 0));
        assert!(keep_shedding(Band::Hard, 2));
        assert!(!keep_shedding(Band::Hard, 3));
        assert!(keep_shedding(Band::High, 1));
        assert!(!keep_shedding(Band::Soft, 1));
        assert!(!keep_shedding(Band::Below, 0));
        assert!(!keep_shedding(Band::Unknown, 0));
    }

    #[test]
    fn an_unknown_limit_or_unknown_use_sheds_nothing_and_says_so() {
        let limit = governed(512 * MIB, Enforcer::ServiceManager);
        assert_eq!(
            pressure(None, Some(100 * MIB)),
            Pressure::Unknown(PressureUnknown::NoGoverningLimit)
        );
        assert_eq!(
            pressure(Some(&governed(0, Enforcer::Machine)), Some(1)),
            Pressure::Unknown(PressureUnknown::NoGoverningLimit)
        );
        assert_eq!(
            pressure(Some(&limit), None),
            Pressure::Unknown(PressureUnknown::CommittedUnreadable)
        );
        assert_eq!(
            pressure(Some(&limit), Some(450 * MIB)),
            Pressure::Known {
                committed_bytes: 450 * MIB,
                limit_bytes: 512 * MIB,
                holder: LimitHolder::ServiceManager,
            }
        );
    }

    /// BC1: a governing limit the chain marks incomplete (a hidden boundary may hold a tighter
    /// one) gives unknown pressure, whatever the committed reading: a figure divided by a limit
    /// that may not govern is not a reading.
    #[test]
    fn an_incomplete_governing_limit_is_unknown_pressure() {
        let mut hidden = governed(64 * 1024 * MIB, Enforcer::Machine);
        hidden.at = Level::Machine;
        hidden.incomplete = true;
        hidden.unseen.hidden_ancestors = true;
        assert_eq!(
            pressure(Some(&hidden), Some(60 * 1024 * MIB)),
            Pressure::Unknown(PressureUnknown::HiddenLimit)
        );
        // Checked before the committed reading, so its own reason is the one said.
        assert_eq!(
            pressure(Some(&hidden), None),
            Pressure::Unknown(PressureUnknown::HiddenLimit)
        );
        let mut pod = governed(8 * 1024 * MIB, Enforcer::ClusterAgent);
        pod.incomplete = true;
        pod.unseen.hidden_ancestors = true;
        assert_eq!(
            pressure(Some(&pod), Some(MIB)),
            Pressure::Unknown(PressureUnknown::HiddenLimit)
        );
        // A complete chain governed at a pod level is a known reading at that level.
        let complete = governed(8 * 1024 * MIB, Enforcer::ClusterAgent);
        assert!(matches!(
            pressure(Some(&complete), Some(MIB)),
            Pressure::Known { .. }
        ));
    }

    #[test]
    fn committed_is_anon_kernel_shmem_unevictable_and_a_stat_without_them_is_unknown() {
        let stat = "anon 1000\nfile 99999\nkernel 200\nkernel_stack 7\nshmem 30\n\
                    inactive_file 5000\nunevictable 4\n";
        assert_eq!(committed_memory(stat), Some(1234));
        // `kernel_stack` is not `kernel`; a stat without `kernel` is unknown, not 1034.
        let no_kernel = "anon 1000\nkernel_stack 7\nshmem 30\nunevictable 4\n";
        assert_eq!(committed_memory(no_kernel), None);
        assert_eq!(committed_memory(""), None);
        assert_eq!(
            committed_memory("anon x\nkernel 1\nshmem 1\nunevictable 1\n"),
            None
        );
        assert_eq!(
            committed_memory(&format!(
                "anon {}\nkernel 1\nshmem 0\nunevictable 0\n",
                u64::MAX
            )),
            None,
            "an overflowing sum is unknown, never wrapped"
        );
    }

    #[test]
    fn a_shed_record_round_trips_and_carries_no_path() {
        let record = ShedRecord {
            band: Band::Hard,
            rung: 1,
            committed_bytes: 460 * MIB,
            limit_bytes: 512 * MIB,
            holder: LimitHolder::ServiceManager,
            at_epoch_ms: 1_700_000_000_000,
            leaf: None,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert!(!json.contains('/'), "{json}");
        assert_eq!(serde_json::from_str::<ShedRecord>(&json).unwrap(), record);
        let cbor = serde_ipld_dagcbor::to_vec(&record).unwrap();
        assert_eq!(
            serde_ipld_dagcbor::from_slice::<ShedRecord>(&cbor).unwrap(),
            record
        );
        // A newer writer's kinds read as unknown, never as an unreadable record.
        let newer = json
            .replace("\"hard\"", "\"brownout\"")
            .replace("\"service_manager\"", "\"hypervisor\"");
        let read: ShedRecord = serde_json::from_str(&newer).unwrap();
        assert_eq!(
            (read.band, read.holder),
            (Band::Unknown, LimitHolder::Unknown)
        );
    }

    #[test]
    fn no_shed_when_the_governing_memory_limit_is_unknown() {
        // The supervisor plans only on a known reading; an unknown one has no band at all.
        let reading = pressure(None, Some(u64::MAX));
        assert!(matches!(reading, Pressure::Unknown(_)));
        assert_eq!(band_of(&ShedBands::default(), &reading), None);
        let known = pressure(Some(&governed(100, Enforcer::Machine)), Some(90));
        assert_eq!(band_of(&ShedBands::default(), &known), Some(Band::Hard));
    }
}
