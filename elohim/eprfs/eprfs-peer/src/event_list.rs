//! How full a device's event list is.
//!
//! The list at `channel/events` is one tree node. Past [`TreeLimits::max_node_bytes`] it cannot be
//! projected, and nothing new of that device crosses. This module says how close each device is:
//! this one from the node its projection encodes, a sibling from the listing verified here, so a
//! sibling on an older build is watched too.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use elohim_epr_rea::FlowEvent;
use eprfs_core::TreeLimits;
use serde::{Deserialize, Serialize};

use crate::allow::via_device;
use crate::blob_mount::rfc3339_utc;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The shorter span a rate is read over, in days. With less history there is no estimate.
const WEEK: u64 = 7;

/// The longest span a rate is read over, in days.
const FORTNIGHT: u64 = 14;

/// A list this full, in percent, is warned about.
const WARN_PERCENT: u64 = 50;

/// A split list this full, in percent, is warned about. Just before the next part is cut the main list
/// is 53 percent full, and the cut makes room.
const WARN_PERCENT_SPLIT: u64 = 75;

/// A list with fewer days left than this is warned about.
const WARN_DAYS: u64 = 30;

/// From this many percent on, a sibling's next list may be over the limit, and is never announced.
const EDGE_PERCENT: u64 = 99;

/// The daemon logs a warning again at each further step of this many percent.
const WARN_STEP: u64 = 5;

/// An estimate past this many days is given as "over a year".
const MOST_DAYS: u64 = 365;

/// One device's event list as last measured here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventList {
    /// Every event of that device that crosses.
    pub events: u64,
    /// The encoded list, in bytes.
    pub bytes: u64,
    /// The most bytes the list may have.
    pub limit: u64,
    /// This device's clock when the size was measured, unix milliseconds.
    pub at: u64,
    /// How fast the list grew before that.
    #[serde(default)]
    pub pace: Pace,
    /// How many parts stand beside the list at `channel/events`. With parts, the size here is that
    /// of the fullest list read. An older epr ignores this field.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parts: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// How many of one device's events are recent, by the time each event states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pace {
    /// Events in this device's log, whatever time they state.
    pub held: u64,
    /// Of those, the events of the last 7 days.
    pub week: u64,
    /// The events of the last 14 days.
    pub fortnight: u64,
    /// How many days the oldest event of the last 14 days reaches back, a part day counted whole.
    pub span_days: u64,
}

impl EventList {
    /// How full the list is, in whole percent.
    pub fn percent(&self) -> u64 {
        self.bytes.saturating_mul(100) / self.limit.max(1)
    }

    /// Whether one more event does not fit.
    pub fn is_full(&self) -> bool {
        self.bytes.saturating_add(self.bytes / self.events.max(1)) > self.limit
    }

    /// Days until the list is full, at the faster and the slower of the two rates; no second
    /// number when the slower rate is zero. `None` with under 7 days of history, with no growth,
    /// with parts (a list that is split does not fill at the rate of the device), or while the
    /// events held here and the list differ by over a tenth. Too few held gives a rate
    /// too low; too many, as when that device stops crossing a kind, one too high.
    pub fn days_left(&self) -> Option<(u64, Option<u64>)> {
        let pace = &self.pace;
        if self.parts > 0
            || pace.span_days <= WEEK
            || pace.held.abs_diff(self.events) > self.events / 10
        {
            return None;
        }
        let room = self
            .limit
            .saturating_sub(self.bytes)
            .saturating_mul(self.events)
            / self.bytes.max(1);
        let days = |events: u64, span: u64| room.saturating_mul(span).checked_div(events);
        match (days(pace.week, WEEK), days(pace.fortnight, pace.span_days)) {
            (Some(a), Some(b)) => Some((a.min(b), Some(a.max(b)))),
            (Some(a), None) | (None, Some(a)) => Some((a, None)),
            (None, None) => None,
        }
    }

