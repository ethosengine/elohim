//! The crossing allow-list: which of a device's flow events may enter its channel tree, and so
//! reach the person's other devices (spec §3.3).
//!
//! Default deny, except for the stop on peer landing ([`LANDING_STOP_KINDS`]), which no policy
//! can withhold. Any other event crosses only when it names exactly one measure on the list and
//! exactly one kind (`reason:<kind>`) listed for that measure. No event crosses unless it was
//! authored on this device: one folded from another device carries a [`VIA_SLOT`] and never re-crosses. Recall sessions,
//! private memory, session transcripts and anything else not listed never cross. Nothing here
//! reads the process environment: the `env:<k>=<v>` slots an event carries are the berth
//! record's own fields, written by `epr flow note --env`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elohim_epr_rea::FlowEvent;
use serde::Serialize;
use serde_json::Value;

use crate::error::PeerError;
use crate::shape::{ShapeRegistry, ShapeValidator};

/// The slot a folded event carries naming the device it was folded from: `via:<did:key>`.
pub const VIA_SLOT: &str = "via:";

/// The slot naming a crossing record's measure: `measure:<id@version>`.
pub const MEASURE_SLOT: &str = "measure:";
/// The slot naming a crossing record's kind within its measure: `reason:<kind>`.
pub const KIND_SLOT: &str = "reason:";

/// The measure of the landing plane, which the stop belongs to.
pub const LANDING_MEASURE: &str = "dev-landing@1";
/// The kinds of [`LANDING_MEASURE`] that cross whatever the policy says: a stop on peer landing,
/// the act that lifts one stop, and the end of one grant. The vocabulary that narrows can never be
/// narrowed (steward-space landing plane design, floor 4), so a policy file that drops these kinds,
/// lists the measure as shaped, or predates them still lets a stop through.
pub const LANDING_STOP_KINDS: [&str; 3] = ["halt", "unhalt", "grant-end"];

/// `classifiedAs` is tag first, subject second; the prefixed slots follow (epr-rea
/// `FlowEvent::classified_as`). A subject is never read as a slot.
const FIRST_SLOT: usize = 2;

/// The measures and kinds that cross: `berth.channel.crosses` in `pool-policy.json`, shaped
/// `{"<measure>": ["<kind>", …]}`, and the shaped measures of `berth.channel.shaped`, shaped
/// `{"<measure>": {"kinds": ["<kind>", …], "shape": "<shape>"}}` (station-records-cross design
/// §4). Every list carries the shape registry it was built with: there is no list without one.
#[derive(Clone)]
pub struct CrossingAllowList {
    crosses: BTreeMap<String, BTreeSet<String>>,
    shaped: BTreeMap<String, ShapedMeasure>,
    /// Measures of [`SHAPED_ONLY`](crate::SHAPED_ONLY) listed under the legacy key, refused there.
    legacy_refused: BTreeSet<String>,
    registry: ShapeRegistry,
}

/// One shaped measure: its kinds, the shape that validates it, and that shape's validator when
/// the registry holds it.
#[derive(Clone)]
struct ShapedMeasure {
    kinds: BTreeSet<String>,
    shape: String,
    validator: Option<Arc<ShapeValidator>>,
}

impl PartialEq for CrossingAllowList {
    fn eq(&self, other: &CrossingAllowList) -> bool {
        self.crosses == other.crosses
            && self.legacy_refused == other.legacy_refused
            && self.shaped_canonical() == other.shaped_canonical()
    }
}

impl Eq for CrossingAllowList {}

impl fmt::Debug for CrossingAllowList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrossingAllowList")
            .field("crosses", &self.crosses)
            .field("shaped", &self.shaped_canonical())
            .field("legacy_refused", &self.legacy_refused)
            .field("registry", &self.registry)
            .finish()
    }
}

/// A shaped measure in the rules digest: its kinds and the registered shape's name, `None` when
/// the shape is named but not registered (it admits nothing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ShapedCanonical {
    kinds: BTreeSet<String>,
    shape: String,
    registered: bool,
}

