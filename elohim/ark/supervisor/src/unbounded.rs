//! The driver that stands in for the bounding driver where it does not run: on a platform with
//! no cgroups, and wherever the operator declined enforcement (`ARK_ENFORCEMENT=off`).
//!
//! It starts every child exactly as [`NativeDriver`] does and bounds nothing. A child that
//! declares a bound gets an [`Enforcement`] at tier `None` naming every declared resource as not
//! applied, with the reason this driver was made with ([`NotApplied::NoCgroupOnThisPlatform`] or
//! [`NotApplied::DeclinedByOperator`]), so the passport says what happened rather than nothing; a
//! child that requires a tier above `None` is refused by [`crate::driver::require_tier`] before
//! anything runs. A child that declares no bound has nothing to decline and is started, and
//! recorded, exactly as the native driver starts and records it.

use ark_core::{
    berth::Berth,
    enforce::{child_bound, unbounded, NotApplied},
    exit::ExitClass,
    manifest::{ChildSpec, RuntimeEnvelope},
    sample::ProcessSample,
};

use crate::{
    driver::{require_tier, Driver, DriverError, Fingerprint, Settled, Started},
    native::NativeDriver,
};

/// Starts children like [`NativeDriver`] and records, for a bounded child, that nothing held it.
#[derive(Debug)]
pub struct UnboundedDriver {
    native: NativeDriver,
    envelope: Option<RuntimeEnvelope>,
    why: NotApplied,
}

impl UnboundedDriver {
    /// The same constructor shape as the Linux bounding driver's: no cgroups on this platform.
    pub fn sense(_berth: &Berth, envelope: Option<RuntimeEnvelope>) -> Self {
        Self {
            native: NativeDriver,
            envelope,
            why: NotApplied::NoCgroupOnThisPlatform,
        }
    }

    /// The driver for an ark whose operator declined enforcement (`ARK_ENFORCEMENT=off`): every
    /// declared resource is recorded as [`NotApplied::DeclinedByOperator`].
    pub fn declined_by_operator(envelope: Option<RuntimeEnvelope>) -> Self {
        Self {
            native: NativeDriver,
            envelope,
            why: NotApplied::DeclinedByOperator,
        }
    }
}

impl Driver for UnboundedDriver {
    fn memory_pressure(&self) -> ark_core::shed::Pressure {
        self.native.memory_pressure()
    }

    fn fingerprint(&self) -> Fingerprint {
        self.native.fingerprint()
    }

    fn provides(&self) -> host_contract::Provides {
        self.native.provides()
    }

    fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<Started, DriverError> {
        let bound = child_bound(self.envelope.as_ref(), spec.quota.as_ref());
        let enforcement = require_tier(bound.require.as_ref(), unbounded(&bound, self.why))?;
        let mut started = self.native.start(spec, berth)?;
        if bound.declares_anything() {
            started.enforcement = Some(enforcement);
        }
        Ok(started)
    }

    fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
        self.native.signal(pid, signal)
    }

    fn stats(&self, pid: u32) -> Option<ProcessSample> {
        self.native.stats(pid)
    }

    fn running_artifact_sha256(&self, pid: u32) -> Option<String> {
        self.native.running_artifact_sha256(pid)
    }

    fn settle(&self, pid: u32, class: ExitClass) -> Settled {
        self.native.settle(pid, class)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
    };

    use ark_core::{
        enforce::{Applied, BoundResource},
        manifest::{ArtifactRef, ProcessQuota, StdinSource},
        passport::EffectiveTier,
    };

    use super::*;

    const SHELL: &str = "/bin/sh";

    #[test]
    fn a_bounded_child_starts_at_tier_none_and_says_nothing_held_it() {
        let data = tempfile::tempdir().unwrap();
        let berth = Berth {
            data_root: data.path().to_path_buf(),
            artifacts: BTreeMap::from([("child".to_string(), PathBuf::from(SHELL))]),
            ..Berth::default()
        };
        let spec = ChildSpec {
            name: "child".into(),
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: crate::native::sha256_file(Path::new(SHELL)).unwrap(),
                bytes: None,
            },
            argv: vec!["{artifact}".into(), "-c".into(), "exit 0".into()],
            stdin: StdinSource::Null,
            quota: Some(ProcessQuota {
                memory_max_bytes: Some(1 << 25),
                ..ProcessQuota::default()
            }),
            ..ChildSpec::default()
        };
        let driver = UnboundedDriver::sense(&berth, None);
        let started = driver.start(&spec, &berth).unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::None);
        assert_eq!(enforcement.resources[0].resource, BoundResource::Memory);
        assert_eq!(
            enforcement.resources[0].applied,
            Applied::NotApplied {
                why: NotApplied::NoCgroupOnThisPlatform
            }
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
    }

    fn shell_child(
        script: &str,
        quota: Option<ProcessQuota>,
    ) -> (tempfile::TempDir, Berth, ChildSpec) {
        let data = tempfile::tempdir().unwrap();
        let berth = Berth {
            data_root: data.path().to_path_buf(),
            artifacts: BTreeMap::from([("child".to_string(), PathBuf::from(SHELL))]),
            ..Berth::default()
        };
        let spec = ChildSpec {
            name: "child".into(),
            artifact: ArtifactRef::Pinned {
                cid: None,
                sha256: crate::native::sha256_file(Path::new(SHELL)).unwrap(),
                bytes: None,
            },
            argv: vec!["{artifact}".into(), "-c".into(), script.into()],
            stdin: StdinSource::Null,
            quota,
            ..ChildSpec::default()
        };
        (data, berth, spec)
    }

    #[test]
    fn declined_by_the_operator_a_bounded_child_runs_at_tier_none_and_says_why() {
        let (_data, berth, spec) = shell_child(
            "exit 0",
            Some(ProcessQuota {
                memory_max_bytes: Some(1 << 25),
                ..ProcessQuota::default()
            }),
        );
        let driver = UnboundedDriver::declined_by_operator(None);
        let started = driver.start(&spec, &berth).unwrap();
        let enforcement = started.enforcement.clone().unwrap();
        assert_eq!(enforcement.tier, EffectiveTier::None);
        assert_eq!(
            enforcement.resources[0].applied,
            Applied::NotApplied {
                why: NotApplied::DeclinedByOperator
            }
        );
        let _ = crate::reaper::reap_with_rusage(started.pid);
    }

    #[test]
    fn declined_by_the_operator_a_required_tier_is_refused_before_anything_runs() {
        let (data, berth, spec) = shell_child(
            "touch ran",
            Some(ProcessQuota {
                memory_max_bytes: Some(1 << 25),
                require_tier: Some(EffectiveTier::Bounded),
                ..ProcessQuota::default()
            }),
        );
        let driver = UnboundedDriver::declined_by_operator(None);
        match driver.start(&spec, &berth) {
            Err(DriverError::TierRefused(enforcement)) => {
                assert_eq!(enforcement.tier, EffectiveTier::None);
                assert_eq!(enforcement.refused_below, Some(EffectiveTier::Bounded));
                assert_eq!(
                    enforcement.resources[0].applied,
                    Applied::NotApplied {
                        why: NotApplied::DeclinedByOperator
                    }
                );
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(!data.path().join("ran").exists());
    }

    #[test]
    fn declined_by_the_operator_an_unbounded_child_is_recorded_as_the_native_driver_records_it() {
        let (_data, berth, spec) = shell_child("exit 0", None);
        let started = UnboundedDriver::declined_by_operator(None)
            .start(&spec, &berth)
            .unwrap();
        assert!(started.enforcement.is_none());
        let _ = crate::reaper::reap_with_rusage(started.pid);
    }
}
