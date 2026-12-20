//! Where a station read's seconds go, per leg, only when `EPR_FLOW_TIMING=1` (station
//! agents-arrive-briefed/Rollup-cost; design 2026-12-20 station roll-up read §10).
//!
//! A read opens one [`read`] guard; each leg it passes through opens a [`leg`] guard. When the
//! switch is on, each leg's wall time and call count accumulate in process memory, and when the
//! read's guard drops one summary goes to standard error: `timing <leg> calls=<n> ms=<total>` per
//! leg in the order the legs were first entered, then `timing total ms=<n>`. This module writes
//! nothing else, no file and no record, and never writes to standard output.
//!
//! Legs nest and may run on more than one thread, so their sum can exceed the total: a dotted name
//! (`declared.history`) is a part of the leg its prefix names. A leg's ms are inclusive of the legs
//! nested in it, and a leg entered inside itself (recursion) is timed once: on a thread only the
//! outermost entry of a name adds time, a nested entry adds a call. The summary's first line says
//! so. The switch is read once per process; when it is off a guard holds no start time, touches no
//! thread-local and its drop does nothing.

use std::{
    cell::RefCell,
    io::Write,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const NOTE: &str = "timing note: legs nest, ms are inclusive of nested legs; a leg entered inside itself is timed once\n";

thread_local! {
    /// Per leg name, how many entries of it are open on this thread.
    static DEPTH: RefCell<Vec<(&'static str, u32)>> = const { RefCell::new(Vec::new()) };
}

/// Open an entry of `name` on this thread; true when it is the outermost one.
fn enter(name: &'static str) -> bool {
    DEPTH
        .try_with(|d| {
            let mut d = d.borrow_mut();
            if let Some(entry) = d.iter_mut().find(|(n, _)| *n == name) {
                entry.1 += 1;
                false
            } else {
                d.push((name, 1));
                true
            }
        })
        .unwrap_or(false)
}

/// Close an entry of `name` on this thread.
fn exit(name: &'static str) {
    let _ = DEPTH.try_with(|d| {
        let mut d = d.borrow_mut();
        if let Some(i) = d.iter().position(|(n, _)| *n == name) {
            if d[i].1 <= 1 {
                d.swap_remove(i);
            } else {
                d[i].1 -= 1;
            }
        }
    });
}

/// Accumulated legs, in first-entered order: name, calls, total wall time.
pub(crate) struct Tally {
    legs: Mutex<Vec<(&'static str, u64, Duration)>>,
}

impl Tally {
    pub(crate) const fn new() -> Self {
        Self {
            legs: Mutex::new(Vec::new()),
        }
    }

    fn add(&self, name: &'static str, elapsed: Duration) {
        // A poisoned tally is a panicked reader's; the measure is lost, the read is not.
        let Ok(mut legs) = self.legs.lock() else {
            return;
        };
        if let Some(entry) = legs.iter_mut().find(|(n, ..)| *n == name) {
            entry.1 += 1;
            entry.2 += elapsed;
        } else {
            legs.push((name, 1, elapsed));
        }
    }

    /// The summary of every leg so far, then the total; the tally is emptied.
    fn drain(&self, total: Duration) -> String {
        let legs = self
            .legs
            .lock()
            .map(|mut legs| std::mem::take(&mut *legs))
            .unwrap_or_default();
        let mut out = String::from(NOTE);
        for (name, calls, elapsed) in legs {
            out.push_str(&format!(
                "timing {name} calls={calls} ms={}\n",
                elapsed.as_millis()
            ));
        }
        out.push_str(&format!("timing total ms={}\n", total.as_millis()));
        out
    }
}

static TALLY: Tally = Tally::new();
static ON: OnceLock<bool> = OnceLock::new();

/// Whether `EPR_FLOW_TIMING` is `1`; read once per process.
pub(crate) fn on() -> bool {
    *ON.get_or_init(|| std::env::var("EPR_FLOW_TIMING").is_ok_and(|v| v == "1"))
}

/// One pass through a named leg; its time is added when it drops.
#[must_use = "a leg is timed until its guard drops"]
pub(crate) struct Leg {
    tally: &'static Tally,
    name: &'static str,
    start: Option<Instant>,
    outermost: bool,
}

impl Drop for Leg {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            let elapsed = if self.outermost {
                start.elapsed()
            } else {
                Duration::ZERO
            };
            exit(self.name);
            self.tally.add(self.name, elapsed);
        }
    }
}

fn leg_in(tally: &'static Tally, enabled: bool, name: &'static str) -> Leg {
    let outermost = enabled && enter(name);
    Leg {
        tally,
        name,
        start: enabled.then(Instant::now),
        outermost,
    }
}

/// Time the leg `name` until the returned guard drops.
pub(crate) fn leg(name: &'static str) -> Leg {
    leg_in(&TALLY, on(), name)
}

/// Time `work` as the leg `name`.
pub(crate) fn time<T>(name: &'static str, work: impl FnOnce() -> T) -> T {
    let _leg = leg(name);
    work()
}

/// One whole read; its drop writes the summary to standard error.
#[must_use = "the summary is written when the read's guard drops"]
pub(crate) struct Read {
    tally: &'static Tally,
    start: Option<Instant>,
}

impl Read {
    /// The summary, once; `None` when the switch was off or it was already taken.
    fn report(&mut self) -> Option<String> {
        self.start
            .take()
            .map(|start| self.tally.drain(start.elapsed()))
    }
}

impl Drop for Read {
    fn drop(&mut self) {
        if let Some(text) = self.report() {
            // A closed standard error must not panic a drop; the summary is then lost.
            let _ = std::io::stderr().write_all(text.as_bytes());
        }
    }
}

fn read_in(tally: &'static Tally, enabled: bool) -> Read {
    Read {
        tally,
        start: enabled.then(Instant::now),
    }
}

/// Open a read; any legs left over from an earlier read in this process are discarded.
pub(crate) fn read() -> Read {
    let enabled = on();
    if enabled {
        TALLY.drain(Duration::ZERO);
    }
    read_in(&TALLY, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legs_accumulate_calls_and_time_and_format_one_line_each() {
        static T: Tally = Tally::new();
        let mut read = read_in(&T, true);
        drop(leg_in(&T, true, "ledger.decode"));
        drop(leg_in(&T, true, "ledger.decode"));
        T.add("declared", Duration::from_millis(3));
        T.add("declared", Duration::from_millis(4));
        let text = read.report().expect("an enabled read reports");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(format!("{}\n", lines[0]), NOTE);
        assert!(lines[1].starts_with("timing ledger.decode calls=2 ms="));
        assert_eq!(lines[2], "timing declared calls=2 ms=7");
        assert!(lines[3].starts_with("timing total ms="));
        assert!(read.report().is_none(), "a read reports once");
        assert_eq!(
            T.drain(Duration::ZERO),
            format!("{NOTE}timing total ms=0\n")
        );
    }

    #[test]
    fn a_leg_entered_inside_itself_is_timed_once() {
        static T: Tally = Tally::new();
        let outer = Instant::now();
        {
            let _a = leg_in(&T, true, "recursive");
            let _b = leg_in(&T, true, "recursive");
            std::thread::sleep(Duration::from_millis(3));
        }
        let elapsed = outer.elapsed();
        let legs = T.legs.lock().unwrap();
        let (_, calls, time) = legs[0];
        assert_eq!(calls, 2);
        assert!(time <= elapsed, "{time:?} counted more than {elapsed:?}");
    }

    #[test]
    fn switched_off_nothing_accumulates_and_nothing_is_emitted() {
        static T: Tally = Tally::new();
        let mut read = read_in(&T, false);
        drop(leg_in(&T, false, "crossed.binding"));
        assert!(read.report().is_none());
        assert!(T.legs.lock().unwrap().is_empty());
    }
}
