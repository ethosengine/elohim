---
epr-stations-version: 1
habit: workspace-device-arrival
version: 1
---

- **Terminal-env** — no session starts with `EPR_BIN` naming a build older than the device's head

  Verify: `epr device status` names an `EPR_BIN` that resolves to something other than the head,
  and a new terminal on shem starts without one.

- **S3** — a `@wip` story for a device the network has not seen: it runs the portable tier from a seed, builds its own variant, and a later device of its class resolves that variant directly (spec §7.5)

  Verify: as S1, with `@concern:workspace-device-arrival`.

- **A2** — ark observes `Provides` at start beside its `Fingerprint` (`elohim/ark/supervisor/src/driver.rs`, `native.rs`), not serialized off the device

  Verify: both devices print their observed `Provides`; they differ in the ISA bundle; a test asserts it is not part of any serialized record.

- **A3** — `authenticate_candidate` (`elohim/ark/core/src/candidate.rs`) admits against the observed host instead of comparing to the installed runtime's triple; `WrongPlatform` carries the unmet axis

  Verify: the candidate contract tests cover an admitted and a refused candidate on synthetic `Provides`. The admission returns a verdict a caller can record (variant CID, permit or the unmet clause) without exposing `Provides`, so P2 can put it in a fulfilment's evidence (ruling "In-kind work is still accounted").

- **K11** — `epr artifact describe|put` generalised beyond the mesh's cargo binaries: a fresh lvi workspace with only the installed `epr` can record a cargo project of its own, and a recipe kind that cannot yet satisfy spec §7.9 refuses with the missing items named, rather than recording a thinner artifact

  Verify: a fresh workspace records a small cargo binary end to end; a non-cargo recipe refuses naming each missing §7.9 item.

- **F3** — ark's death witness names the variant CID and the contradicted `Requires` clause (additive fields); `ExitClass` gains illegal-instruction and loader-failure classes

  Verify: an illegal-instruction death under emulation produces a witness naming the variant and the ISA clause; old witnesses still decode.

- **X1** — name the seed's members (`epr`, `brit`, `ark`, the cargo toolchain for a sibling-less bootstrap) and measure their size on both devices

  Verify: a table of members, sizes and what each carries, in the item's report.

- **X3** — the one-click devspace as a consumer of these floor checks (steward's vision, 2026-11-12; a later plan, with lvi)

  Verify: this item has a named home in an lvi spec or a backlog entry before this plan closes, and that home cites the lanes above.

- **S4** — a story for the update that cannot run here: a device is offered a release one of whose components needs instructions its CPU lacks; it is not offered that variant, stays on what it runs, is told why in plain words, and is shown its path (a compatible variant, a local build, or waiting for one)

  Verify: `@concern:workspace-device-arrival`; one fresh blind reader returns READY with no correctness finding.

- **R1** — the update offer filters by admission: an update is presented only when one of its variants is admitted on this device; otherwise the person is told a newer version exists that this device cannot run yet, and why

  Verify: the S4 scenario passes on the v2 device; the same release is offered normally on the v3 device.

- **C3** — selection over the union of a device's followed channels for one family, preferring the release channel unless the person or the elohim chose the repair; switching follows passes probation

  Verify: the S5 scenario's second device adopts the repair after its health window; the third device reports that nothing fits.

- **A5** — the admission effect and the own-build claim are bound by construction before any running path consumes them: `authenticate_candidate` re-checks that the verdict's subject is the executable, that its checks cover `arch` and `os`, and that an own-build waiver is present exactly when an own Produce is named; `CompatibilityEffect` is no longer deserializable (a record carries its recordable projection, and the effect is rebuilt by admission); `OwnProduce` is constructed only from K13's verified answer; `Provides` loses its derived `Debug`

  Verify: tests refuse a hand-built effect with empty checks, an effect whose subject differs from its executable, and a waiver with no own Produce; a sibling's Produce cannot produce an own-build permit; `{:?}` of a `Provides` does not compile or prints no observed value; `just gate elohim-ark` and `just gate host-contract` green.

- **DoD-1** — one device's release is the other's: two consecutive `dev` landings from ethosengine are followed on shem with `EPR_FOLLOW_SIBLING=1` and no local build, and the daemon restarts on the drawn bytes and serves

  Verify: the journal's receipt, with the draw time and the compiler flags written in the drawn
  binary.

- **DoD-2** — a release nobody measured is refused before it is fetched: a sibling release without the `env:isa-c` marker is refused as unmeasured with zero bytes fetched, and the device builds its own

- **L1** — the per-triple record, the gate's exported flag, the seconds check, a producer that withholds an unmeasured offer, the pin test, and cc at 1.11.1 or later in the eprfs lock

- **L2a** — the producer side in `epr-cli`: the C variables are recorded, put checks them, and the `env:isa-c` marker is written only after the checks pass

- **L2b** — the receiver side in `epr-cli`: the marker rule before fetch, the bundled-C exercise before ingest and before current, the explicit-CID routes, and the honest-draw story

- **Brit-ref-spellings** — `rev-parse`, `ls-remote`, `for-each-ref` and a global `-C` are discoverable spellings over verbs brit already has

- **Row-15** — a device's first `epr` is in a package that one of the person's own devices makes, and the person compares its fingerprint; for a person who has no other device, the second way is the GitHub release, checked against a pin (ruling R5) before either file runs

- **Row-26.3** — the workspace images are pinned by digest and their build records a package list

- **Row-26.4** — a build links against a declared target floor, so a workspace-built binary can run on the fleet

- **GS-5** — memory contributions are held in the device payload store and fetched between the steward's devices, the working files are a projection each device renders, and git stops carrying memory

  Verify: a memory ceremony run once on one of the steward's three devices is accepted by the other two without a re-run, and an entry contributed on one device appears attributed on the other two with no git operation carrying it. On a device whose checkout has no memory entries in its tracked tree, every entry is still rendered from the items that device holds, and a new entry made after the cut-over appears in no commit.
