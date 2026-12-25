//! `epr flow landing mode`: whether this device would take a landing on `dev`, by the two policies a
//! move asks. It writes nothing.
//!
//! The digest of the crossing rules leaves the landing mode out, so equal digests on two devices do not
//! show equal modes. This prints the mode itself.

use std::path::Path;
use std::process::ExitCode;

use elohim_epr_rea::{AgentRef, FlowEvent, Magnitude, ReaVerb};
use eprfs_peer::{Rules, LANDING_MEASURE};
use serde::Serialize;
use serde_json::Value;

use super::command::{file_in, mode_is_on, tip_of, MODE};
use crate::flow::carry::halt::LANDING_GRANT;
use crate::flow::carry::landing_grant::DEV_REF;
use crate::flow::carry::landing_offer::LANDING_OFFER_KIND;
use crate::flow::carry::update::read_fold;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::shape_registry;
use crate::flow::{repository_scope, FlowResult};
use crate::peer::POLICY_REL;

/// The exit when one of the two policies cannot be read, as for any error.
const UNREADABLE: u8 = 2;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Modes {
    #[serde(rename = "ref")]
    git_ref: &'static str,
    /// Both policies say `on`. Whether the two kinds cross is told beside it and is no part of it.
    on: bool,
    policy_file: Policy,
    dev_commit: Policy,
    /// The digest of the rules `epr peer serve` has loaded, which `epr peer status` compares.
    rules_digest: Option<String>,
    /// Why that daemon could not take the file as it is now.
    #[serde(skip_serializing_if = "Option::is_none")]
    rules_pending: Option<String>,
}

/// What one policy says.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    /// The file's path, or the commit.
    at: Option<String>,
    /// `berth.landing.mode` as it stands there; `null` when it is not set, which is off.
    mode: Option<Value>,
    on: bool,
    /// Whether a landing grant and a landing offer reach the other devices under it.
    grant_crosses: bool,
    offer_crosses: bool,
    /// The digest of the rules in it. For the file, another one than the daemon's says that the daemon
    /// has not loaded it as it is now.
    rules_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unreadable: Option<String>,
}

impl Policy {
    fn of(at: Option<String>, bytes: Result<Vec<u8>, String>, probe: &Probe) -> Self {
        let read = || {
            let policy: Value =
                serde_json::from_slice(&bytes?).map_err(|error| format!("not JSON: {error}"))?;
            let rules = Rules::from_policy(&policy, &shape_registry())
                .map_err(|error| error.to_string())?;
            Ok::<_, String>((policy, rules))
        };
        match read() {
            Ok((policy, rules)) => Self {
                at,
                mode: policy.pointer(MODE).cloned(),
                on: mode_is_on(&policy),
                grant_crosses: rules.allow().admits(&probe.0),
                offer_crosses: rules.allow().admits(&probe.1),
                rules_digest: Some(rules.digest().to_string()),
                unreadable: None,
            },
            Err(why) => Self {
                at,
                unreadable: Some(why),
                ..Self::default()
            },
        }
    }

    fn text(&self) -> String {
        let at = self.at.as_deref().unwrap_or("nowhere");
        if let Some(why) = &self.unreadable {
            return format!("{at}: UNREADABLE: {why}");
        }
        let mode = match &self.mode {
            None => "not set, which is off".to_string(),
            Some(Value::String(word)) => word.clone(),
            Some(other) => other.to_string(),
        };
        let crosses = |yes| if yes { "crosses" } else { "does not cross" };
        format!(
            "{at}: mode {mode}; {LANDING_GRANT} {}, {LANDING_OFFER_KIND} {}; rules {}",
            crosses(self.grant_crosses),
            crosses(self.offer_crosses),
            self.rules_digest.as_deref().unwrap_or("unknown"),
        )
    }
}

/// A bare event of each of the two kinds, which a policy is asked about.
struct Probe(FlowEvent, FlowEvent);

impl Probe {
    fn new(root: &Path) -> FlowResult<Self> {
        let scope = repository_scope(root)?;
        let of = |kind: &str| FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef(String::new()),
            receiver: AgentRef(String::new()),
            resource: scope,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: String::new(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: String::new(),
            // The first two are the tag and the subject, which are never read as slots.
            classified_as: vec![
                String::new(),
                String::new(),
                format!("{REASON_SLOT_PREFIX}{kind}"),
                format!("{MEASURE_SLOT_PREFIX}{LANDING_MEASURE}"),
            ],
        };
        Ok(Self(of(LANDING_GRANT), of(LANDING_OFFER_KIND)))
    }
}

impl Modes {
    /// Read both where a move reads them: the file the daemon names, and the commit this device's `dev`
    /// is at, in the store the daemon serves.
    pub(super) fn read(root: &Path) -> FlowResult<Self> {
        let fold = read_fold(root)?;
        let probe = Probe::new(&fold.root)?;
        let rules = fold.heads.and_then(|heads| heads.rules);
        let file = rules.as_ref().map(|rules| rules.policy.as_path());
        let policy_file = Policy::of(
            file.map(|path| path.display().to_string()),
            file.ok_or_else(|| "`epr peer serve` has recorded no policy file".to_string())
                .and_then(|path| std::fs::read(path).map_err(|error| error.to_string())),
            &probe,
        );
        let tip = tip_of(&fold.root, DEV_REF);
        let dev_commit = Policy::of(
            tip.clone(),
            tip.ok_or_else(|| format!("{DEV_REF} is not readable here"))
                .and_then(|commit| file_in(&fold.root, &commit, POLICY_REL)),
            &probe,
        );
        Ok(Self {
            git_ref: DEV_REF,
            on: policy_file.on && dev_commit.on,
            policy_file,
            dev_commit,
            rules_digest: rules.as_ref().map(|rules| rules.digest.to_string()),
            rules_pending: rules.and_then(|rules| rules.pending),
        })
    }

    pub(super) fn exit(&self) -> ExitCode {
        let unreadable = |policy: &Policy| policy.unreadable.is_some();
        if unreadable(&self.policy_file) || unreadable(&self.dev_commit) {
            ExitCode::from(UNREADABLE)
        } else if self.on {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    pub(super) fn text(&self) -> String {
        let mut lines = vec![
            format!("{}: {}", self.git_ref, if self.on { "on" } else { "off" }),
            format!("  policy file {}", self.policy_file.text()),
            format!("  dev commit {}", self.dev_commit.text()),
            format!(
                "  rules loaded by `epr peer serve`: {}",
                self.rules_digest.as_deref().unwrap_or("unknown")
            ),
        ];
        if let Some(why) = &self.rules_pending {
            lines.push(format!("  the file as it is now is not loaded: {why}"));
        }
        lines.join("\n")
    }
}
