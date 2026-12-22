//! The roster root delegates only issuance for the named host itself. The
//! host must also consent to this exact commitment. No credential or device
//! condition is published, and neither signature confers a landing role.
use super::*;
use crate::device_key::DeviceKey;
use std::sync::Mutex;

const OFFER: &str = "live-contribution.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Charter {
    pub collective: String,
    pub readers: BTreeSet<String>,
    pub until: u64,
    pub slots: usize,
}

impl Charter {
    pub(super) fn new(collective: &str, slots: &str, days: &str, now: u64) -> PeerResult<Self> {
        let duration = days
            .parse::<u64>()
            .map_err(invalid)?
            .checked_mul(DAY)
            .ok_or_else(|| invalid("duration overflow"))?;
        Ok(Self {
            collective: collective.into(),
            readers: Default::default(),
            slots: slots.parse().map_err(invalid)?,
            until: now
                .checked_add(duration)
                .ok_or_else(|| invalid("expiry overflow"))?,
        })
    }
}

impl Terms {
    pub(super) fn current(&self, now: u64) -> bool {
        self.issued <= now
            && now < self.expires()
            && self.expires() <= i64::MAX as u64
            && self.standing.as_ref().is_none_or(|c| {
                self.repository == "repo:ethosengine/elohim"
                    && c.collective == "collective:ethosengine/elohim"
                    && c.readers.contains(&self.chain)
                    && self.hosts.is_subset(&c.readers)
                    && c.readers.len() <= CAP
                    && (1..=CAP).contains(&c.slots)
                    && DateTime::<Utc>::from_timestamp_millis(c.until as i64).is_some()
            })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Consent {
    commitment: String,
    slots: usize,
    signature: Vec<u8>,
}

/// The host and promise the stored sample of a consent names.
#[cfg(test)]
fn sample_host(device: String) -> ReaderHost {
    ReaderHost {
        device,
        household: None,
        device_kind: None,
        reader: true,
        reachable: true,
        room: [1; 32],
        commitment: "bafy-commitment".into(),
        expires_ms: 1_700_000_086_400_000,
        max_senders: 4,
    }
}

/// A consent with every field set, signed by `key` as [`accept`] signs one.
#[cfg(test)]
pub(crate) fn sample_consent(key: &DeviceKey) -> Vec<u8> {
    let slots = 2;
    serde_json::to_vec(&Consent {
        commitment: "bafy-commitment".into(),
        slots,
        signature: key.sign(&consent_bytes(&sample_host(key.did_key()), slots)),
    })
    .expect("consent JSON")
}

/// [`offer`] honours the consent in `dir` as `device`'s. It answers 0 for one it cannot verify.
#[cfg(test)]
pub(crate) fn read_consent(dir: &Path, bytes: &[u8], device: String) -> Result<(), String> {
    fs::write(dir.join(OFFER), bytes).map_err(|error| error.to_string())?;
    match offer(dir, &sample_host(device), true) {
        2 => Ok(()),
        slots => Err(format!("the consent to 2 slots read as {slots}")),
    }
}

fn consent_bytes(host: &ReaderHost, slots: usize) -> Vec<u8> {
    format!(
        "live-contribution@1\0{}\0{}\0{slots}",
        host.device, host.commitment
    )
    .into_bytes()
}

pub(super) fn accept(device: &Device, host: &ReaderHost, slots: &str) -> PeerResult<()> {
    let slots = slots.parse::<usize>().map_err(invalid)?;
    if slots > host.max_senders || host.device != device.key.did_key() {
        return Err(invalid("outside signed host limit"));
    }
    let offer = Consent {
        commitment: host.commitment.clone(),
        slots,
        signature: device.key.sign(&consent_bytes(host, slots)),
    };
    let path = device.peer_dir.join(OFFER);
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&tmp).map_err(invalid)?;
    f.write_all(&serde_json::to_vec(&offer).map_err(invalid)?)
        .map_err(invalid)?;
    f.sync_all().map_err(invalid)?;
    fs::rename(tmp, path).map_err(invalid)?;
    fs::File::open(&device.peer_dir)
        .and_then(|dir| dir.sync_all())
        .map_err(invalid)?;
    println!(
        "Accepted {slots} live-session slots for {}",
        host.commitment
    );
    Ok(())
}

pub(super) fn offer(dir: &Path, host: &ReaderHost, standing: bool) -> usize {
    let bytes = match fs::read(dir.join(OFFER)) {
        Ok(bytes) => bytes,
        Err(e) if !standing && e.kind() == std::io::ErrorKind::NotFound => return host.max_senders,
        Err(_) => return 0,
    };
    let Ok(c) = serde_json::from_slice::<Consent>(&bytes) else {
        return 0;
    };
    if c.commitment == host.commitment
        && c.slots <= host.max_senders
        && verifier()(&host.device, &consent_bytes(host, c.slots), &c.signature)
    {
        c.slots
    } else {
        0
    }
}

/// Short-lived authorization is bound to both the root promise and the
/// narrow local consent. Changing either invalidates the cached signature.
struct Credential {
    issued: u64,
    slots: usize,
    signature: Vec<u8>,
}
impl Credential {
    fn bytes(host: &ReaderHost, issued: u64, slots: usize) -> Vec<u8> {
        format!(
            "live-session-draw@1\0{}\0{}\0{issued}\0{slots}",
            host.commitment, host.device
        )
        .into_bytes()
    }
    fn issue(key: &DeviceKey, host: &ReaderHost, issued: u64, slots: usize) -> Option<Self> {
        if key.did_key() != host.device
            || issued >= host.expires_ms
            || slots == 0
            || slots > host.max_senders
        {
            return None;
        }
        Some(Self {
            issued,
            slots,
            signature: key.sign(&Self::bytes(host, issued, slots)),
        })
    }
    fn valid(&self, host: &ReaderHost, now: u64, slots: usize) -> bool {
        now < host.expires_ms
            && now.checked_sub(self.issued).is_some_and(|age| age < DAY)
            && self.slots == slots
            && slots > 0
            && slots <= host.max_senders
            && verifier()(
                &host.device,
                &Self::bytes(host, self.issued, slots),
                &self.signature,
            )
    }
}

pub(super) fn provider(
    device: &Device,
    host: ReaderHost,
    agreement: Agreement,
) -> Arc<dyn Fn() -> usize + Send + Sync> {
    provider_with_clock(device, host, agreement, super::super::unix_ms)
}
fn provider_with_clock(
    device: &Device,
    host: ReaderHost,
    agreement: Agreement,
    clock: impl Fn() -> u64 + Send + Sync + 'static,
) -> Arc<dyn Fn() -> usize + Send + Sync> {
    let dir = device.peer_dir.clone();
    let key_file = device.key.path().to_owned();
    let cache = Mutex::new(None::<Credential>);
    Arc::new(move || {
        let now = clock();
        let standing = agreement.terms.standing.is_some();
        if !agreement.terms.current(now)
            || !load(&dir.join(FILE)).is_ok_and(|a| {
                a.signature == agreement.signature
                    && a.terms.bytes().ok() == agreement.terms.bytes().ok()
            })
        {
            return 0;
        }
        let slots = offer(&dir, &host, standing);
        if !standing || slots == 0 {
            return slots;
        }
        let Ok(mut credential) = cache.lock() else {
            return 0;
        };
        if !credential
            .as_ref()
            .is_some_and(|c| c.valid(&host, now, slots))
        {
            let Ok(key) = DeviceKey::load(&key_file) else {
                return 0;
            };
            *credential = Credential::issue(&key, &host, now, slots);
        }
        if credential
            .as_ref()
            .is_some_and(|c| c.valid(&host, now, slots))
        {
            slots
        } else {
            0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_grant_expiry() {
        let bytes = r#"{"chain":"root","repository":"repo","issued":1,"hosts":["host"]}"#;
        let t: Terms = serde_json::from_str(bytes).unwrap();
        assert_eq!(serde_json::to_string(&t).unwrap(), bytes);
        assert!(t.current(DAY));
        assert!(!t.current(DAY + 1));
        assert!(!t.current(0));
    }

    #[test]
    fn credential_day_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let key = DeviceKey::load_or_generate(&dir.path().join("host")).unwrap();
        let other = DeviceKey::load_or_generate(&dir.path().join("other")).unwrap();
        let mut host = ReaderHost {
            device: key.did_key(),
            household: None,
            device_kind: None,
            reader: true,
            reachable: true,
            room: [1; 32],
            commitment: "promise".into(),
            expires_ms: DAY * 2,
            max_senders: 4,
        };
        assert_eq!(offer(dir.path(), &host, true), 0);
        let old = Credential::issue(&key, &host, 0, 2).unwrap();
        assert!(old.valid(&host, DAY - 1, 2));
        assert!(!old.valid(&host, DAY, 2));
        assert!(!old.valid(&host, 1, 3));
        assert!(Credential::issue(&other, &host, DAY, 2).is_none());
        assert!(Credential::issue(&key, &host, DAY, 5).is_none());
        let fresh = Credential::issue(&key, &host, DAY, 2).unwrap();
        assert!(fresh.valid(&host, DAY, 2));
        assert!(!fresh.valid(&host, DAY * 2, 2));
        use std::sync::atomic::{AtomicU64, Ordering};
        let chain = other.did_key();
        let d = Device {
            key,
            peer_dir: dir.path().into(),
            lineage: crate::actor::StewardLineage {
                handle: "fixture".into(),
                chain_root: chain.clone(),
                roster: dir.path().join("roster"),
            },
        };
        let terms = Terms {
            chain: chain.clone(),
            repository: "repo:ethosengine/elohim".into(),
            issued: 0,
            hosts: [host.device.clone()].into(),
            standing: Some(Charter {
                collective: "collective:ethosengine/elohim".into(),
                readers: [chain, host.device.clone()].into(),
                slots: 4,
                until: DAY * 2,
            }),
        };
        let agreement = Agreement {
            signature: other.sign(&terms.bytes().unwrap()),
            terms,
        };
        fs::write(
            dir.path().join(FILE),
            serde_json::to_vec(&agreement).unwrap(),
        )
        .unwrap();
        let time = Arc::new(AtomicU64::new(0));
        let t = time.clone();
        let draw = provider_with_clock(&d, host.clone(), agreement, move || {
            t.load(Ordering::SeqCst)
        });
        assert_eq!(draw(), 0);
        accept(&d, &host, "2").unwrap();
        assert_eq!(draw(), 2);
        time.store(DAY, Ordering::SeqCst);
        // No issuer key at expiry means no draw. Restore it to demonstrate
        // automatic fresh issuance under the unchanged standing consent.
        fs::rename(dir.path().join("host"), dir.path().join("offline")).unwrap();
        assert_eq!(draw(), 0);
        fs::rename(dir.path().join("offline"), dir.path().join("host")).unwrap();
        assert_eq!(draw(), 2);
        accept(&d, &host, "0").unwrap();
        assert_eq!(draw(), 0);
        accept(&d, &host, "1").unwrap();
        assert_eq!(draw(), 1);
        time.store(DAY * 2, Ordering::SeqCst);
        assert_eq!(draw(), 0);
        host.commitment = "different recipient".into();
        assert!(!fresh.valid(&host, DAY, 2));
    }
}
