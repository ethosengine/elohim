//! Native readers over explicitly bound, captured resources. No live store is opened.
use super::{
    declaration::{ArtifactReader, Declaration, NativeReader, Reading},
    invalid, Result,
};
use crate::flow::{self, acceptance::EvidenceResources, FlowError, FlowResult};
use cid::Cid;
use elohim_epr_rea::{ActorRecord, FlowRecord};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

pub struct Inputs<'a> {
    pub bytes: &'a BTreeMap<String, Vec<u8>>,
    pub files: &'a BTreeMap<String, Vec<String>>,
    pub flows: BTreeMap<String, Vec<(Cid, FlowRecord)>>,
    contacts: BTreeMap<String, Vec<flow::station_crossing::CrossedReading>>,
    pub actors: BTreeMap<Cid, String>,
    /// The session each captured actor claim scopes, for the station acceptance replay.
    pub actor_sessions: BTreeMap<Cid, String>,
    pub labels: flow::Labels,
    pub used: RefCell<BTreeSet<String>>,
    habits: BTreeMap<String, flow::registers::HabitEntry>,
    folds: BTreeMap<String, Vec<flow::report::Fold>>,
    /// The repository's station declarations at the captured commit: the same walk as the one
    /// lookup, over the recipe stages and held zones, so a collision anywhere in the repository is
    /// refused here too. Habits are validated against the captured habit declarations; a qualified
    /// `<gitlink-path>#<id>` needs that committed gitlink (station-identity design §5, P1d).
    declared: flow::stations::Declared,
    /// The captured paths `declared` was read from, retained with any reading that uses it.
    declared_inputs: Vec<String>,
}
impl<'a> Inputs<'a> {
    pub fn new(
        declaration: &Declaration,
        bytes: &'a BTreeMap<String, Vec<u8>>,
        files: &'a BTreeMap<String, Vec<String>>,
        stations: &StationCapture,
    ) -> Result<Self> {
        let mut input = Self {
            bytes,
            files,
            flows: BTreeMap::new(),
            contacts: BTreeMap::new(),
            actors: BTreeMap::new(),
            actor_sessions: BTreeMap::new(),
            labels: BTreeMap::new(),
            used: RefCell::new(BTreeSet::new()),
            habits: BTreeMap::new(),
            folds: BTreeMap::new(),
            declared: flow::stations::Declared::default(),
            declared_inputs: Vec::new(),
        };
        let mut crossings = BTreeMap::new();
        for (name, binding) in &declaration.sources {
            for path in &files[name] {
                if !matches!(
                    binding.reader,
                    ArtifactReader::Flows
                        | ArtifactReader::Actors
                        | ArtifactReader::Labels
                        | ArtifactReader::Habit
                ) {
                    continue;
                }
                let text = std::str::from_utf8(&bytes[path]).map_err(invalid)?;
                match binding.reader {
                    ArtifactReader::Flows => input.flows.entry(name.clone()).or_default().extend(
                        crate::flow::ledger_view::decode_with_crossings(
                            text,
                            crossings.entry(name.clone()).or_default(),
                        )
                        .map_err(invalid)?,
                    ),
                    ArtifactReader::Actors => {
                        for (cid, record) in
                            elohim_epr_rea::decode_actor_records(text).map_err(invalid)?
                        {
                            if let ActorRecord::Claim(claim) = record {
                                input.actor_sessions.insert(cid, claim.session);
                                input.actors.insert(cid, claim.claimed.0);
                            }
                        }
                    }
                    ArtifactReader::Habit => {
                        let mut habit =
                            flow::registers::parse_habit(std::path::Path::new(path), text)
                                .map_err(invalid)?;
                        habit.source = Some(path.clone());
                        input.habits.insert(path.clone(), habit);
                    }
                    ArtifactReader::Labels => {
                        let labels: flow::Labels = serde_json::from_str(text).map_err(invalid)?;
                        for (key, value) in labels {
                            if input.labels.insert(key, value).is_some() {
                                return Err(invalid("duplicate label binding"));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let (declared, declared_inputs) = captured_declarations(stations, &input.habits, bytes);
        for (name, envelopes) in crossings {
            let contacts =
                super::station_rollup::contacts(&input, &stations.root, &declared, &envelopes);
            input.contacts.insert(name, contacts);
        }
        input.declared = declared;
        input.declared_inputs = declared_inputs;
        input.folds = input
            .flows
            .iter()
            .map(|(name, records)| (name.clone(), flow::report::folds_from_records(records)))
            .collect();
        Ok(input)
    }
    pub fn read(
        &self,
        spec: &Reading,
        subject: &Value,
        path: &str,
        related: &[String],
    ) -> Result<Value> {
        let paths = &self.files[&spec.input];
        if paths.is_empty() {
            return unavailable(spec, "input binding unavailable");
        }
        if spec.reader == NativeReader::Habit {
            let selected: Vec<_> = paths
                .iter()
                .filter(|p| spec.relationship.is_none() || related.contains(p))
                .collect();
            if selected.is_empty() {
                return unavailable(spec, "no resolved habit relationship");
            }
            let habits: Vec<_> = selected.iter().map(|path| &self.habits[*path]).collect();
            return Ok(
                json!({"state":"available", "reader":"habit-v1", "inputs":selected, "value":habits}),
            );
        }
        let records = self
            .flows
            .get(&spec.input)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let text = self.read_text(path).map_err(invalid)?;
        let scope = flow::body_cid(&text);
        let mut rollup = Vec::new();
        let value = match spec.reader {
            NativeReader::Reconciliation => {
                // The stations the captured document declares, read from its captured bytes; a
                // station's records are scoped to its habit and would otherwise be invisible here.
                let declared = &self.declared;
                self.used
                    .borrow_mut()
                    .extend(self.declared_inputs.iter().cloned());
                let result = flow::reconciliation::reconcile_declared(
                    self,
                    &scope,
                    Some(path),
                    records,
                    &self.labels,
                    json!({"id":"native-acceptance-reconciliation", "version":"acceptance-reconciliation-v1", "source_cid": eprfs_core::BlobCid::compute_raw(concat!(include_str!("../flow/reconciliation.rs"), include_str!("../flow/acceptance.rs"), include_str!("../flow/stations.rs"), include_str!("../flow/gaps.rs")).as_bytes()).to_string()}),
                    Some(declared),
                );
                if result.assertions.is_empty() && result.historical_candidates.is_empty() {
                    if let Some(reason) = &result.stations_unavailable {
                        return unavailable(
                            spec,
                            &format!("no structured workflow evidence for this source version; station state unavailable: {reason}"),
                        );
                    }
                    // A refused declaration is a diagnostic, never silence: it survives here.
                    if !result.collisions.is_empty() || !result.unplaced.is_empty() {
                        let diagnostic = json!({
                            "collisions": result.collisions,
                            "unplaced": result.unplaced,
                        });
                        if spec.required {
                            return Err(invalid(format!(
                                "required reading unavailable: no structured workflow evidence \
                                 for this source version; {diagnostic}"
                            )));
                        }
                        return Ok(json!({
                            "state":"unavailable",
                            "reader":spec.reader,
                            "reason":"no structured workflow evidence for this source version",
                            "collisions": result.collisions,
                            "unplaced": result.unplaced,
                        }));
                    }
                    return unavailable(
                        spec,
                        "no structured workflow evidence for this source version",
                    );
                }
                rollup = super::station_rollup::rows(
                    &result,
                    self.contacts
                        .get(&spec.input)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                );
                serde_json::to_value(result).map_err(invalid)?
            }
            NativeReader::Notes => {
                let notes = flow::read::notes_on(records, &scope, 1000);
                if notes.is_empty() {
                    return unavailable(spec, "no structured notes for this source version");
                }
                serde_json::to_value(notes).map_err(invalid)?
            }
            NativeReader::Measurements => {
                let key = if let Some(field) = &spec.subject_field {
                    subject.get(field).and_then(Value::as_str).ok_or_else(|| {
                        invalid(format!("missing measurement subject field: {field}"))
                    })?
                } else {
                    path
                };
                let folds: Vec<_> = self
                    .folds
                    .get(&spec.input)
                    .into_iter()
                    .flatten()
                    .filter(|f| {
                        f.subject == key
                            && spec
                                .measure
                                .as_ref()
                                .is_none_or(|m| f.measure.to_string() == *m)
                    })
                    .collect();
                if folds.is_empty() {
                    return unavailable(spec, "no structured measurements for this subject");
                }
                serde_json::to_value(folds).map_err(invalid)?
            }
            NativeReader::Habit => unreachable!(),
        };
        let mut reading =
            json!({"state":"available", "reader":spec.reader, "inputs":paths, "value":value});
        if !rollup.is_empty() {
            reading["stationRollup"] = Value::Array(rollup);
        }
        Ok(reading)
    }
}
impl EvidenceResources for Inputs<'_> {
    fn read_text(&self, path: &str) -> FlowResult<String> {
        self.used.borrow_mut().insert(path.into());
        self.bytes
            .get(path)
            .and_then(|b| String::from_utf8(b.clone()).ok())
            .ok_or_else(|| {
                FlowError::InvalidArguments(format!("supporting resource not captured: {path}"))
            })
    }
    fn actor_identity(&self, id: &Cid) -> FlowResult<String> {
        self.actors
            .get(id)
            .cloned()
            .ok_or_else(|| FlowError::InvalidArguments(format!("actor claim unavailable: {id}")))
    }
    fn actor_session(&self, id: &Cid) -> FlowResult<String> {
        self.actor_sessions.get(id).cloned().ok_or_else(|| {
            FlowError::InvalidArguments(format!("actor claim session unavailable: {id}"))
        })
    }
}
/// The repository's station declaration set, captured at the view's commit (P1d, review #3).
pub struct StationCapture {
    /// The checkout the set was walked from; a qualified habit's gitlink is proved against it.
    pub root: std::path::PathBuf,
    /// Every recipe-stage and held-zone document with its captured text, or why the set could not
    /// be read. Unread, no station is decided and no claim is attached to one.
    pub documents: std::result::Result<Vec<(String, String)>, String>,
    /// The captured recipe registry the walk read, retained with any reading that uses the set.
    pub registry: Option<String>,
    /// Every path the walk named, text or not, for the membership check at verification.
    pub walked: Vec<String>,
}

impl StationCapture {
    /// No station set: the view decides no station.
    #[cfg(test)]
    pub fn unavailable(root: &std::path::Path, reason: &str) -> Self {
        Self {
            root: root.to_path_buf(),
            documents: Err(reason.to_string()),
            registry: None,
            walked: Vec::new(),
        }
    }
}

/// The repository-relative path of the recipe registry the walk reads.
fn registry_path(root: &std::path::Path) -> String {
    flow::rel_to_root(root, &flow::default_recipes(root))
}

/// The station documents the one lookup would walk, named by the captured registry.
fn station_paths(
    root: &std::path::Path,
    registry: &[u8],
) -> std::result::Result<Vec<String>, String> {
    let registry: flow::registry::Registry = serde_yaml::from_slice(registry)
        .map_err(|error| format!("the recipe registry does not parse: {error}"))?;
    flow::stations::station_documents(root, &registry)
}

/// Capture the whole repository's station declaration set: the recipe registry, then every
/// document of the recipe stages and their held zones, each read through the capture so the
/// reading is retained and verified with the view.
pub fn capture_stations(
    root: &std::path::Path,
    capture: &mut super::capture::Capture,
) -> StationCapture {
    let registry = registry_path(root);
    let mut walked = Vec::new();
    let documents = (|| {
        let raw = capture
            .read(&registry, true)
            .map_err(|error| format!("the recipe registry could not be captured: {error}"))?
            .ok_or_else(|| "no recipe registry is present".to_string())?;
        let mut documents = Vec::new();
        walked = station_paths(root, &raw)?;
        for path in walked.clone() {
            let bytes = capture
                .read(&path, false)
                .map_err(|error| format!("{path} could not be captured: {error}"))?
                .unwrap_or_default();
            // The one lookup skips a document it cannot read as text; so does the view.
            if let Ok(text) = String::from_utf8(bytes) {
                documents.push((path, text));
            }
        }
        Ok(documents)
    })();
    StationCapture {
        root: capture.root.clone(),
        documents,
        registry: Some(registry),
        walked,
    }
}

/// Whether the station document set changed while the view was captured: the walk, repeated
/// over the captured registry, names a different set of paths.
pub fn stations_changed(stations: &StationCapture, bytes: &BTreeMap<String, Vec<u8>>) -> bool {
    let (Ok(_), Some(registry)) = (&stations.documents, &stations.registry) else {
        return false;
    };
    match bytes
        .get(registry)
        .map(|raw| station_paths(&stations.root, raw))
    {
        Some(Ok(now)) => now != stations.walked,
        _ => true,
    }
}

/// The view's form of the one lookup over the captured station set, each habit validated against
/// the captured habit declarations.
fn captured_declarations(
    stations: &StationCapture,
    habits: &BTreeMap<String, flow::registers::HabitEntry>,
    bytes: &BTreeMap<String, Vec<u8>>,
) -> (flow::stations::Declared, Vec<String>) {
    let mut inputs: Vec<String> = stations.registry.iter().cloned().collect();
    let declared = match &stations.documents {
        Err(reason) => flow::stations::Declared {
            read_issue: Some(format!(
                "the repository's station declarations could not be read: {reason}"
            )),
            ..Default::default()
        },
        Ok(documents) => {
            let mut resolve = |habit: &str| captured_habit(&stations.root, habits, habit);
            inputs.extend(documents.iter().map(|(path, _)| path.clone()));
            let history = super::station_rollup::declarations(habits, bytes, &mut inputs);
            flow::stations::declared_captured_with_history(documents, &mut resolve, history)
        }
    };
    inputs.extend(habits.keys().cloned());
    (declared, inputs)
}

/// The view's habit validation: a bare id must be a captured habit declaration; a qualified
/// `<gitlink-path>#<id>` must be a committed gitlink at that path whose pinned tree declares the
/// id, exactly as `registers::claim_habit` proves it. An ordinary directory is not a gitlink.
fn captured_habit(
    root: &std::path::Path,
    habits: &BTreeMap<String, flow::registers::HabitEntry>,
    habit: &str,
) -> std::result::Result<(), String> {
    if habit.contains('#') {
        return flow::registers::claim_habit(root, habit)
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    if habits.is_empty() {
        return Err("no habit declaration is captured, so no habit can be validated".into());
    }
    if habits.values().any(|entry| entry.id == habit) {
        Ok(())
    } else {
        Err(format!(
            "`{habit}` is not among the captured habit declarations"
        ))
    }
}

fn unavailable(spec: &Reading, reason: &str) -> Result<Value> {
    if spec.required {
        return Err(invalid(format!("required reading unavailable: {reason}")));
    }
    Ok(json!({"state":"unavailable", "reader":spec.reader, "reason":reason}))
}

pub fn fields(reader: &ArtifactReader, bytes: &[u8]) -> Result<Value> {
    match reader {
        ArtifactReader::TaggedText => {
            let text = std::str::from_utf8(bytes).map_err(invalid)?;
            let tags: Vec<_> = text
                .lines()
                .filter(|line| line.trim_start().starts_with('@'))
                .flat_map(str::split_whitespace)
                .filter_map(|word| word.strip_prefix('@'))
                .collect();
            Ok(json!({"tags":tags, "format":"tagged-text"}))
        }
        ArtifactReader::Json => {
            let value: Value = serde_json::from_slice(bytes).map_err(invalid)?;
            if !value.is_object() {
                return Err(invalid("JSON artifact must be an object"));
            }
            Ok(value)
        }
        ArtifactReader::Frontmatter | ArtifactReader::Habit => {
            let text = std::str::from_utf8(bytes).map_err(invalid)?;
            if text.lines().next().is_none_or(|line| line.trim() != "---") {
                return Ok(json!({}));
            }
            let (lines, _) = flow::cites::split_frontmatter(text)
                .ok_or_else(|| invalid("unterminated frontmatter"))?;
            // Validate the supported scalar/list subset with YAML, then use the shared reader.
            let value: Value = serde_yaml::from_str(&lines.join("\n")).map_err(invalid)?;
            if !value.is_object() {
                return Err(invalid("frontmatter must be a mapping"));
            }
            let fm = flow::parse_frontmatter(text);
            let mut out = serde_json::Map::new();
            for (key, value) in value.as_object().unwrap() {
                // Keep typed scalars and folded prose from YAML; shared list parsing owns list syntax.
                if value.is_array() && value.as_array().unwrap().iter().all(Value::is_string) {
                    out.insert(key.clone(), json!(fm.list(key)));
                } else {
                    out.insert(key.clone(), value.clone());
                }
            }
            Ok(Value::Object(out))
        }
        _ => Ok(json!({})),
    }
}

#[cfg(test)]
mod captured_input_tests {
    use super::*;

    #[test]
    fn captured_view_never_opens_private_feedback_as_an_implicit_resource() {
        let declaration: Declaration = serde_json::from_str(include_str!(
            "../../tests/fixtures/views/workshop/view.json"
        ))
        .expect("declaration");
        let bytes = BTreeMap::new();
        let files = BTreeMap::from([
            ("items".to_owned(), Vec::new()),
            ("ledger".to_owned(), Vec::new()),
        ]);
        let stations = StationCapture::unavailable(std::path::Path::new("."), "not captured");
        let inputs = Inputs::new(&declaration, &bytes, &files, &stations).expect("captured inputs");
        let error = inputs
            .feedback_entry(&flow::body_cid("a private occurrence address"))
            .expect_err("private resource was not explicitly captured");
        assert!(error
            .to_string()
            .contains("private feedback resource not captured"));
        assert!(inputs.used.borrow().is_empty());
    }

    #[test]
    fn captured_plan_separates_household_progress_from_local_evidence() {
        let mut template: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/views/workshop/view.json"
        ))
        .unwrap();
        let atom = ".epr-meta/tend.habit.md";
        let plan = "tasks/plan.md";
        let ledger = "evidence/acts.jsonl";
        template["sources"]["habits"] = json!({"path":atom, "reader":"habit"});
        let declaration: Declaration = serde_json::from_value(template).unwrap();
        let text = "---\nid: plan\nserves: [tend]\n---\n\n- [x] **B** — different plan wording (serves tend)\n";
        let bytes = BTreeMap::from([
            (plan.to_owned(), text.as_bytes().to_vec()),
            (ledger.to_owned(), Vec::new()),
            (atom.to_owned(), b"---\nepr-habit-version: 1\nid: tend\nstatus: unwired\ninvariant: Tend the orchard\nretire-when: Orchard closes\n---\n".to_vec()),
            (".epr-meta/tend.stations.md".into(), "---\nepr-stations-version: 1\nhabit: tend\nversion: 1\n---\n\n- **B** — water the trees\n\n  Verify: trees watered\n".as_bytes().to_vec()),
        ]);
        let files = BTreeMap::from([
            ("items".into(), vec![plan.to_owned()]),
            ("ledger".into(), vec![ledger.to_owned()]),
            ("habits".into(), vec![atom.to_owned()]),
        ]);
        let mut stations = StationCapture::unavailable(std::path::Path::new("."), "test");
        stations.documents = Ok(vec![(plan.to_owned(), text.to_owned())]);
        let mut inputs = Inputs::new(&declaration, &bytes, &files, &stations).unwrap();
        let read = |input: &Inputs<'_>| {
            input
                .read(&declaration.readings["experience"], &Value::Null, plan, &[])
                .unwrap()
        };
        let before = read(&inputs);
        assert_eq!(before["stationRollup"][0]["device"], "no claim", "{before}");
        assert_eq!(
            before["value"]["assertions"][0]["station"]["title"],
            "water the trees"
        );
        let peer = flow::station_crossing::CrossedReading {
            address: "tend/B".into(),
            device: "Ethosengine".into(),
            store: "ethos".into(),
            served_by: vec!["Ethosengine".into()],
            recorded_state: Some("fulfilled"),
            bound: true,
            lines: vec![],
            claimed: false,
            complete_claim: false,
            provider: None,
        };
        inputs.contacts.insert("ledger".into(), vec![peer]);
        let after = read(&inputs);
        assert_eq!(before["value"], after["value"]);
        assert_eq!(after["stationRollup"][0]["device"], "no claim");
        assert_eq!(after["stationRollup"][0]["household"], "fulfilled");
        assert_eq!(after["stationRollup"][0]["peers"][0]["store"], "ethos");
    }
}
