use std::time::Duration;

// Debug Ark may hash the pinned executable twice before it reports readiness.
// A missing announcement after readiness gets three 30-second intervals.
pub(super) const STARTUP: Duration = Duration::from_secs(120);
pub(super) const STALE: Duration = Duration::from_secs(90);

/// The clock starts with the first reciprocal fold. The last fold in each
/// direction must be seen at or after the end of the window.
#[derive(Default)]
pub(super) struct Watch {
    first: Option<Duration>,
    sides: [(u64, Duration); 2],
}

impl Watch {
    pub(super) fn observe(
        &mut self,
        now: Duration,
        seq: Option<(u64, u64)>,
        window: Duration,
    ) -> Result<bool, String> {
        if self.first.is_none() && now >= STARTUP {
            return Err("peer trial did not start and exchange both ways in time".into());
        }
        let Some((left, right)) = seq else {
            if self.first.is_some() {
                return Err("peer trial lost readiness or did not exchange both ways".into());
            }
            return Ok(false);
        };
        let first = *self.first.get_or_insert(now);
        for ((previous, at), current) in self.sides.iter_mut().zip([left, right]) {
            if current < *previous || (now > first && now.saturating_sub(*at) > STALE) {
                return Err("peer trial exchange stalled or rewound".into());
            }
            if now == first || current > *previous {
                *previous = current;
                *at = now;
            }
        }
        Ok(self
            .sides
            .iter()
            .all(|(_, at)| at.saturating_sub(first) >= window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(t: u64) -> Duration {
        Duration::from_secs(t)
    }

    #[test]
    fn readiness_does_not_replace_exchange_or_shorten_the_window() {
        let mut watch = Watch::default();
        assert!(!watch.observe(secs(0), None, secs(120)).unwrap());
        assert!(!watch.observe(secs(20), Some((1, 2)), secs(120)).unwrap());
        assert!(!watch.observe(secs(90), Some((2, 3)), secs(120)).unwrap());
        assert!(!watch.observe(secs(139), Some((2, 3)), secs(120)).unwrap());
        assert!(!watch.observe(secs(140), Some((3, 3)), secs(120)).unwrap());
        assert!(watch.observe(secs(141), Some((3, 4)), secs(120)).unwrap());
    }

    #[test]
    fn absent_exchange_stale_heads_and_rewinds_fail() {
        let mut watch = Watch::default();
        assert!(!watch.observe(secs(100), None, secs(120)).unwrap());
        assert!(watch.observe(secs(120), None, secs(120)).is_err());
        assert!(watch.observe(secs(121), Some((1, 1)), secs(120)).is_err());
        for bad in [None, Some((2, 1)), Some((1, 3))] {
            let mut watch = Watch::default();
            watch.observe(secs(2), Some((2, 2)), secs(120)).unwrap();
            assert!(watch.observe(secs(3), bad, secs(120)).is_err());
        }
        let mut watch = Watch::default();
        watch.observe(secs(1), Some((2, 2)), secs(120)).unwrap();
        assert!(watch.observe(secs(92), Some((7, 2)), secs(120)).is_err());
    }
}
