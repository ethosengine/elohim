---
epr-stations-version: 1
habit: memory-tended-once
version: 1
---

- **GS-2** — a memory ceremony records a tending attestation keyed on what it read, and a sibling device accepts that attestation in place of its own ceremony or says why it did not

  Verify: a ceremony run on one device is accepted on a second device holding the same memory, and the second device's ceremony does not run. With one item on the second device that the first did not hold, the second refuses and names that item. With both siblings silent, a device still tends.

- **GS-3** — the count that says a memory tending is due is derived from records every holder has, and an accepted tending attestation resets it

  Verify: the `cleanup:` line of the session headline reads the same on three devices holding the same memory, before and after one of them tends.
