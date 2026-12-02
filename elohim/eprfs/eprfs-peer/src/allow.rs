//! The crossing allow-list: which of a device's flow events may enter its channel tree, and so
//! reach the person's other devices (spec §3.3).
//!
//! Default deny. An event crosses only when it names exactly one measure on the list and exactly
//! one kind (`reason:<kind>`) listed for that measure, and was authored on this device: an event
//! folded from another device carries a [`VIA_SLOT`] and never re-crosses. Recall sessions,
//! private memory, session transcripts and anything else not listed never cross. Nothing here
//! reads the process environment: the `env:<k>=<v>` slots an event carries are the berth
//! record's own fields, written by `epr flow note --env`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use elohim_epr_rea::FlowEvent;
use serde::Serialize;
use serde_json::Value;

use crate::error::PeerError;

/// The slot a folded event carries naming the device it was folded from: `via:<did:key>`.
pub const VIA_SLOT: &str = "via:";

/// The slot naming a crossing record's measure: `measure:<id@version>`.
pub const MEASURE_SLOT: &str = "measure:";
/// The slot naming a crossing record's kind within its measure: `reason:<kind>`.
pub const KIND_SLOT: &str = "reason:";

/// `classifiedAs` is tag first, subject second; the prefixed slots follow (epr-rea
/// `FlowEvent::classified_as`). A subject is never read as a slot.
const FIRST_SLOT: usize = 2;

/// The measures and kinds that cross: `berth.channel.crosses` in `pool-policy.json`, shaped
/// `{"<measure>": ["<kind>", …]}`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossingAllowList {
    crosses: BTreeMap<String, BTreeSet<String>>,
}

impl CrossingAllowList {
    /// The list's place in `pool-policy.json`.
    pub const POLICY_KEYS: [&'static str; 3] = ["berth", "channel", "crosses"];

    /// A list from `(measure, kinds)` pairs.
    pub fn new<M, K>(crosses: impl IntoIterator<Item = (M, K)>) -> CrossingAllowList
    where
        M: Into<String>,
        K: IntoIterator,
        K::Item: Into<String>,
    {
        CrossingAllowList {
            crosses: crosses
                .into_iter()
                .map(|(measure, kinds)| {
                    (measure.into(), kinds.into_iter().map(Into::into).collect())
                })
                .collect(),
        }
    }

    /// The list a parsed `pool-policy.json` declares. A policy with no `berth.channel.crosses`
    /// declares an empty list, which lets nothing cross.
    ///
    /// # Errors
    ///
    /// [`PeerError::Policy`] when `crosses` is present but is not an object of string arrays.
    pub fn from_policy(policy: &Value) -> Result<CrossingAllowList, PeerError> {
        Self::read(policy, Path::new("pool-policy.json"))
    }

    /// The list `path` (a `pool-policy.json`) declares.
    ///
    /// # Errors
    ///
    /// [`PeerError::Policy`] when the file cannot be read, is not JSON, or its list is malformed.
    pub fn from_policy_file(path: &Path) -> Result<CrossingAllowList, PeerError> {
        let invalid = |reason: String| PeerError::Policy {
            path: path.to_path_buf(),
            reason,
        };
        let text = std::fs::read_to_string(path).map_err(|e| invalid(e.to_string()))?;
        let policy: Value = serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
        Self::read(&policy, path)
    }

    fn read(policy: &Value, path: &Path) -> Result<CrossingAllowList, PeerError> {
        let invalid = |reason: &str| PeerError::Policy {
            path: PathBuf::from(path),
            reason: format!("{}: {reason}", Self::POLICY_KEYS.join(".")),
        };
        let Some(crosses) = Self::POLICY_KEYS
            .iter()
            .try_fold(policy, |value, key| value.get(key))
        else {
            return Ok(CrossingAllowList::default());
        };
        let crosses = crosses
            .as_object()
            .ok_or_else(|| invalid("not an object of measure -> [kind]"))?;
        let mut list = BTreeMap::new();
        for (measure, kinds) in crosses {
            let kinds = kinds
                .as_array()
                .ok_or_else(|| invalid("a measure's kinds are not an array"))?
                .iter()
                .map(|kind| kind.as_str().map(str::to_string))
                .collect::<Option<BTreeSet<String>>>()
                .ok_or_else(|| invalid("a kind is not a string"))?;
            list.insert(measure.clone(), kinds);
        }
        Ok(CrossingAllowList { crosses: list })
    }

    /// Whether nothing crosses.
    pub fn is_empty(&self) -> bool {
        self.crosses.values().all(BTreeSet::is_empty)
    }

    /// Whether `event` may enter this device's channel tree (or be folded from another's).
    pub fn admits(&self, event: &FlowEvent) -> bool {
        if via_device(event).is_some() {
            return false;
        }
        let Some((measure, kind)) = crossing_kind(event) else {
            return false;
        };
        // A main checkout can be the served store. Its berth audit includes process-bound
        // grants even when cargo is device-local. Keep those records on their authoring device.
        if measure == crate::BERTH_EVENTS_MEASURE && carries_grant_holder(event) {
            return false;
        }
        self.crosses
            .get(measure)
            .is_some_and(|kinds| kinds.contains(kind))
    }

    /// The records this device authored under a measure in `intended` that this list does not
    /// admit, counted per measure and kind. `intended` names measures a record carries only
    /// because its writer asked for it to cross, so each row is a crossing the loaded policy
    /// silently withholds (a policy file behind the code that writes the record reads this way).
    /// Events folded from another device, and events with no single measure and kind, are not
    /// counted: they were never this device's to cross.
    pub fn withheld<'e>(
        &self,
        events: impl IntoIterator<Item = &'e FlowEvent>,
        intended: &[&str],
    ) -> Vec<WithheldCrossing> {
        let mut counts: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        for event in events {
            if via_device(event).is_some() || self.admits(event) {
                continue;
            }
            let (Some(measure), Some(kind)) = (
                single_slot(event, MEASURE_SLOT),
                single_slot(event, KIND_SLOT),
            ) else {
                continue;
            };
            if intended.contains(&measure) {
                *counts.entry((measure, kind)).or_default() += 1;
            }
        }
        counts
            .into_iter()
            .map(|((measure, kind), events)| WithheldCrossing {
                measure: measure.to_owned(),
                kind: kind.to_owned(),
                events,
            })
            .collect()
    }

