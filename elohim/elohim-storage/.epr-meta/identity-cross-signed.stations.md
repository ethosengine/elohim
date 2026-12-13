---
epr-stations-version: 1
habit: identity-cross-signed
version: 1
---

- **C2** — **sign the AgentPeerBinding (#7).** Replace `STAGE1_SIGNATURE_SENTINEL` with a real challenge/response over the transport channel, cross-signed by the current head key; a signed `AgentPeerBinding` adds a **verified** `alsoKnownAs` transport-id to the head (the did:elohim assembly then emits verified, not self-asserted, transport ids). Test: unsigned/forged binding rejected; a correctly cross-signed one accepted and surfaced in resolution. @requires:household-nodes
