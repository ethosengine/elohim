//! The pure lifecycle state machine: idle → spawning → booting → live → dying → dead.
//!
//! KEPT rather than projected onto [`elohim_epr_rea::model::CommitmentState`]: that is the
//! lifecycle of a PROMISE (proposed → active → fulfilled → revoked), while this is the
//! lifecycle of a running child (idle → spawning → booting → live → dying → dead). The
//! transitions that are economically meaningful already leave through [`crate::rea`] as
//! intents and events.

use crate::{exit::ExitClass, intent::IntentAction, verdict::RestartVerdict};

/// Pure lifecycle state of one child process.
#[derive(Clone, Debug, PartialEq)]
pub enum ChildState {
    /// No child is running or being started.
    Idle,
    /// A spawn is in progress for this restart attempt.
    Spawning { attempt: u32 },
    /// A child is climbing its readiness ladder.
    Booting { pid: u32, rung: usize },
    /// A child has completed readiness.
    Live { pid: u32 },
    /// A child is expected to terminate.
    ///
    /// `since_epoch_ms` is clock-valued and `step` is clockless: it emits `0`; the
    /// supervisor MUST stamp the real value on the returned state before any grace
    /// accounting.
    Dying { pid: u32, since_epoch_ms: u64 },
    /// A failed readiness rung caused a kill. Its death must be witnessed and
    /// judged by restart policy, never closed as an intentional successful stop.
    /// The supervisor stamps `since_epoch_ms` just as it does for `Dying`.
    ReadinessFailed {
        pid: u32,
        rung: usize,
        since_epoch_ms: u64,
    },
    /// A running child is being stopped because ark withdrew it: it required a tier and no
    /// longer holds it. Its death is witnessed and never reaches the restart governor.
    /// The supervisor stamps `since_epoch_ms` just as it does for `Dying`.
    Withdrawing { pid: u32, since_epoch_ms: u64 },
    /// A withdrawn child is down, its death witnessed, and it is not started again in this
    /// incarnation.
    Withdrawn,
    /// A running child is being shed: memory pressure at the governing level asked for it.
    /// Its death is witnessed and never reaches the restart governor. The supervisor stamps
    /// `since_epoch_ms` just as it does for `Dying`.
    Shedding { pid: u32, since_epoch_ms: u64 },
    /// A shed child is down, its death witnessed, and it is not started again in this
    /// incarnation. Not an abandonment: it does not change the ark's exit code.
    Shed,
    /// A child died unexpectedly and awaits a restart verdict.
    Dead,
    /// Restart policy permanently stopped retrying the child.
    GaveUp,
}

/// External observation or request applied to a [`ChildState`].
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Begin the first spawn.
    SpawnRequested,
    /// The child was spawned with this operating-system process identifier.
    Spawned { pid: u32 },
    /// One readiness rung passed out of the declared total.
    RungPassed { rung: usize, of: usize },
    /// One readiness rung exhausted its patience budget.
    RungTimedOut { rung: usize },
    /// The child exited with this normalized cause.
    Died { class: ExitClass },
    /// Request graceful shutdown with the policy-selected signal.
    StopRequested { signal: i32 },
    /// Withdraw the running child with the policy-selected signal: it required a tier it no
    /// longer holds. Not a shutdown of the ark, and not a death to be judged.
    WithdrawRequested { signal: i32 },
    /// Shed the running child with the policy-selected signal: the one pressure step planned
    /// it. Not a shutdown of the ark, and not a death to be judged.
    ShedRequested { signal: i32 },
    /// The graceful shutdown period elapsed.
    GraceExpired,
    /// Restart policy reached a verdict for the latest death.
    VerdictReached { verdict: RestartVerdict },
}

/// Side effect requested by a pure lifecycle transition.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Persist the intent before performing its process action.
    RecordIntent(IntentAction),
    /// Spawn the child.
    Spawn,
    /// Open an incident if the supervisor has none open.
    OpenIncident,
    /// Persist the death witness before deciding what follows.
    WriteWitness,
    /// Ask the restart governor for a verdict.
    Decide,
    /// Delay before continuing, in seconds.
    SleepThen(u64),
    /// Send a graceful-shutdown signal.
    SendSignal(i32),
    /// Forcefully terminate the child.
    Kill,
    /// Close the current incident with this outcome.
    CloseIncident(IncidentCloseKind),
    /// Mark the child ready.
    MarkReady,
    /// Exit the per-child supervisor loop.
    Exit,
}