    /// The ordered crossing map used to encode the rules digest.
    pub(crate) fn crosses(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.crosses
    }
}

/// Older berth writers named displaced holders on takeovers, overrides and forced releases.
fn carries_grant_holder(event: &FlowEvent) -> bool {
    if slots(event).any(|slot| slot == "env:holder_kind=grant") {
        return true;
    }
    slots(event).any(|slot| slot == "env:resource=cargo")
        && slots(event)
            .filter_map(|slot| {
                slot.strip_prefix("env:holder=")
                    .or_else(|| slot.strip_prefix("env:took_over_from="))
                    .or_else(|| slot.strip_prefix("env:forced_from="))
            })
            .flat_map(|holders| holders.split(','))
            .any(|holder| holder.starts_with("grant:"))
}

/// The event's single crossing measure and kind, when both are well formed.
pub(crate) fn crossing_kind(event: &FlowEvent) -> Option<(&str, &str)> {
    Some((
        single_slot(event, MEASURE_SLOT)?,
        single_slot(event, KIND_SLOT)?,
    ))
}

/// Records of one measure and kind that this device wrote to cross and its loaded allow-list
/// withholds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WithheldCrossing {
    pub measure: String,
    pub kind: String,
    /// How many of this device's own records are withheld.
    pub events: u64,
}

/// The device an event was folded from, when it carries a [`VIA_SLOT`].
pub fn via_device(event: &FlowEvent) -> Option<&str> {
    slots(event).find_map(|slot| slot.strip_prefix(VIA_SLOT))
}

/// The prefixed classification slots after an event's tag and subject.
pub fn slots(event: &FlowEvent) -> impl Iterator<Item = &str> {
    event
        .classified_as
        .iter()
        .skip(FIRST_SLOT)
        .map(String::as_str)
}

/// The value of the one slot with `prefix`; `None` when there is none or more than one.
pub(crate) fn single_slot<'e>(event: &'e FlowEvent, prefix: &str) -> Option<&'e str> {
    let mut values = slots(event).filter_map(|slot| slot.strip_prefix(prefix));
    match (values.next(), values.next()) {
        (Some(value), None) => Some(value),
        _ => None,
    }
}