impl CrossingAllowList {
    /// The legacy list's place in `pool-policy.json`.
    pub const POLICY_KEYS: [&'static str; 3] = ["berth", "channel", "crosses"];
    /// The shaped list's place in `pool-policy.json`.
    pub const SHAPED_POLICY_KEYS: [&'static str; 3] = ["berth", "channel", "shaped"];

    /// A list from `(measure, kinds)` pairs under the legacy key, with `shapes` for any shaped
    /// measure added later ([`Self::with_shaped`]). A measure of
    /// [`SHAPED_ONLY`](crate::SHAPED_ONLY) among the pairs is refused, whatever `shapes` holds.
    pub fn new<M, K>(
        crosses: impl IntoIterator<Item = (M, K)>,
        shapes: &ShapeRegistry,
    ) -> CrossingAllowList
    where
        M: Into<String>,
        K: IntoIterator,
        K::Item: Into<String>,
    {
        let mut list = CrossingAllowList::empty(shapes);
        for (measure, kinds) in crosses {
            list.insert_legacy(measure.into(), kinds.into_iter().map(Into::into).collect());
        }
        list
    }

    /// A list that lets nothing cross, under `shapes`.
    pub(crate) fn empty(shapes: &ShapeRegistry) -> CrossingAllowList {
        CrossingAllowList {
            crosses: BTreeMap::new(),
            shaped: BTreeMap::new(),
            legacy_refused: BTreeSet::new(),
            registry: shapes.clone(),
        }
    }

    fn insert_legacy(&mut self, measure: String, kinds: BTreeSet<String>) {
        if crate::shape::is_shaped_only(&measure) {
            self.legacy_refused.insert(measure);
        } else {
            self.crosses.insert(measure, kinds);
        }
    }

    /// A daemon may skip computing a private projection entirely unless its
    /// own shape and at least one kind are enabled. Each event still needs admits.
    #[must_use]
    pub fn shape_enabled(&self, measure: &str) -> bool {
        self.shaped
            .get(measure)
            .is_some_and(|s| s.validator.is_some() && !s.kinds.is_empty())
    }

    /// Whether this kind has a registered validator and is in the shaped
    /// policy. A particular event must still pass `admits`.
    #[must_use]
    pub fn shaped_kind_enabled(&self, measure: &str, kind: &str) -> bool {
        self.shaped
            .get(measure)
            .is_some_and(|s| s.validator.is_some() && s.kinds.contains(kind))
    }

    /// This list with `measure` crossing shaped: its `kinds` cross only when the event holds the
    /// `shape` this list's registry validates. A shape the registry does not hold admits nothing.
    #[must_use]
    pub fn with_shaped<K>(mut self, measure: &str, kinds: K, shape: &str) -> CrossingAllowList
    where
        K: IntoIterator,
        K::Item: Into<String>,
    {
        self.crosses.remove(measure);
        self.legacy_refused.remove(measure);
        // A reserved measure is checked only by its designated validator: another registered
        // shape named for it leaves it without one, so none of it crosses.
        let designated = crate::shape::designated_shape(measure).is_none_or(|d| d == shape);
        self.shaped.insert(
            measure.to_string(),
            ShapedMeasure {
                kinds: kinds.into_iter().map(Into::into).collect(),
                shape: shape.to_string(),
                validator: designated
                    .then(|| self.registry.get(shape).cloned())
                    .flatten(),
            },
        );
        self
    }

    /// The list a parsed `pool-policy.json` declares, its shaped measures validated by `shapes`.
    /// A policy with neither `berth.channel.crosses` nor `berth.channel.shaped` declares an empty
    /// list, which lets nothing cross.
    ///
    /// # Errors
    ///
    /// [`PeerError::Policy`] when either key is present but malformed.
    pub fn from_policy(
        policy: &Value,
        shapes: &ShapeRegistry,
    ) -> Result<CrossingAllowList, PeerError> {
        Self::read(policy, Path::new("pool-policy.json"), shapes)
    }

    /// The list `path` (a `pool-policy.json`) declares, its shaped measures validated by `shapes`.
    ///
    /// # Errors
    ///
    /// [`PeerError::Policy`] when the file cannot be read, is not JSON, or its list is malformed.
    pub fn from_policy_file(
        path: &Path,
        shapes: &ShapeRegistry,
    ) -> Result<CrossingAllowList, PeerError> {
        let invalid = |reason: String| PeerError::Policy {
            path: path.to_path_buf(),
            reason,
        };
        let text = std::fs::read_to_string(path).map_err(|e| invalid(e.to_string()))?;
        let policy: Value = serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
        Self::read(&policy, path, shapes)
    }

    fn read(
        policy: &Value,
        path: &Path,
        shapes: &ShapeRegistry,
    ) -> Result<CrossingAllowList, PeerError> {
        let invalid = |keys: &[&str], reason: &str| PeerError::Policy {
            path: PathBuf::from(path),
            reason: format!("{}: {reason}", keys.join(".")),
        };
        let mut list = CrossingAllowList::empty(shapes);
        if let Some(crosses) = Self::POLICY_KEYS
            .iter()
            .try_fold(policy, |value, key| value.get(key))
        {
            let crosses = crosses
                .as_object()
                .ok_or_else(|| invalid(&Self::POLICY_KEYS, "not an object of measure -> [kind]"))?;
            for (measure, kinds) in crosses {
                let kinds = string_set(kinds).ok_or_else(|| {
                    invalid(&Self::POLICY_KEYS, "a measure's kinds are not strings")
                })?;
                list.insert_legacy(measure.clone(), kinds);
            }
        }
        if let Some(shaped) = Self::SHAPED_POLICY_KEYS
            .iter()
            .try_fold(policy, |value, key| value.get(key))
        {
            let keys = Self::SHAPED_POLICY_KEYS;
            let shaped = shaped
                .as_object()
                .ok_or_else(|| invalid(&keys, "not an object of measure -> {kinds, shape}"))?;
            for (measure, entry) in shaped {
                let kinds = entry
                    .get("kinds")
                    .and_then(string_set)
                    .ok_or_else(|| invalid(&keys, "a shaped measure's kinds are not strings"))?;
                let shape = entry
                    .get("shape")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid(&keys, "a shaped measure names no shape"))?;
                list = list.with_shaped(measure, kinds, shape);
            }
        }
        Ok(list)
    }

    /// Whether the policy lets nothing cross. The [`LANDING_STOP_KINDS`] cross even then.
    pub fn is_empty(&self) -> bool {
        self.crosses.values().all(BTreeSet::is_empty)
            && self
                .shaped
                .values()
                .all(|shaped| shaped.kinds.is_empty() || shaped.validator.is_none())
    }

    /// The shaped measures whose shape is named but not registered, as `(measure, shape)`: none
    /// of each crosses, and the serve start line, `epr peer status` and `epr flow fold` say so.
    pub fn missing_shapes(&self) -> Vec<(String, String)> {
        self.shaped
            .iter()
            .filter(|(_, shaped)| shaped.validator.is_none())
            .map(|(measure, shaped)| (measure.clone(), shaped.shape.clone()))
            .collect()
    }

    /// The measures listed under the legacy `crosses` key that cross only shaped: refused there.
    pub fn legacy_refused(&self) -> &BTreeSet<String> {
        &self.legacy_refused
    }

    /// The registry this list was built with, so a reload builds the next one under the same.
    pub fn registry(&self) -> &ShapeRegistry {
        &self.registry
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
        // Before any policy branch: see [`LANDING_STOP_KINDS`].
        if is_landing_stop(event) {
            return true;
        }
        if let Some(shaped) = self.shaped.get(measure) {
            return shaped.kinds.contains(kind)
                && shaped
                    .validator
                    .as_ref()
                    .is_some_and(|validator| validator(event).is_ok());
        }
        if crate::shape::is_shaped_only(measure) {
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

    /// The shaped measures as the rules digest names them: kinds, shape, and whether the shape
    /// is registered (a registered shape's name joins the digest, design §4).
    pub(crate) fn shaped_canonical(&self) -> BTreeMap<String, ShapedCanonical> {
        self.shaped
            .iter()
            .map(|(measure, shaped)| {
                (
                    measure.clone(),
                    ShapedCanonical {
                        kinds: shaped.kinds.clone(),
                        shape: shaped.shape.clone(),
                        registered: shaped.validator.is_some(),
                    },
                )
            })
            .collect()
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

/// Restore the author's slots without treating a via: subject as metadata.
/// A single provenance slot may precede other metadata. Two are ambiguous.
pub(crate) fn without_via(mut event: FlowEvent) -> Option<FlowEvent> {
    let index = slots(&event).position(|slot| slot.starts_with(VIA_SLOT));
    if let Some(index) = index {
        event.classified_as.remove(FIRST_SLOT + index);
        if via_device(&event).is_some() {
            return None;
        }
    }
    Some(event)
}

/// Whether `event` is one of [`LANDING_STOP_KINDS`].
pub(crate) fn is_landing_stop(event: &FlowEvent) -> bool {
    crossing_kind(event).is_some_and(|(measure, kind)| {
        measure == LANDING_MEASURE && LANDING_STOP_KINDS.contains(&kind)
    })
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

/// A JSON array of strings as a set; `None` when it is not one.
fn string_set(value: &Value) -> Option<BTreeSet<String>> {
    value
        .as_array()?
        .iter()
        .map(|kind| kind.as_str().map(str::to_string))
        .collect()
}
