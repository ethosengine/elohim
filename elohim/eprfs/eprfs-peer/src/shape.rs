//! Shaped crossing measures (station-records-cross design §4).
//!
//! A shaped measure crosses only when its closed schema holds, and the schema is a validator the
//! binary registers: this crate names the measures that must be shaped ([`SHAPED_ONLY`]) and
//! carries the validators, and nothing more. The station semantics stay in `epr-cli`.
//!
//! A measure in [`SHAPED_ONLY`] never crosses under the legacy `berth.channel.crosses` key,
//! whatever the registry holds; under `berth.channel.shaped` it crosses only with its validator
//! registered, so a binary without the validator admits none of it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use elohim_epr_rea::FlowEvent;

/// The measures that cross only under `berth.channel.shaped`, with their validator registered.
pub const SHAPED_ONLY: [&str; 4] = [
    "meaning@1",
    "station-record@1",
    "station-record@2",
    "feedback-claim@1",
];

/// Whether `measure` crosses only shaped.
pub fn is_shaped_only(measure: &str) -> bool {
    SHAPED_ONLY.contains(&measure)
}

/// The one validator a [`SHAPED_ONLY`] measure may be checked by: the shape of its own name. A
/// policy naming any other registered shape for it admits none of it.
pub fn designated_shape(measure: &str) -> Option<&'static str> {
    SHAPED_ONLY
        .iter()
        .copied()
        .find(|reserved| *reserved == measure)
}

/// One shape's validator: `Ok` when the event holds the closed schema, else why not.
pub type ShapeValidator = dyn Fn(&FlowEvent) -> Result<(), String> + Send + Sync;

/// The shape validators a binary registers, by shape name.
#[derive(Clone, Default)]
pub struct ShapeRegistry {
    shapes: BTreeMap<String, Arc<ShapeValidator>>,
}

impl ShapeRegistry {
    /// A registry with no validator: a shaped measure admits nothing under it, and a measure in
    /// [`SHAPED_ONLY`] is still refused under the legacy key.
    pub fn none() -> ShapeRegistry {
        ShapeRegistry::default()
    }

    /// This registry with `validator` registered as `name`.
    #[must_use]
    pub fn with(
        mut self,
        name: impl Into<String>,
        validator: impl Fn(&FlowEvent) -> Result<(), String> + Send + Sync + 'static,
    ) -> ShapeRegistry {
        self.shapes.insert(name.into(), Arc::new(validator));
        self
    }

    /// The validator registered as `name`.
    pub fn get(&self, name: &str) -> Option<&Arc<ShapeValidator>> {
        self.shapes.get(name)
    }

    /// The registered shape names, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.shapes.keys().map(String::as_str)
    }
}

impl fmt::Debug for ShapeRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.shapes.keys()).finish()
    }
}
