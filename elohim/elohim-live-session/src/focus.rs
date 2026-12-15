//! A signed, replaceable station focus. Each frame renews its authenticated device join.
//! The adapter bounds network reads, supplies clocks and checks current device admission
//! plus the device signature. Hosts relay the original bytes without obtaining signing keys.

use crate::{Body, Dropped, Frame, Limits, Register, SessionId, EXPIRY_MS};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// A device roster and repository together identify the scope. Length framing keeps
/// arbitrary names unambiguous, including names shared with an isolated fixture.
pub fn room(chain: &str, repo: &str) -> SessionId {
    let mut hash = Sha256::new();
    hash.update(b"elohim/station-room/v1\0");
    hash.update((chain.len() as u64).to_be_bytes());
    hash.update(chain.as_bytes());
    hash.update(repo.as_bytes());
    SessionId::for_document(&hash.finalize())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Focus {
    pub room: SessionId,
    pub device: String,
    pub session: String,
    pub generation: u64,
    pub seq: u64,
    pub issued_ms: u64,
    /// The whole current focus. None is an explicit leave.
    pub station: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignedFocus {
    pub focus: Focus,
    pub signature: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Invalid,
    Unauthenticated,
    Expired,
    Replay,
    Register(Dropped),
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:@+".contains(&b))
}

impl Focus {
    fn message(&self) -> Result<Vec<u8>, Reject> {
        let valid = self.station.as_deref().is_none_or(|s| {
            s.len() <= 256
                && s.strip_prefix("station:")
                    .and_then(|a| a.split_once('/'))
                    .is_some_and(|(habit, station)| name(habit) && name(station))
        });
        if !valid
            || self.device.len() > 128
            || self.session.len() > 128
            || !name(&self.device)
            || !name(&self.session)
            || self.generation == 0
            || self.seq == 0
            || self.issued_ms == 0
        {
            return Err(Reject::Invalid);
        }
        let mut bytes = b"elohim/station-focus/v1\0".to_vec();
        serde_json::to_writer(&mut bytes, self).map_err(|_| Reject::Invalid)?;
        Ok(bytes)
    }

    pub fn sign(self, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> Result<SignedFocus, Reject> {
        let signature = sign(&self.message()?);
        if signature.len() != 64 {
            return Err(Reject::Invalid);
        }
        Ok(SignedFocus {
            focus: self,
            signature,
        })
    }

    fn slot(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.room.0);
        hash.update(self.device.as_bytes());
        hash.update([0]);
        hash.update(self.session.as_bytes());
        format!("{:x}", hash.finalize())
    }
}

/// Private checkpoint. Contains no passing values, device names, or session labels.
/// Persist atomically before forwarding or presenting a successfully received frame.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Replay(BTreeMap<String, Watermark>);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Watermark {
    generation: u64,
    seq: u64,
    until: u64,
}

/// One register for all ingress paths. A path closing never forgets a sender's counter.
/// Sender count, per-sender traffic and values are bounded by the same limits as direct sessions.
#[derive(Clone, Debug)]
pub struct Board {
    register: Register,
    limits: Limits,
    replay: Replay,
    frames: BTreeMap<String, (SignedFocus, u64)>,
}

impl Board {
    pub fn new(room: SessionId, limits: Limits, replay: Replay) -> Self {
        Self {
            register: Register::with_limits(room, limits),
            limits,
            replay,
            frames: BTreeMap::new(),
        }
    }

    pub fn replay(&self) -> &Replay {
        &self.replay
    }

    pub fn retain(&mut self, mut admitted: impl FnMut(&str) -> bool) {
        self.frames.retain(|slot, (f, _)| {
            if admitted(&f.focus.device) {
                true
            } else {
                // Erase both copies of the disclosed value, preserving the replay fence.
                self.register.connection_closed(slot);
                false
            }
        });
    }

    /// Clear passing values on expiry, retaining only replay fences through the signed
    /// lifetime of any delayed packet. Call on a timer while receiving a session.
    pub fn expire(&mut self, wall_ms: u64, now_ms: u64) {
        self.frames.retain(|slot, (frame, at)| {
            if fresh(&frame.focus, *at, wall_ms, now_ms) {
                true
            } else {
                self.register.connection_closed(slot);
                false
            }
        });
        self.replay.0.retain(|slot, mark| {
            if mark.until <= wall_ms {
                self.register.connection_closed(slot);
                false
            } else {
                true
            }
        });
    }

    /// For relays. Forward each latest frame at most once per downstream path,
    /// including a clean leave. Do not relay expired state.
    pub fn latest(&self, wall_ms: u64, now_ms: u64) -> impl Iterator<Item = &SignedFocus> {
        self.frames.values().filter_map(move |(frame, at)| {
            fresh(&frame.focus, *at, wall_ms, now_ms).then_some(frame)
        })
    }

    pub fn current(&self, wall_ms: u64, now_ms: u64) -> impl Iterator<Item = &SignedFocus> {
        self.latest(wall_ms, now_ms)
            .filter(|f| f.focus.station.is_some())
    }

    pub fn receive(
        &mut self,
        signed: SignedFocus,
        wall_ms: u64,
        now_ms: u64,
        verify: impl FnOnce(&str, &[u8], &[u8]) -> bool,
    ) -> Result<(), Reject> {
        let f = &signed.focus;
        if f.room != self.register.session() || signed.signature.len() != 64 {
            return Err(Reject::Invalid);
        }
        let bytes = f.message()?;
        let len = serde_json::to_vec(&signed)
            .map_err(|_| Reject::Invalid)?
            .len();
        if len > self.limits.max_frame_bytes {
            return Err(Reject::Register(Dropped::TooLarge));
        }
        if !fresh(f, now_ms, wall_ms, now_ms) {
            return Err(Reject::Expired);
        }
        if !verify(&f.device, &bytes, &signed.signature) {
            return Err(Reject::Unauthenticated);
        }
        self.expire(wall_ms, now_ms);
        let slot = f.slot();
        let last = self.replay.0.get(&slot);
        if let Some(mark) = last {
            if (f.generation, f.seq) <= (mark.generation, mark.seq) {
                return Err(Reject::Replay);
            }
        } else if self.replay.0.len() >= self.limits.max_senders {
            return Err(Reject::Register(Dropped::TooManySenders));
        }
        let body = match &f.station {
            Some(s) => Body::Present {
                values: BTreeMap::from([("station".into(), s.clone())]),
            },
            None => Body::Leave,
        };
        let frame = Frame::new(&slot, f.room, f.seq, body);
        self.register
            .apply_generation(&frame, len, now_ms, f.generation)
            .map_err(Reject::Register)?;
        // A new version issued on a slower clock must not shorten an older fence.
        let until = f
            .issued_ms
            .saturating_add(EXPIRY_MS)
            .max(last.map_or(0, |m| m.until));
        self.replay.0.insert(
            slot.clone(),
            Watermark {
                generation: f.generation,
                seq: f.seq,
                until,
            },
        );
        self.frames.insert(slot, (signed, now_ms));
        Ok(())
    }
}

fn fresh(f: &Focus, at: u64, wall_ms: u64, now_ms: u64) -> bool {
    wall_ms > 0
        && f.issued_ms <= wall_ms.saturating_add(EXPIRY_MS)
        && wall_ms < f.issued_ms.saturating_add(EXPIRY_MS)
        && now_ms.checked_sub(at).is_some_and(|age| age < EXPIRY_MS)
}