    /// Whether a person should hear about it now.
    pub fn is_low(&self) -> bool {
        let warn = if self.parts > 0 {
            WARN_PERCENT_SPLIT
        } else {
            WARN_PERCENT
        };
        self.percent() >= warn || self.days_left().is_some_and(|(days, _)| days < WARN_DAYS)
    }

    /// The size, the days left and the age of the measurement, in one line.
    pub fn line(&self, now_ms: u64) -> String {
        let (state, left) = if self.is_full() {
            ("FULL".to_string(), String::new())
        } else {
            (format!("{}% full", self.percent()), self.left())
        };
        let measured = if self.at > now_ms {
            "before this clock was set back".to_string()
        } else {
            let secs = (now_ms - self.at) / 1_000;
            match secs {
                0..=119 => format!("{secs}s ago"),
                120..=7_199 => format!("{}min ago", secs / 60),
                7_200..=172_799 => format!("{}h ago", secs / 3_600),
                _ => format!("{} days ago", secs / DAY.as_secs()),
            }
        };
        let fullest = match self.parts {
            0 => String::new(),
            1 => " (the fullest read of its main list and 1 part)".to_string(),
            parts => format!(" (the fullest read of its main list and {parts} parts)"),
        };
        format!(
            "event list {state}: {} of {} bytes, {} events{fullest}{left}; measured {measured}",
            grouped(self.bytes),
            grouped(self.limit),
            grouped(self.events)
        )
    }

    fn left(&self) -> String {
        let Some((low, high)) = self.days_left() else {
            return "; no estimate of the days left".to_string();
        };
        let left = match high {
            _ if low >= MOST_DAYS => "over a year".to_string(),
            Some(high) if high == low => format!("about {low} days"),
            Some(high) if high < MOST_DAYS => format!("{low} to {high} days"),
            _ => format!("{low} days or more"),
        };
        format!(
            "; {left} left at the rate of the last {WEEK} and {} days",
            self.pace.span_days
        )
    }

    /// What to do about it, when [`Self::is_low`]. "That device" is the one whose list it is.
    pub fn advice(&self) -> Option<String> {
        if self.is_full() {
            Some(
                "nothing new of that device crosses once its list is full, a stop on peer landing \
                 included. Do not restart its peer daemon: until its list fits again it would \
                 announce nothing. Tell the steward. If the running daemon of every admitted device \
                 reads parts, set `\"event_parts\": \"on\"` under berth.channel in the policy file \
                 that `epr peer status` on that device names on its `rules:` line: it splits the \
                 list and needs no restart. The other way has a price: take `note` out of `dev-berth-events@1` under berth.channel.crosses in the same \
                 file. It then \
                 also refuses the notes of other devices, so it cannot tell whether peer landing \
                 is stopped and admits no landing until `note` is back"
                    .to_string(),
            )
        } else if self.is_low() {
            let edge = if self.percent() >= EDGE_PERCENT {
                " It may already be full: a list over the limit is never announced, so other \
                 devices keep showing its last size. Read `epr peer status` on that device."
            } else {
                ""
            };
            Some(format!(
                "when the list is full, nothing new of that device crosses.{edge} Send fewer \
                 `berth say` notes from it, and tell the steward. Once the running daemon of every \
                 admitted device reads parts, `\"event_parts\": \"on\"` under berth.channel in that \
                 device's policy file splits its list from 16,384 events on. `epr peer status` there says \
                 whether it is on"
            ))
        } else {
            None
        }
    }
}

/// `n` with a comma between each three digits.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Record that `device`'s list was measured at `at` with this `(events, bytes)`, beside `parts`.
pub(crate) fn record_size(
    lists: &mut BTreeMap<String, EventList>,
    device: &str,
    (events, bytes): (u64, u64),
    parts: u64,
    limits: &TreeLimits,
    at: u64,
) {
    let list = lists.entry(device.to_string()).or_default();
    *list = EventList {
        events,
        bytes,
        limit: u64::try_from(limits.max_node_bytes).unwrap_or(u64::MAX),
        at,
        pace: list.pace,
        parts,
    };
}