/// Terminal outcome requested for the current incident.
#[derive(Clone, Debug, PartialEq)]
pub enum IncidentCloseKind {
    /// The child completed readiness after recovery.
    ReadyAgain,
    /// Restart policy permanently gave up.
    GaveUp,
    /// The child stopped intentionally.
    Stopped,
}

/// Applies one event to one child state without performing I/O or reading a clock.
pub fn step(state: ChildState, event: Event) -> (ChildState, Vec<Action>) {
    match (state, event) {
        (ChildState::Idle, Event::SpawnRequested) => (
            ChildState::Spawning { attempt: 0 },
            vec![Action::RecordIntent(IntentAction::Spawn), Action::Spawn],
        ),
        (ChildState::Spawning { .. }, Event::Spawned { pid }) => {
            (ChildState::Booting { pid, rung: 0 }, vec![])
        }
        (ChildState::Booting { pid, .. }, Event::RungPassed { rung, of }) => {
            // The event's rung is authoritative; the supervisor must deliver rungs in order.
            let next_rung = rung.saturating_add(1);
            if next_rung < of {
                (
                    ChildState::Booting {
                        pid,
                        rung: next_rung,
                    },
                    vec![],
                )
            } else {
                (
                    ChildState::Live { pid },
                    vec![
                        Action::MarkReady,
                        Action::CloseIncident(IncidentCloseKind::ReadyAgain),
                    ],
                )
            }
        }
        (ChildState::Booting { pid, .. }, Event::RungTimedOut { rung }) => (
            ChildState::ReadinessFailed {
                pid,
                rung,
                since_epoch_ms: 0,
            },
            vec![Action::RecordIntent(IntentAction::Kill), Action::Kill],
        ),
        (
            ChildState::Booting { .. }
            | ChildState::Live { .. }
            | ChildState::ReadinessFailed { .. },
            Event::Died { class: _ },
        ) => (
            ChildState::Dead,
            vec![Action::OpenIncident, Action::WriteWitness, Action::Decide],
        ),
        (
            ChildState::Dead,
            Event::VerdictReached {
                verdict: RestartVerdict::Restart { after_s, attempt },
            },
        ) => (
            ChildState::Spawning { attempt },
            vec![
                Action::RecordIntent(IntentAction::Restart { attempt, after_s }),
                Action::SleepThen(after_s),
                Action::Spawn,
            ],
        ),
        (
            ChildState::Dead,
            Event::VerdictReached {
                verdict: RestartVerdict::GiveUp { .. },
            },
        ) => (
            ChildState::GaveUp,
            vec![
                Action::RecordIntent(IntentAction::GiveUp),
                Action::CloseIncident(IncidentCloseKind::GaveUp),
            ],
        ),
        (
            ChildState::Dead,
            Event::VerdictReached {
                verdict: RestartVerdict::Stop,
            },
        ) => (
            ChildState::Idle,
            vec![Action::CloseIncident(IncidentCloseKind::Stopped)],
        ),
        (
            ChildState::Booting { pid, .. } | ChildState::Live { pid },
            Event::StopRequested { signal },
        ) => (
            ChildState::Dying {
                pid,
                since_epoch_ms: 0,
            },
            vec![
                Action::RecordIntent(IntentAction::Stop {
                    signal,
                    // Placeholder: the event carries only the policy signal. The supervisor
                    // MUST replace `grace_ms` from `ChildPolicy` before appending the intent.
                    grace_ms: 0,
                }),
                Action::SendSignal(signal),
            ],
        ),
        (
            ChildState::Booting { pid, .. } | ChildState::Live { pid },
            Event::WithdrawRequested { signal },
        ) => (
            ChildState::Withdrawing {
                pid,
                since_epoch_ms: 0,
            },
            vec![
                Action::RecordIntent(IntentAction::Stop {
                    signal,
                    // Placeholder, as for a stop: the supervisor stamps the child's own grace.
                    grace_ms: 0,
                }),
                Action::SendSignal(signal),
            ],
        ),
        // A withdrawn child's death is witnessed in its own incident and closed as stopped; the
        // governor is never asked, so it is never restarted and never counted as a crash.
        (ChildState::Withdrawing { .. }, Event::Died { class: _ }) => (
            ChildState::Withdrawn,
            vec![
                Action::OpenIncident,
                Action::WriteWitness,
                Action::CloseIncident(IncidentCloseKind::Stopped),
                Action::Exit,
            ],
        ),
        (state @ ChildState::Withdrawing { .. }, Event::GraceExpired) => {
            (state, vec![Action::Kill])
        }
        (
            ChildState::Booting { pid, .. } | ChildState::Live { pid },
            Event::ShedRequested { signal },
        ) => (
            ChildState::Shedding {
                pid,
                since_epoch_ms: 0,
            },
            vec![
                Action::RecordIntent(IntentAction::Stop {
                    signal,
                    // Placeholder, as for a stop: the supervisor stamps the child's own grace.
                    grace_ms: 0,
                }),
                Action::SendSignal(signal),
            ],
        ),
        // A shed child's death is witnessed in its own incident and closed as stopped, as a
        // withdrawal's is: the governor is never asked, so it is never restarted, never counted
        // toward the restart window, and never an abandonment.
        (ChildState::Shedding { .. }, Event::Died { class: _ }) => (
            ChildState::Shed,
            vec![
                Action::OpenIncident,
                Action::WriteWitness,
                Action::CloseIncident(IncidentCloseKind::Stopped),
                Action::Exit,
            ],
        ),
        (state @ ChildState::Shedding { .. }, Event::GraceExpired) => (state, vec![Action::Kill]),
        (ChildState::Dying { .. }, Event::Died { class: _ }) => (
            ChildState::Idle,
            vec![
                Action::CloseIncident(IncidentCloseKind::Stopped),
                Action::Exit,
            ],
        ),
        (state @ ChildState::Dying { .. }, Event::GraceExpired) => (state, vec![Action::Kill]),
        (state @ ChildState::ReadinessFailed { .. }, Event::GraceExpired) => {
            (state, vec![Action::Kill])
        }
        (state, _) => (state, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GiveUpReason;

    #[test]
    fn idle_spawn_requested_records_intent_then_spawns() {
        assert_eq!(
            step(ChildState::Idle, Event::SpawnRequested),
            (
                ChildState::Spawning { attempt: 0 },
                vec![Action::RecordIntent(IntentAction::Spawn), Action::Spawn,],
            )
        );
    }

    #[test]
    fn spawned_child_starts_the_boot_ladder() {
        assert_eq!(
            step(
                ChildState::Spawning { attempt: 3 },
                Event::Spawned { pid: 42 },
            ),
            (ChildState::Booting { pid: 42, rung: 0 }, vec![])
        );
    }

    #[test]
    fn rung_pass_advances_or_marks_live_on_the_last_rung() {
        assert_eq!(
            step(
                ChildState::Booting { pid: 42, rung: 0 },
                Event::RungPassed { rung: 0, of: 2 },
            ),
            (ChildState::Booting { pid: 42, rung: 1 }, vec![])
        );
        assert_eq!(
            step(
                ChildState::Booting { pid: 42, rung: 1 },
                Event::RungPassed { rung: 1, of: 2 },
            ),
            (
                ChildState::Live { pid: 42 },
                vec![
                    Action::MarkReady,
                    Action::CloseIncident(IncidentCloseKind::ReadyAgain),
                ],
            )
        );
    }

    #[test]
    fn rung_timeout_records_kill_and_preserves_the_failed_rung() {
        assert_eq!(
            step(
                ChildState::Booting { pid: 42, rung: 1 },
                Event::RungTimedOut { rung: 1 },
            ),
            (
                ChildState::ReadinessFailed {
                    pid: 42,
                    rung: 1,
                    since_epoch_ms: 0,
                },
                vec![Action::RecordIntent(IntentAction::Kill), Action::Kill,],
            )
        );
    }

    #[test]
    fn unready_or_live_death_opens_incident_writes_witness_then_decides() {
        let event = Event::Died {
            class: ExitClass::Exited { code: 1 },
        };
        let expected_actions = vec![Action::OpenIncident, Action::WriteWitness, Action::Decide];

        for state in [
            ChildState::Booting { pid: 42, rung: 1 },
            ChildState::Live { pid: 42 },
            ChildState::ReadinessFailed {
                pid: 42,
                rung: 1,
                since_epoch_ms: 10,
            },
        ] {
            assert_eq!(
                step(state, event.clone()),
                (ChildState::Dead, expected_actions.clone())
            );
        }
    }

    #[test]
    fn stop_request_does_not_erase_an_already_failed_readiness_rung() {
        let state = ChildState::ReadinessFailed {
            pid: 42,
            rung: 2,
            since_epoch_ms: 10,
        };
        assert_eq!(
            step(state.clone(), Event::StopRequested { signal: 15 }),
            (state.clone(), vec![])
        );
        assert_eq!(
            step(
                state,
                Event::Died {
                    class: ExitClass::Signaled {
                        signal: 9,
                        core_dumped: false
                    }
                }
            ),
            (
                ChildState::Dead,
                vec![Action::OpenIncident, Action::WriteWitness, Action::Decide]
            )
        );
    }

    #[test]
    fn restart_verdict_records_intent_sleeps_then_spawns() {
        assert_eq!(
            step(
                ChildState::Dead,
                Event::VerdictReached {
                    verdict: RestartVerdict::Restart {
                        after_s: 8,
                        attempt: 3,
                    },
                },
            ),
            (
                ChildState::Spawning { attempt: 3 },
                vec![
                    Action::RecordIntent(IntentAction::Restart {
                        attempt: 3,
                        after_s: 8,
                    }),
                    Action::SleepThen(8),
                    Action::Spawn,
                ],
            )
        );
    }

    #[test]
    fn give_up_verdict_records_intent_and_closes_incident() {
        assert_eq!(
            step(
                ChildState::Dead,
                Event::VerdictReached {
                    verdict: RestartVerdict::GiveUp {
                        reason: GiveUpReason::PolicyTemporary,
                    },
                },
            ),
            (
                ChildState::GaveUp,
                vec![
                    Action::RecordIntent(IntentAction::GiveUp),
                    Action::CloseIncident(IncidentCloseKind::GaveUp),
                ],
            )
        );
    }

    #[test]
    fn stop_verdict_closes_incident_and_returns_idle() {
        assert_eq!(
            step(
                ChildState::Dead,
                Event::VerdictReached {
                    verdict: RestartVerdict::Stop,
                },
            ),
            (
                ChildState::Idle,
                vec![Action::CloseIncident(IncidentCloseKind::Stopped)],
            )
        );
    }

    #[test]
    fn stop_request_uses_carried_signal_for_booting_or_live_child() {
        for state in [
            ChildState::Booting { pid: 42, rung: 1 },
            ChildState::Live { pid: 42 },
        ] {
            let (next, actions) = step(state, Event::StopRequested { signal: 15 });

            assert_eq!(
                next,
                ChildState::Dying {
                    pid: 42,
                    since_epoch_ms: 0,
                }
            );
            assert_eq!(actions.len(), 2);
            assert!(matches!(
                &actions[0],
                Action::RecordIntent(IntentAction::Stop { signal: 15, .. })
            ));
            assert_eq!(actions[1], Action::SendSignal(15));
        }
    }

    #[test]
    fn dying_child_death_closes_stopped_incident_and_exits() {
        assert_eq!(
            step(
                ChildState::Dying {
                    pid: 42,
                    since_epoch_ms: 1_000,
                },
                Event::Died {
                    class: ExitClass::Signaled {
                        signal: 2,
                        core_dumped: false,
                    },
                },
            ),
            (
                ChildState::Idle,
                vec![
                    Action::CloseIncident(IncidentCloseKind::Stopped),
                    Action::Exit,
                ],
            )
        );
    }

    #[test]
    fn grace_expiry_kills_and_remains_dying() {
        let state = ChildState::Dying {
            pid: 42,
            since_epoch_ms: 1_000,
        };

        assert_eq!(
            step(state.clone(), Event::GraceExpired),
            (state, vec![Action::Kill])
        );
    }

    #[test]
    fn a_withdrawn_child_is_stopped_witnessed_and_never_decided() {
        for state in [
            ChildState::Booting { pid: 42, rung: 0 },
            ChildState::Live { pid: 42 },
        ] {
            let (next, actions) = step(state, Event::WithdrawRequested { signal: 15 });
            assert_eq!(
                next,
                ChildState::Withdrawing {
                    pid: 42,
                    since_epoch_ms: 0
                }
            );
            assert!(matches!(
                &actions[0],
                Action::RecordIntent(IntentAction::Stop { signal: 15, .. })
            ));
            assert_eq!(actions[1], Action::SendSignal(15));
        }
        let withdrawing = ChildState::Withdrawing {
            pid: 42,
            since_epoch_ms: 1_000,
        };
        assert_eq!(
            step(withdrawing.clone(), Event::GraceExpired),
            (withdrawing.clone(), vec![Action::Kill])
        );
        // A shutdown asked meanwhile changes nothing: the withdrawal is already a stop.
        assert_eq!(
            step(withdrawing.clone(), Event::StopRequested { signal: 2 }),
            (withdrawing.clone(), vec![])
        );
        let (next, actions) = step(
            withdrawing,
            Event::Died {
                class: ExitClass::Signaled {
                    signal: 15,
                    core_dumped: false,
                },
            },
        );
        assert_eq!(next, ChildState::Withdrawn);
        assert_eq!(
            actions,
            vec![
                Action::OpenIncident,
                Action::WriteWitness,
                Action::CloseIncident(IncidentCloseKind::Stopped),
                Action::Exit,
            ]
        );
        assert!(
            !actions.contains(&Action::Decide),
            "never judged as a crash"
        );
        // A withdrawal asked of a child already being stopped, or already killed for a failed
        // readiness rung, changes nothing: that death is judged as it already would be.
        for state in [
            ChildState::Dying {
                pid: 42,
                since_epoch_ms: 1,
            },
            ChildState::ReadinessFailed {
                pid: 42,
                rung: 0,
                since_epoch_ms: 1,
            },
            ChildState::Withdrawn,
            ChildState::Idle,
        ] {
            assert_eq!(
                step(state.clone(), Event::WithdrawRequested { signal: 15 }),
                (state, vec![])
            );
        }
    }

    fn died(signal: i32) -> Event {
        Event::Died {
            class: ExitClass::Signaled {
                signal,
                core_dumped: false,
            },
        }
    }

    #[test]
    fn a_shed_request_stops_the_child_with_its_own_signal() {
        for state in [
            ChildState::Booting { pid: 42, rung: 0 },
            ChildState::Live { pid: 42 },
        ] {
            let (next, actions) = step(state, Event::ShedRequested { signal: 15 });
            assert_eq!(
                next,
                ChildState::Shedding {
                    pid: 42,
                    since_epoch_ms: 0
                }
            );
            assert!(matches!(
                &actions[0],
                Action::RecordIntent(IntentAction::Stop { signal: 15, .. })
            ));
            assert_eq!(actions[1], Action::SendSignal(15));
        }
    }

    #[test]
    fn a_shed_death_closes_its_incident_without_a_verdict() {
        let shedding = ChildState::Shedding {
            pid: 42,
            since_epoch_ms: 1_000,
        };
        let (next, actions) = step(shedding, died(15));
        assert_eq!(next, ChildState::Shed);
        assert_eq!(
            actions,
            vec![
                Action::OpenIncident,
                Action::WriteWitness,
                Action::CloseIncident(IncidentCloseKind::Stopped),
                Action::Exit,
            ]
        );
        assert!(!actions.contains(&Action::Decide), "never judged");
    }

    #[test]
    fn a_shed_that_outlasts_its_grace_is_killed() {
        let shedding = ChildState::Shedding {
            pid: 42,
            since_epoch_ms: 1_000,
        };
        assert_eq!(
            step(shedding.clone(), Event::GraceExpired),
            (shedding.clone(), vec![Action::Kill])
        );
        // A shutdown asked meanwhile changes nothing: the shed is already a stop.
        assert_eq!(
            step(shedding.clone(), Event::StopRequested { signal: 2 }),
            (shedding, vec![])
        );
    }

    #[test]
    fn a_shed_child_stays_shed_for_the_incarnation() {
        for event in [
            Event::SpawnRequested,
            Event::StopRequested { signal: 2 },
            Event::ShedRequested { signal: 15 },
            Event::GraceExpired,
            died(9),
        ] {
            assert_eq!(step(ChildState::Shed, event), (ChildState::Shed, vec![]));
        }
    }

    #[test]
    fn a_death_racing_a_shed_request_is_judged_as_a_death() {
        // The supervisor looks for a death before it reads a shed request: the death arrives
        // first, and it is judged.
        let (next, actions) = step(ChildState::Live { pid: 42 }, died(9));
        assert_eq!(next, ChildState::Dead);
        assert!(actions.contains(&Action::Decide), "{actions:?}");
        // The request it raced finds no running child, and changes nothing.
        for state in [
            ChildState::Dead,
            ChildState::Idle,
            ChildState::Dying {
                pid: 42,
                since_epoch_ms: 1,
            },
            ChildState::Withdrawing {
                pid: 42,
                since_epoch_ms: 1,
            },
            ChildState::ReadinessFailed {
                pid: 42,
                rung: 0,
                since_epoch_ms: 1,
            },
        ] {
            assert_eq!(
                step(state.clone(), Event::ShedRequested { signal: 15 }),
                (state, vec![])
            );
        }
    }

    #[test]
    fn illegal_transitions_are_no_ops() {
        assert_eq!(
            step(
                ChildState::Idle,
                Event::Died {
                    class: ExitClass::Exited { code: 1 },
                },
            ),
            (ChildState::Idle, vec![])
        );
    }
}
