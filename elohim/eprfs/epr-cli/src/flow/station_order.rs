//! Order in the readers (design 2026-12-10, §6 and §15 item 6): what a station declared in its
//! habit's stations file waits on.
//!
//! `After:` is the fabric's edge. A station whose `After:` names a predecessor that is not done is
//! shown as waiting, and nothing refuses or skips it: order is information for an agent choosing
//! work. A predecessor is done once its state reads `fulfilled` or `accepted`.
//!
//! This module reads no state of its own. Each caller passes the state reader it already uses
//! (`context` the states its reconciliation computed, the arrival pass
//! [`super::reconciliation::station_state_folded`]), so a station's predecessors read exactly as
//! the predecessors' own rows read on the same screen.
//!
//! A plan-declared station and a station with no `After:` carry no reading and count as not
//! waiting. A predecessor that is not a live station (the parser refuses such a file, so this is
//! met only between a file's revisions) reads `retired` or `undeclared` and is not waited on: a
//! retired station has nothing left to build, and a name nothing declares has no state to wait
//! for. The station is then waiting on its live predecessors only, and the reading says which.

use std::collections::HashMap;

use serde::Serialize;

use super::reconciliation::Assertion;
use super::stations::{self, Declared, Station};

/// The states in which a predecessor counts as done (§15 item 6).
pub const DONE: [&str; 2] = ["fulfilled", "accepted"];
/// The reading of a predecessor that is a retired station of the habit.
pub const RETIRED: &str = "retired";
/// The reading of a predecessor that no stations file declares.
pub const UNDECLARED: &str = "undeclared";

/// One station named in an `After:`, as this reading found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Predecessor {
    /// `<habit>/<name>`.
    pub address: String,
    /// Its state as the caller's state reader reads it, or [`RETIRED`] or [`UNDECLARED`].
    pub state: String,
    /// Its state reads `fulfilled` or `accepted`.
    pub done: bool,
    /// It holds the station back: a live predecessor that is not done.
    pub waited_on: bool,
}

/// What one station waits on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Waiting {
    /// The stations its `After:` names, in the order written.
    pub after: Vec<Predecessor>,
    /// Some predecessor is waited on.
    pub waiting: bool,
}

impl Waiting {
    /// The predecessors the station waits on, as `<address> (<state>)`.
    pub fn on(&self) -> Vec<String> {
        self.after
            .iter()
            .filter(|p| p.waited_on)
            .map(|p| format!("{} ({})", p.address, p.state))
            .collect()
    }

    /// One line: each predecessor with its state, then what the station is waiting on.
    pub fn line(&self) -> String {
        let after: Vec<String> = self
            .after
            .iter()
            .map(|p| match p.state.as_str() {
                RETIRED | UNDECLARED => format!("{} ({}, not waited on)", p.address, p.state),
                state => format!("{} ({state})", p.address),
            })
            .collect();
        let on: Vec<&str> = self
            .after
            .iter()
            .filter(|p| p.waited_on)
            .map(|p| p.address.as_str())
            .collect();
        let verdict = if !on.is_empty() {
            format!("waiting on {}", on.join(", "))
        } else if self.after.iter().any(|p| p.done) {
            "not waiting".to_string()
        } else {
            "not waiting: no live predecessor left to wait on".to_string()
        };
        format!("after {} — {verdict}", after.join(", "))
    }
}

/// Whether a station state counts as done: its first part, before any `, …` reading such as
/// `stale: revalidate`, is `fulfilled` or `accepted`.
pub fn is_done(state: &str) -> bool {
    let base = state.split(", ").next().unwrap_or(state);
    DONE.contains(&base)
}

/// What `station` waits on, its predecessors' states read by `state_of`. `None` for a
/// plan-declared station and for one whose `After:` is empty: neither is waiting.
pub fn waiting_on(
    declared: &Declared,
    station: &Station,
    state_of: impl Fn(&Station) -> String,
) -> Option<Waiting> {
    let names = &station.declaration.as_ref()?.after;
    if names.is_empty() {
        return None;
    }
    let after: Vec<Predecessor> = names
        .iter()
        .map(|name| {
            let address = stations::address(&station.habit, name);
            match declared.find(&address).filter(|p| p.declaration.is_some()) {
                Some(predecessor) => {
                    let state = state_of(predecessor);
                    let done = is_done(&state);
                    Predecessor {
                        address,
                        state,
                        done,
                        waited_on: !done,
                    }
                }
                None => {
                    let retired = declared
                        .files
                        .iter()
                        .filter(|f| f.habit == station.habit)
                        .any(|f| f.retired.iter().any(|r| r.address == address));
                    Predecessor {
                        address,
                        state: if retired { RETIRED } else { UNDECLARED }.to_string(),
                        done: false,
                        waited_on: false,
                    }
                }
            }
        })
        .collect();
    let waiting = after.iter().any(|p| p.waited_on);
    Some(Waiting { after, waiting })
}

/// Set each station row's waiting reading from the states this reconciliation computed for its
/// rows; `fallback` reads a predecessor the reading shows no row for.
pub fn attach(
    assertions: &mut [Assertion],
    declared: &Declared,
    fallback: impl Fn(&Station) -> String,
) {
    let states: HashMap<String, String> = assertions
        .iter()
        .filter(|a| a.station.is_some())
        .filter_map(|a| Some((a.gap_id.clone()?, a.authored_state.clone()?)))
        .collect();
    for assertion in assertions.iter_mut() {
        let Some(location) = assertion.station.as_mut() else {
            continue;
        };
        let Some(station) = assertion.gap_id.as_deref().and_then(|a| declared.find(a)) else {
            continue;
        };
        location.waiting = waiting_on(declared, station, |p| {
            states
                .get(&p.address)
                .cloned()
                .unwrap_or_else(|| fallback(p))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_is_fulfilled_or_accepted_whatever_follows() {
        for state in ["fulfilled", "accepted", "fulfilled, stale: revalidate"] {
            assert!(is_done(state), "{state}");
        }
        for state in ["open", "claimed", "discharged, unattributed", "retired", ""] {
            assert!(!is_done(state), "{state}");
        }
    }

    fn predecessor(address: &str, state: &str) -> Predecessor {
        let done = is_done(state);
        let live = !matches!(state, RETIRED | UNDECLARED);
        Predecessor {
            address: address.into(),
            state: state.into(),
            done,
            waited_on: live && !done,
        }
    }

    #[test]
    fn the_line_names_each_predecessor_and_what_is_waited_on() {
        let waiting = Waiting {
            after: vec![
                predecessor("h/A", "fulfilled"),
                predecessor("h/B", "claimed"),
            ],
            waiting: true,
        };
        assert_eq!(
            waiting.line(),
            "after h/A (fulfilled), h/B (claimed) — waiting on h/B"
        );
        assert_eq!(waiting.on(), vec!["h/B (claimed)".to_string()]);
        let done = Waiting {
            after: vec![predecessor("h/A", "accepted")],
            waiting: false,
        };
        assert_eq!(done.line(), "after h/A (accepted) — not waiting");
        let gone = Waiting {
            after: vec![predecessor("h/R", RETIRED), predecessor("h/U", UNDECLARED)],
            waiting: false,
        };
        assert_eq!(
            gone.line(),
            "after h/R (retired, not waited on), h/U (undeclared, not waited on) — not waiting: \
             no live predecessor left to wait on"
        );
    }
}