/// What one projection reads about every device's list, from the events it has already parsed.
#[derive(Debug)]
pub(crate) struct ListReading {
    /// The start of today's reading and of each of the 14 days before it, newest first.
    days: Vec<String>,
    own: Pace,
    siblings: BTreeMap<String, Pace>,
    /// This device's `(events, bytes)`, set as soon as its list is encoded, over the limit or not.
    pub(crate) own_size: Option<(u64, u64)>,
    /// How many parts this device's list is split into, beside `channel/events`.
    pub(crate) parts: u64,
}

impl ListReading {
    pub(crate) fn at(now: SystemTime) -> ListReading {
        let days = (0..=FORTNIGHT)
            .map(|day| Duration::from_secs(day * DAY.as_secs()))
            .map(|ago| rfc3339_utc(now.checked_sub(ago).unwrap_or(UNIX_EPOCH)))
            .collect();
        ListReading {
            days,
            own: Pace::default(),
            siblings: BTreeMap::new(),
            own_size: None,
            parts: 0,
        }
    }

    /// Count an event folded from another device.
    pub(crate) fn sibling(&mut self, event: &FlowEvent) {
        if let Some(device) = via_device(event) {
            if !self.siblings.contains_key(device) {
                self.siblings.insert(device.to_string(), Pace::default());
            }
            if let Some(pace) = self.siblings.get_mut(device) {
                count(pace, &self.days, &event.occurred_at);
            }
        }
    }

    /// Count an event of this device that crosses.
    pub(crate) fn own(&mut self, event: &FlowEvent) {
        count(&mut self.own, &self.days, &event.occurred_at);
    }

    /// Put what was read in `lists`. Nothing is recorded when this device's list was not encoded:
    /// the sizes held before then keep the time they were measured.
    pub(crate) fn record(
        self,
        lists: &mut BTreeMap<String, EventList>,
        device: &str,
        limits: &TreeLimits,
        at: u64,
    ) {
        let Some(size) = self.own_size else {
            return;
        };
        record_size(lists, device, size, self.parts, limits, at);
        for (device, pace) in self.siblings.into_iter().chain([(device.into(), self.own)]) {
            if let Some(list) = lists.get_mut(&device) {
                list.pace = pace;
            }
        }
    }
}

/// Count one event stated at `at` (RFC 3339, UTC). One from after now is held and is not recent.
fn count(pace: &mut Pace, days: &[String], at: &str) {
    pace.held += 1;
    if days.first().is_none_or(|now| at > now.as_str()) {
        return;
    }
    let Some(day) = (1..)
        .zip(days.iter().skip(1))
        .find(|(_, start)| at >= start.as_str())
    else {
        return;
    };
    pace.fortnight += 1;
    pace.span_days = pace.span_days.max(day.0);
    if day.0 <= WEEK {
        pace.week += 1;
    }
}

/// When the daemon last logged each device's list, and at which step.
#[derive(Debug, Default)]
pub(crate) struct ListWarnings(BTreeMap<String, (Instant, u64)>);

