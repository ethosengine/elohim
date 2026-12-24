-- Source of truth: Holochain DHT (this table projects Content entries, see attestations).
-- The decision that an `attestation:derivation` entry carries, or that its revocation ends. A
-- revocation ends the decision in every entry that carries it, so the row needs its address.
-- NULL for every other kind.
ALTER TABLE attestations ADD COLUMN decision_cid TEXT;