impl ListWarnings {
    /// Whether `device`'s list is to be logged now: once a day while it is low, and at once at each
    /// further step. [`Instant`] never goes back, so a clock set back does not repeat it.
    pub(crate) fn due(&mut self, device: &str, list: &EventList, now: Instant) -> bool {
        if !list.is_low() {
            return false;
        }
        let step = list.percent() / WARN_STEP;
        let due = self
            .0
            .get(device)
            .is_none_or(|(at, logged)| now.saturating_duration_since(*at) >= DAY || step > *logged);
        if due {
            self.0.insert(device.to_string(), (now, step));
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u64 = 4 * 1024 * 1024;

    fn list(events: u64, week: u64, fortnight: u64, span_days: u64) -> EventList {
        EventList {
            events,
            bytes: events * 137 + 21,
            limit: LIMIT,
            at: 10_000,
            pace: Pace {
                held: events,
                week,
                fortnight,
                span_days,
            },
            parts: 0,
        }
    }

    /// A pace read from events stated `ages` days before `now`.
    fn pace(now: SystemTime, ages: &[f64]) -> Pace {
        let reading = ListReading::at(now);
        let mut pace = Pace::default();
        for age in ages {
            let at = if *age < 0.0 {
                now + DAY.mul_f64(-age)
            } else {
                now - DAY.mul_f64(*age)
            };
            count(&mut pace, &reading.days, &rfc3339_utc(at));
        }
        pace
    }

    #[test]
    fn the_days_left_are_a_range_and_need_a_week_of_history() {
        // 771 and 604 a day, as measured on Shem.
        assert_eq!(
            list(17_310, 5_397, 8_456, 14).days_left(),
            Some((17, Some(22)))
        );
        assert_eq!(list(17_310, 5_397, 5_397, 7).days_left(), None);
        assert_eq!(list(17_310, 0, 0, 0).days_left(), None);
        // Nothing this week, something the week before.
        let slowing = list(17_310, 0, 700, 14);
        assert_eq!(slowing.days_left(), Some((266, None)));
        assert!(slowing.line(0).contains("; 266 days or more left"));
        assert!(list(100, 1, 1, 9).line(0).contains("; over a year left"));
        // A rate from half the list would be half the rate.
        let mut partly = list(17_310, 5_397, 8_456, 14);
        partly.pace.held = 8_000;
        assert_eq!(partly.days_left(), None);
        // That device stops crossing `note`: its list shrinks, and its notes are still held here.
        let mut narrowed = list(11_214, 5_505, 8_508, 14);
        narrowed.pace.held = 17_364;
        assert_eq!(narrowed.days_left(), None);
        assert!(!narrowed.is_low() && narrowed.advice().is_none());
        // A few events more or fewer than the list still give a rate.
        for held in [17_000, 17_600] {
            partly.pace.held = held;
            assert!(partly.days_left().is_some(), "{held}");
        }
    }

    #[test]
    fn only_a_full_list_is_told_the_costly_way_to_make_room_and_its_price() {
        let advice = |events| list(events, 0, 0, 0).advice().expect("low");
        let doubt = "It may already be full";
        for (events, doubted) in [(17_310, false), (30_600, true), (30_615, false)] {
            let advice = advice(events);
            assert!(!advice.contains("pool-policy.json"), "{advice}");
            assert_eq!(advice.contains(doubt), doubted, "{events}: {advice}");
            // The list that decides what a device sends also decides what it accepts, so taking a
            // kind out makes the device deaf to it. That is never advised while there is room.
            let costly = list(events, 0, 0, 0).is_full();
            assert_eq!(advice.contains("take `note` out"), costly, "{advice}");
            // The way without that price is named, and first.
            let parts = advice.find("event_parts").expect("the switch");
            assert!(
                !costly || Some(parts) < advice.find("take `note` out"),
                "{advice}"
            );
            assert_eq!(
                advice.contains("cannot tell whether peer landing is stopped"),
                costly,
                "{advice}"
            );
        }
    }

    #[test]
    fn no_size_or_rate_overflows_or_divides_by_zero() {
        for value in [0, 1, u64::MAX] {
            for other in [0, 1, u64::MAX] {
                let odd = EventList {
                    events: value,
                    bytes: other,
                    limit: value,
                    at: other,
                    pace: Pace {
                        held: u64::MAX,
                        week: other,
                        fortnight: value,
                        span_days: u64::MAX,
                    },
                    parts: other,
                };
                let _ = (odd.line(value), odd.advice(), odd.is_low());
            }
        }
    }

    #[test]
    fn a_pace_counts_only_the_days_its_clock_has_seen() {
        let now = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        let read = pace(now, &[0.0, 0.5, 6.9, 7.1, 13.9, 14.5, 9_000.0, -1.0]);
        assert_eq!(
            read,
            Pace {
                held: 8,
                week: 3,
                fortnight: 5,
                span_days: 14
            }
        );
        // An old stray does not make three days of history a fortnight of it.
        assert_eq!(pace(now, &[1.0, 2.0, 9_000.0]).span_days, 2);
        // A clock set back to its start sees every event as later than now.
        assert_eq!(pace(UNIX_EPOCH, &[-1.0, -20.0]).fortnight, 0);
        // The odd stamps a log holds: none, and one with a fraction.
        let reading = ListReading::at(now);
        let mut odd = Pace::default();
        count(&mut odd, &reading.days, "");
        count(
            &mut odd,
            &reading.days,
            &reading.days[3].replace('Z', ".250Z"),
        );
        assert_eq!((odd.held, odd.fortnight), (2, 1));
    }

    #[test]
    fn an_age_is_never_shown_as_newer_than_it_is() {
        let list = list(100, 0, 0, 0);
        assert!(list.line(22_000).ends_with("measured 12s ago"));
        assert!(list
            .line(10_000 + 3 * 86_400_000)
            .ends_with("measured 3 days ago"));
        assert!(list
            .line(9_999)
            .ends_with("measured before this clock was set back"));
    }

    #[test]
    fn a_low_list_is_logged_once_a_day_and_at_each_further_step() {
        let start = Instant::now();
        let mut warnings = ListWarnings::default();
        let mut due = |events, hours: u64| {
            let at = start + Duration::from_secs(hours * 3_600);
            warnings.due("a", &list(events, 0, 0, 0), at)
        };
        assert!(!due(15_000, 0), "49%");
        assert!(due(15_400, 0), "50%");
        assert!(!due(15_400, 0) && !due(15_400, 23));
        assert!(!due(16_500, 23), "53%");
        assert!(due(16_900, 23), "55%");
        assert!(
            !due(16_500, 24) && !due(16_900, 24),
            "back and forth over a step"
        );
        assert!(due(16_900, 47), "a day later");

        // 30% full, and 15 days left.
        let fast = list(9_200, 9_100, 9_200, 9);
        assert!(fast.percent() < WARN_PERCENT);
        assert!(ListWarnings::default().due("a", &fast, start));
    }

    #[test]
    fn a_list_with_parts_says_so_and_gives_no_days() {
        let mut list = list(17_310, 5_397, 8_456, 14);
        assert!(list.days_left().is_some() && !list.line(0).contains("part"));
        assert!(!serde_json::to_string(&list).unwrap().contains("parts"));
        list.parts = 3;
        assert_eq!(list.days_left(), None);
        let line = list.line(0);
        assert!(
            line.contains("17,310 events (the fullest read of its main list and 3 parts); no"),
            "{line}"
        );
    }

    /// Just before a part is cut the main list holds 16,383 events, which is over half full.
    #[test]
    fn a_split_list_is_not_warned_about_before_its_next_cut() {
        let mut list = list(16_383, 0, 0, 0);
        assert_eq!(list.percent(), 53);
        assert!(list.advice().expect("one list").contains("event_parts"));
        list.parts = 1;
        assert_eq!(list.advice(), None);
        list.bytes = LIMIT / 4 * 3;
        assert!(list.is_low(), "a part never gets this large");
    }

    #[test]
    fn a_reading_without_a_size_leaves_what_was_measured() {
        let measured = list(100, 10, 20, 14);
        let mut lists = BTreeMap::from([("own".to_string(), measured)]);
        let mut reading = ListReading::at(SystemTime::now());
        reading.own.held = 5;
        reading.record(&mut lists, "own", &TreeLimits::default(), 99_000);
        assert_eq!(lists["own"], measured);

        // A sibling's new size keeps the pace until the next projection reads it.
        record_size(
            &mut lists,
            "own",
            (200, 27_421),
            0,
            &TreeLimits::default(),
            50_000,
        );
        assert_eq!(
            (lists["own"].at, lists["own"].pace),
            (50_000, measured.pace)
        );
    }
}
