---
title: "Fence-scope as a per-gate rule — when a governance-changing push may still admit a sibling's green"
id: fence-scope-per-gate-rule-design
status: draft
class: process-meta
date: 2026-12-18
context-tier: disclosed
steward: human:matthew
author: "Claude (Opus 5.5), a design seat dispatched from a shem session; it answers the adversarial review of 2026-12-17 filed by shem session d07191f5"
serves: [push-gate-pays-once]
refines: native-dev-tooling-over-peers-plan
related: genesis/docs/superpowers/specs/2026-11-23-change-detection-one-reading-design.md
tags: [fence, governance, sibling-reuse, closure-key, machinery-inventory, provenance, integrity-class, shadow]
graduation-trigger: >-
  The steward has ruled on section 9, the built rule has had its own adversarial review, station
  CD-fence-scope's Verify is met with admitted gate-landings counted as section 7 says, and a second
  device has run it.
cites:
  - "native-dev-tooling-over-peers-plan | Section 8 declares station Fence-scope, which this design answers | sha256:9e4f45138679bc29 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "change-detection-one-reading-design | Section 6 CD-fence-scope records ethosengine's proposal and attacks A1-A3, answered in section 5 | sha256:d0c68242becea3f4 | path: genesis/docs/superpowers/specs/2026-11-23-change-detection-one-reading-design.md"
  - "verdict-is-an-attestation-on-an-artifact-design | Section 5 governance row: the loosening this rule makes concrete | sha256:a462e54b6056be46 | path: genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md"
  - "steward-space-landing-plane-design | Ruling D5 and the reflexive rule this design keeps, and amends narrowly for crossing code | sha256:53718b5898db3b15 | path: genesis/docs/superpowers/specs/2026-10-27-steward-space-landing-plane-design.md"
  - "carry-watch-and-exec-root-machinery-design | The execution-root machinery comparison reused for the minting-commit check | sha256:358c1779441266ff | path: genesis/docs/superpowers/specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md"
---

# Fence-scope as a per-gate rule

This document is the revised design for station `push-gate-pays-once/Fence-scope`: "a
governance-changing push refuses a sibling verdict only for gates whose own judge or recipe
changed, ruled and adversarially reviewed before it is built". It asks the steward of record,
`human:matthew`, for the rulings listed in section 9. Nothing here is built and no code changes
with it. It answers the adversarial review of 2026-12-17, which found the shadow on dev "not safe
to turn on as built" and, as built, "not the per-gate rule the station names"
(`genesis/local-dev/swarm-1217/fence-scope-adversarial-review.md` on shem, findings F1 to F9 and
eight conditions before ON; untracked, so this document carries what it needs from it).

It builds on, and does not repeat, four earlier texts:

- the change-detection design's entry for CD-fence-scope, which records ethosengine's five-line
  proposal and its attacks A1 to A3 (`2026-11-23-change-detection-one-reading-design.md`, section 6,
  around line 520);
- the governance row of the graded table in `2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md`
  (section 5, line 351), which says what Fence-scope would change and names it the largest loosening
  in that table;
- backlog `steward-device-arrival-open-items` row 19 (the fence refuses for the whole push; a Codex
  review recommends a split only after a two-device run names the builds at emission, crossing,
  fold and read), row 262 (the 16,020 s roll push) and row 263 (the shadow would refuse nearly
  every carried documentation change);
- ruling D5 of the steward-space design (`2026-10-27-steward-space-landing-plane-design.md:851`):
  "a candidate that changes the reuse predicate, the crossing or provenance code, or this
  vocabulary is never judged by a sibling's verdict", and its reflexive rule at `:87`, "the gate
  never judges a change to itself with its own candidate bytes".

The rule below keeps D5 for the reuse predicate and the vocabulary, and asks for one narrow
amendment for the crossing code (ruling 3).

## 1. What runs today

**The fence.** A sibling's green is read by `epr peer verdicts` for the gate's exact closure key
(`genesis/orchestrator/gate-evidence.mjs:1074`). Only when one is green does the runner ask
`siblingGovernanceChange` (`genesis/orchestrator/gate-runner.mjs:268`), and when that answers
`changed`, every sibling green is filtered out (`gate-runner.mjs:275`). `governanceChangeAt`
returns `changed` for the whole push as soon as any changed path matches
`SIBLING_REUSE_GOVERNANCE_PATHS` (`gate-evidence.mjs:787-789`; the list is
`genesis/orchestrator/gate-governance-paths.mjs:35-80`). Only when no listed path changed does it go
on to the per-gate checks it already has: manifests and module pins (`:791`), the gate's own recipe
closure, and the gate's machinery inventory, refusing with `gate recipe program changed` when a
path that gate's machinery names has changed (`:806-814`).

So a per-gate fence half exists already. What makes the fence whole-push is the early return on the
path list. The narrowing this station asks for is a replacement of that one early return.

**The shadow.** `genesis/orchestrator/gate-fence-scope.mjs` (wired at `gate-runner.mjs:2318-2366`,
`GATE_FENCE_SCOPE=shadow|off`, no `on`) classifies every path of the push range as J (judge), K
(keyed), S (substrate) or an unrelated document, from a table read at local `origin/dev`
(`gate-fence-scope.mjs:20-21,85-101`; `gate-fence-scope.json`). Any path it has no rule for is J
(`:170`).

**What the shadow printed on the one measured push.** On the roll push of row 262 (shem,
`genesis/local-dev/alpha-roll-20261212/push-dev.log`, read for this document), 14 gates printed
`not reused: governance-class change: elohim/eprfs/eprfs-peer/src/fetch.rs`. The shadow answered
for two of them, both `would refuse: J path app/elohim-app/src/app/generated/p2p-status-view.ts`, a
generated file that is not a governance path at all; the other twelve printed
`fence-scope (shadow): skipped for budget (budget 15000 ms exhausted in fence-scope)`. That push
therefore gave no usable reading, and it shows finding F6 (every unclassified path is J) and finding
F9 (a budget drop yields no reading) in one log.

## 2. The rule

### 2.1 Terms

- **c**, the candidate: the commit the push sends, resolved once.
- **T**, the destination tip: the commit the push's own remote ref points at, as the pre-push hook
  receives it on stdin (`REMOTE_REF`, `REMOTE_SHA`; the hook already reads them,
  `.husky/pre-push.bash:1999-2019`). Not local `origin/dev`. A push to `main` uses `main`'s tip.
- **b**, the base: `merge-base(c, T)`. **R**, the range: the paths that differ between b and c,
  read with `--ignore-submodules=none` and with replace objects and grafts disabled, as
  `gate-governance-paths.mjs:108-109` does.
- **GOV**: the governance path list, taken as the union of the list at T and at c, so a push that
  removes a path from the list is still fenced on it.
- For a gate G: **K(G)**, the paths whose bytes G's closure material binds at c
  (`closureMaterial`, `gate-evidence.mjs:480-504`: the runner `run-local-gate.sh`, the recipe file,
  the compiler and recipe programs, G's directory tree, its audited reads, its manifest, the cargo
  config and gitlinks; every path when G's read scope is the whole tree or G's directory is `.`).
  **M(G)**, G's machinery: the paths of `gateMachineryInventoryAt` for G
  (`genesis/orchestrator/gate-recipe-key.mjs:1806`), which joins the programs G's recipe runs to the
  shared bootstrap inventory (`gate-bootstrap-inventory.json`).
- **s**, a sibling row: a green that `epr peer verdicts` returned for G's key at c, minted at its own
  commit **c_s** (the candidate rows carry a `commit`, which `reusableHit` already checks per row,
  `gate-evidence.mjs:1290-1296`).
- **DEC**, the shared decision closure: the code and data that compute closure keys, read sibling
  verdicts, decide reuse and write verdicts, for every gate at once. Declared in the destination's
  table as a superset by glob (section 3.2): every file under `genesis/orchestrator/` that is not a
  test, a document or `.epr-meta`, except the per-gate files the table names one by one; the hook
  (`.husky/**`); `genesis/agentic/pool-policy.json`; `.claude/epr-meta/measures.yaml`; the bootstrap
  declaration and the fence table; the root `package.json`, `pnpm-lock.yaml`,
  `pnpm-workspace.yaml`, `.npmrc` and `genesis/orchestrator/package.json`.
- **SUB**, the crossing substrate: `elohim/eprfs/eprfs-peer/**` and `elohim/eprfs/epr-cli/src/peer.rs`.

### 2.2 The rule

For a push whose range R holds at least one GOV path (the only pushes the rule applies to; every
other push keeps today's decision unchanged), for each selected gate G and each sibling green s:

1. **Shared judge.** If any path of R is in DEC (at T or at c), s is refused, for every gate. This is
   today's whole-push fence, kept for the paths that judge.
2. **Crossing substrate.** If any path of R is in SUB, s may stand in only if it is a typed row whose
   signed derivation `epr peer verdicts` verified, and the reader that verified it passes the
   provenance check of section 3.3. A legacy (unsigned) row is refused. This is ruling 3.
3. **Per gate.** For each GOV path p of R that is not in SUB:
   - p in K(G): no objection. An equal key means s ran these bytes of p.
   - p in M(G) and not in K(G): s is refused for G. This is G's own judge or recipe outside its key.
   - p in neither, and G's machinery inventory is complete (a digest, nothing unresolved) and G's
     reads are audited (`reads.scope` is `paths`): no objection. G neither keys nor runs p.
   - otherwise: s is refused for G.
4. **Minted under the same machinery.** s stands in only if, at c_s, the DEC paths and G's machinery
   inventory digest equal those at c. The comparison is the one the carry's execution-root check
   already makes (`execRootAnswer`, `gate-evidence.mjs:1015-1023`: governance against both bases,
   then `covered machinery differs from the execution root`). A row whose commit this device cannot
   read is refused.
5. **Everything else still applies.** Today's per-gate checks in `governanceChangeAt` (manifests,
   pins, recipe closure, machinery; `:791-814`), the selector check at c_s, a red from either device,
   dirty inputs, the grant check (`GATE_CARRY_ADMIT`) and the derivation binding all run as now. The
   rule can only turn a refusal of the whole-push early return into a per-gate answer; it adds no
   admission anywhere else.
6. **Fail closed.** A read that fails, times out, is cut by a budget or throws is a refusal for
   every gate in the push (review F9).

Read against the station's wording: the shared decision closure is every gate's judge, so step 1 is
"refuse for gates whose own judge changed" applied to the judge they all share; step 3 is the
per-gate half.

### 2.3 The review's criterion: adopted, with one amendment

The review suggested: "a path inside this gate's own key material is K-equivalent for that gate,
because an equal-key sibling green ran those bytes; J is whatever the runner, hook or recipe
executes that is outside the key." This design adopts it for the recipe side and amends it on the
runner and hook side.

Why it holds. Reuse substitutes a sibling's run for the run the lander would otherwise pay for. If
p is in K(G), the lander's own run of G would execute the candidate's bytes of p, and an equal-key
green says the sibling executed the same bytes. Reusing that green adds no exposure the lander's own
run would not have had. This is true even when p is machinery (`gate-steps.sh`, `cargo-lint.mjs`,
`run-local-gate.sh` are in every key): a defect in them would pass the lander's own run too.

Where it stops. The runner, the evidence module and the hook do more than run G: they compute the
key, read the sibling row and decide whether to admit it. If the push changes them, the decision is
being made by candidate bytes, which is what D5's reflexive rule forbids (`2026-10-27-steward-space-landing-plane-design.md:87`).
Key equality cannot help here: those files are in G's key only for the orchestrator gates, and even
there, an equal key says the sibling ran them as tests, not that they decided correctly. So the
amendment: K-equivalence applies to every path except the shared decision closure, which keeps the
whole-push fence. "J" in the review's sense splits into DEC (whole push) and M(G) minus K(G)
(per gate).

What the amendment costs is measured in section 6: most governance-changing pushes so far touch DEC.

### 2.4 Classes the rule does not decide by itself

These need the steward's word because they are judgments about what a file does, not mechanics:

- `genesis/agentic/pool-policy.json` is in DEC whole. It enrols gates for reuse and sets cargo
  environments; ethosengine's attack A3 (a key marked inert that is not) is the reason not to split
  it by key yet. Ruling 4.
- `genesis/orchestrator/suite-reads.json` is read when the orchestrator suite's key is built
  (`SUITE_READ_LISTS`, used at `gate-evidence.mjs:1432`). It is proposed as per-gate (orchestrator),
  not DEC. Ruling 5.
- Test files of the governance glob `genesis/orchestrator/gate-*.mjs` (`gate-governance-paths.mjs:51`
  matches `gate-tap.test.mjs`) are in the orchestrator gates' directory tree, so in their keys, and
  no other gate runs them. They are per-gate under step 3, not DEC. Ruling 5.
- `.husky/**` is not on today's governance list at all (checked against
  `gate-governance-paths.mjs:35-80`); 3 of the 244 shem landings in section 6 changed the hook and
  no listed path, so the fence did not fire for them. Putting the hook in DEC is a tightening. Ruling 6.

## 3. Where the classifier, the table and the readers run from

### 3.1 The problem (F1)

The hook runs `gate-runner.mjs` from the pushed worktree (`.husky/pre-push.bash:1403`), so every
JavaScript module the fence imports is candidate bytes. The shadow reads only its table from the
destination (`gate-fence-scope.mjs:85-101`). A commit that edits the classifier can bless itself.
Today's whole-push fence has the same weakness, as the review says.

### 3.2 The answer: run nothing the push changed

Step 1 is the check that protects every other step, so it moves into native code that the push
cannot have changed:

- A native verb in `epr` (records and judges in Rust, scripts sense and call), beside the existing
  `epr flow gate-use` (`elohim/eprfs/epr-cli/src/flow/mod.rs:168,331`) and
  `epr flow carry admit-verdict` (`flow/mod.rs:815`). Working name `epr flow gate-fence`. It takes c,
  T and the push's remote ref; it reads the fence table and the DEC and SUB declarations from T's Git
  objects; it reads R itself from Git objects, so `submodule.<name>.ignore`, replace objects and
  grafts in the device's configuration do not apply (F5); and it answers, once per push: the DEC paths
  in R, the SUB paths in R, the GOV paths in R, and the reader-provenance answer of section 3.3. It
  runs from the device's landed head, resolved by `device-epr.mjs` (the one resolver, ruled
  2026-11-25, `genesis/orchestrator/device-epr.mjs:12-20`).
- When that answer says DEC is untouched, the JavaScript that senses K(G), M(G) and the c_s
  comparison is byte-identical to the base b, which is on the destination's history. Running it from
  the worktree then runs published bytes. When DEC is touched, nothing else is evaluated; the push
  gets today's fence. This is how "the classifier runs from destination bytes" is met without a
  second copy of the JavaScript: the candidate's copy is used only after a native check has shown it
  equals the published one.
- The table and its declarations live in a version 2 of `genesis/orchestrator/gate-fence-scope.json`,
  read at T only. The table is itself in DEC, so a push that edits it is fenced whole.

The residual, named. The candidate's `gate-runner.mjs` and hook still decide whether to ask the
native verb at all. A candidate that deletes the call has also changed a DEC file, but nothing on
the lander that runs from trusted bytes would notice at push time. This is the same as today's
fence, and within one steward it is the gap D5 already accepts ("Both can already bypass a gate,
so none escalates anything within one principal", `2026-10-27-steward-space-landing-plane-design.md:849`).
Two things make it visible instead of silent: the native verb writes its answer on the gate-reading
row (section 3.4), so a governance-changing landing with no fence row in the ledger is detectable
after the fact; and a structural test in `gate-runner.test.mjs` fails if any path that admits a
sibling green does not pass through the native answer. Closing it fully needs the landing hook
itself to run from installed code, which belongs to the packaged-runtime work, not to this station.

### 3.3 Reader provenance (F2)

The shadow counts the reader as admitted when the bin-store head resolves
(`gate-fence-scope.mjs:247`). The review showed why that is not enough: the hook lands the
candidate's `epr` as the device head before the transfer (`.husky/pre-push.bash:3540`), and the bin
store counts local `refs/heads/dev` as published
(`elohim/eprfs/device-runtime/src/bin_store/source.rs:986`, `published_on`). After a failed
transfer, the next attempt reads verdicts with the candidate's build.

The record to check exists: each release in the bin store carries `provenance.source_commit`
(`elohim/eprfs/device-runtime/src/bin_store/ingest.rs:259-260`). The requirement:

- The head is resolved once per gate process, pinned by CID, and that same path is used for the
  sibling read (`gate-evidence.mjs:1074`) and for the fence verb. The shadow's second resolution goes.
- The pinned release's `source_commit` must be an ancestor of T, the remote tip, not merely of a
  local ref. If it is not, every SUB path in R refuses (step 2), and the reason names the release
  and its commit.
- The peer daemon that folded the row is a second build on the lander's side. Whether
  `epr peer status` can name the running daemon's binary CID was not examined; until it can, ruling 3
  asks that only signed rows stand in under SUB, because a signed row's integrity does not depend on
  the daemons that carried it.

Signed rows today (corrected 2026-12-23). A typed row with a signed derivation is written by two
producers: a green `orchestrator` run with `GATE_SOURCE_VIEW=on`, and a granted green carry of
`eprfs-live-corpus` (CLAUDE.md, gate knobs, `GATE_EVIDENCE=reuse`). Every other recorded gate, the
long ones included, writes an untyped row, and beside it the signed brit build note its run made when
there is one to send (station F1r-long-gates). A row also crosses without a note: when the inputs or
HEAD changed during the run, when the note could not be read back as this verdict's own, when a red
kept an earlier green, or when the writer is older than the note. `epr peer verdicts` verifies a note
that is there and prints `signedBuild`, or `signedBuildRefused` with the cause.

A build note says one key recorded this success or failure for this step, closure key and commit, at
this time and for this long. It names no method, no projected input and no determinism, so it is not
a derivation. It does not sign the row's `carry`, `grant`, `hostClass`, `observedAt` or `seconds`; the
reader refuses the note, never the row, when the row's `observedAt` is not the signed time to the whole
second, and it prints the signed duration.

Nor does it prove who signed. The row names no signer, so the reader takes the key from the note
itself, and "verified" means that some self-named key signed these values. That detects accidental
alteration and a stale note. It is not proof against forgery: a daemon that relays the row can sign
the opposite verdict with a key of its own and pass, or strip the note so that the row reads as
unsigned. So `signedBuild.signerBinding` is `device-key` or `self-named`. It is never `channel-claim`,
which a derivation keeps because its record names its signer. Whose key a self-named signer is comes
from this device's roster, as for a derivation: `signedBuild.signerRead` is `one-device` with the
device, `contested` or `unbound-signer`. A key bound to another device than the row's own reads as
`one-device` naming that other device. Until a device enrols its build-signing key by a roster row
(`SignerBinding`), its notes read `unbound-signer`.

**Open, for the steward.** (a) Does a row with a verified build note count as signed under ruling 3?
That ruling's reason is that a signed row's integrity does not depend on the daemons that carried it.
For these rows it still does, as said above, unless the signer reads as the row's own device.
Step 2 of section 2.2 says "typed row", and question 3 was ruled in those words. Until it is
answered, the shadow gives the ruled answer for such a row across a crossing change, `would refuse:
substrate, legacy row`. Beside it, and as no part of it, it marks the row `bound-build-note`, only when
`signerRead` is `one-device` and names the row's own device. That rule holds for a `device-key` note
too: a device key the roster reads as contested or unbound marks nothing, and nor does a missing
reading or another device's key. A marked refusal is not counted toward CD-fence-scope. If the answer is no, step 2 still admits almost nothing for the long gates;
that cost is in section 6 and ruling 3. (b) When a row says green and its signed note says red, the gate prints a warning that names the signing key and
the shadow refuses the row, but reuse is decided as before. Anyone who relays the row can sign such a
note with a fresh key, so it is a warning and not proof. Should it veto reuse?

### 3.4 The sibling's minting commit (F3)

Step 4 compares DEC and G's machinery at c_s with the same at c, using the existing comparison the
carry uses for its execution root (`execRootAnswer`, `gate-evidence.mjs:1015-1023`), not a new one.
It needs c_s's objects on this device; a row whose commit is not here is refused for that row and
the search continues, as `reusableHit` already does for a row the selector refuses
(`gate-evidence.mjs:1290-1300`). Carrying the machinery digest on the row would remove the object
read; whether the signed derivation's method key already binds it was not examined, so this is left
as a later improvement, not a requirement.

### 3.5 Where the answer is recorded

On the existing gate-reading row the shadow already writes (`fenceScopeStep`,
`gate-fence-scope.mjs:220-225`, collected by `emitGateReading`, `gate-runner.mjs:1298`, whose native
writer runs at process exit). Added fields: T, b, c, the row's c_s, the reader CID and its
`source_commit`, the step that decided, and the deciding paths. No new store.

## 4. The review's findings and conditions, answered

| Finding | Answer | Where |
|---|---|---|
| F1, classifier runs from candidate bytes | Adopted, by a different mechanism: the native verb decides whether DEC changed; candidate JavaScript runs only once it is shown equal to the published base. The call-site residual is named and made visible. | 3.2 |
| F2, reader admitted means head only | Adopted: one resolution, pinned by CID; its `source_commit` must be an ancestor of T. Extended: under SUB only signed rows stand in. | 3.3, ruling 3 |
| F3, the judge is not compared at the minting commit | Adopted: step 4, using the execution-root comparison that exists. | 2.2, 3.4 |
| F4, destination is cached local `origin/dev` | Adopted: T is the push's remote ref from the hook's stdin; cache keyed by commit id; a push to `main` uses `main`. A new ref (remote sha all zeros) gets the whole-push fence. | 2.1 |
| F5, range read weaker than the governance reader | Adopted: the native verb reads Git objects; the JavaScript reads use `--ignore-submodules=none` and the replace and graft guards. | 2.1, 3.2 |
| F6, not the station's rule; recovers almost nothing | Adopted, and it is the main change: only GOV paths are classified, so a generated or documentation path no longer refuses; per-gate J comes from the machinery inventory, K from the key. | 2.2 |
| F7, unrelated-document exclusion depends on a complete audit | Made moot for documents: they are not GOV paths, so row 263's case does not arise. Kept as a floor for step 3: "neither" counts only where G's reads are audited. | 2.2 step 3 |
| F8, import parser incomplete | Adopted: the parser is not used to define DEC. DEC is a glob superset with named exceptions; over-inclusion is the safe direction. | 2.1 |
| F9, a drop produces no reading | Adopted: under ON, a drop is a refusal; in shadow it is recorded as unobserved and not counted by CD-fence-scope. | 2.2 step 6, 7 |

| Condition before ON | Answer |
|---|---|
| 1. Classifier, table and range reader from destination or admitted binary | Changed: table and range from T by the native verb; the per-gate JavaScript runs only after the verb shows it equals the published base. Tests where a candidate edits the module, the table and each helper are part of the build (each must produce the whole-push answer). |
| 2. Reader provenance, resolved once | Adopted as written, with the daemon gap and the signed-row requirement (ruling 3). |
| 3. Compare J between the row's commit and the gate commit, or a digest on rows | Adopted, the comparison now, the digest later. |
| 4. Actual remote ref, cached by commit id, guarded reads | Adopted. |
| 5. Consulted only where the whole-push fence fires; drop means refuse | Adopted: the rule replaces only the early return at `gate-evidence.mjs:787-789`. |
| 6. Ruling on open classes | Rulings 3 to 6. |
| 7. CD-fence-scope counts admitted gate-landings | Adopted, section 7. |
| 8. Steward ruling and second-device run before enforcement | Adopted, section 7. |

## 5. Ethosengine's proposal, answered

Its line 1 (refuse for gate P only when the push changes the shared judge or P's own recipe set) is
step 1 plus step 3. Its line 2 (the judge as an import closure computed from the destination) is
replaced by the DEC glob superset, because the parser is incomplete (F8). Its A1 cure (unknown
`gate-*` and `suite-*` as universal) is kept inside DEC. Its A2 cure (table from the destination
only) is kept, with the table in DEC. Its A3 (inert pool-policy keys) is declined for now: ruling 4.
Its "judge-pinned reuse" is step 4.

## 6. What it would recover

Two measures are on record. Neither was re-run for this document; both were re-read.

**The 15 refusals of 2026-11-23.** Ethosengine counted, on landing head `c44633243` against dev
`179814d6b`, 16 enrolled gates, 1 with its own judge changed and 15 refused only by the whole-push
fence (sprint journal `genesis/docs/superpowers/sprints/2026-11-23-f4-ask/journal.md`, around line
260). The range, read for this document (`brit diff --name-only 179814d6b...c44633243`, 60 paths),
changes `genesis/orchestrator/gate-runner.mjs`, `gate-evidence.mjs`, `gate-inputs.mjs`,
`gate-preflight.mjs`, `gate-carry-claim.mjs`, `.husky/pre-push.bash`,
`genesis/agentic/pool-policy.json` and `elohim/eprfs/epr-cli/src/peer.rs`. All but `peer.rs` are DEC,
and `gate-runner.mjs` and `gate-evidence.mjs` are the shared judge even under ethosengine's own line 2.
Under this rule that landing recovers **0 of the 15**. The count measured gates whose own recipe set
did not change, not gates a sound rule could admit.

**The 16,020 s of row 262.** The push changed 39 paths; two are GOV, both SUB
(`eprfs-peer/src/fetch.rs`, `fetch/inputs.rs`); none is DEC. The gates ran one after another: their
`PASSED (…s)` lines sum to 16,015 s against the hook's 16,020 s. Fourteen gates were refused only by
the fence, and their seconds sum to 10,742 s (elohim-storage 4,460, eprfs 1,861, steward-node 1,425,
eprfs-live-corpus 793, doorway 787, orchestrator 401, jenkins-bridge 336, elohim-ark 237,
elohim-epr 155, elohim-placement 101, k8s-bridge 87, genesis 64, epr-ts 21, schema-dna 14). Each of
the fourteen had at least one sibling green for its exact key, because the runner asks the
governance question only when one exists (`gate-runner.mjs:268`). The other 5,278 s were gates not
enrolled for reuse or with no key, which no fence change recovers.

What would have to be true to recover the 10,742 s:

- ruling 3 admits rows under SUB, and the rows were signed. Under the recommended answer (signed rows
  only) the push recovers about 0 s today, because none of those fourteen gates writes a signed row.
  Under the alternative (legacy rows with a provenance-clean reader), up to 10,742 s, less a reuse
  cost of tens of seconds a gate (the F4-probe reuse of eprfs cost the lander 32 s, plan section 8);
- the device head's release was built from a commit on the remote tip (not checked for that push);
- each sibling row was minted where DEC and that gate's machinery equal the candidate's (likely if
  the sibling gated the same candidate; not checked);
- the selector check passed at each row's commit (it runs today; not re-read for that push);
- the rule's reads fit their budget. On that push the shadow's shared 15 s budget ran out after two
  gates. The verb does the per-push work once, so the cost should fall, but that is a forecast.

**Across all landings.** A static reading of shem's 244 landings from 2026-11-24 to 2026-12-17
(`.git/landing/settle.log`, each range taken from the previous shem landing that is an ancestor, so a
range can include ethosengine's landings in between and the governance count is an overestimate):
117 ranges touched a GOV path. Of those, 87 also touched a DEC path and recover nothing under this
rule. The most frequent were `gate-bootstrap-inventory.json` (46), `suite-reads.json` (37),
`gate-runner.mjs` (32), the hook (25) and `gate-evidence.mjs` (20). 13 touched only SUB paths
(recovery depends on ruling 3), 14 only per-gate paths (6 `suite-reads.json`, 8 test files), and 3
both. So the rule could act on at most 30 of 117 governance-changing landings (about a quarter),
and recovers time on one only where a sibling holds greens at the same keys. Twenty of the 87
DEC-touching landings had exactly one DEC path; the single largest is the bootstrap inventory (5),
which moves whenever a pinned program is re-hashed.

The lever this exposes is not in the rule: a judge change that lands alone pays the full run once,
and the code it gates then reuses. Batching judge edits with other work is what makes the fence
expensive. That is a practice for the landing train, offered here, not a rule.

## 7. Evidence ladder

1. **Shadow, rebuilt to this rule.** Per gate, one line naming the step that decided and its paths:
   `fence-scope (shadow): would admit (K: <path>)`, `would admit (not run or keyed by this gate)`,
   `would refuse: shared judge <path>`, `would refuse: machinery outside the key <path>`,
   `would refuse: substrate, <legacy row | reader release <cid> from <commit> not on the destination>`,
   `would refuse: row minted under different machinery at <c_s>`, or `unobserved: <budget | error>`.
   Its reads get their own budget line, separate from the read-shadow's, so the fence is not the
   first thing a busy push drops.
2. **Tests before the shadow lands.** A candidate that edits the fence table, the fence module, each
   module the native verb names in DEC and the hook each yields the whole-push answer; a SUB-only
   range with a reader whose release commit is only on local `dev` refuses; a row minted where the
   machinery differs refuses; a generated `.ts` file and a document in R are not classified.
3. **CD-fence-scope counts admitted gate-landings.** A landing counts toward its ten only if at least
   one gate on it read `would admit`, and the station reports the total of such gate readings beside
   the landing count. For each `would admit`, the gate's paid result (shadow means it still runs) is
   compared with the sibling's; any difference fails the station. `unobserved` readings are reported
   and not counted. Ten landings that only refuse do not close it (review condition 7).
4. **Second device.** Ethosengine runs the shadow on one governance-changing landing that shem also
   reads, and both print the same per-gate answers for the same c, T and rows.
5. **Turning it on.** `GATE_FENCE_SCOPE=on` exists only after: the steward's rulings on section 9, an
   adversarial review of the built code (not of this design), CD-fence-scope met as in item 3, and
   the second-device run. Under `on`, the rule replaces the early return at `gate-evidence.mjs:787-789`
   and nothing else. Station Fence-scope's own Verify then reads as written: a push that changes only
   a governance path reuses a sibling's green for each gate whose judge and recipe did not change,
   and the log names each refusal's own cause.

## 8. What was read, what was assumed, what was not examined

Read in code, at dev `c3ef1baefd`: `gate-fence-scope.mjs` and its table; `gate-governance-paths.mjs`;
in `gate-evidence.mjs`, `closureMaterial`, the closure inputs (`:1394-1452`), `siblingGovernanceChange`,
`governanceChangeAt`, `execRootAnswer`, `readSiblingVerdicts`, `reusableHit`; in `gate-runner.mjs`,
`decideReuse`, `reuseSelector`, `pushRange`, the shadow wiring and `emitGateReading`;
`gateMachineryInventoryAt` and the headers of `gate-recipe-key.mjs` and `gate-bootstrap-inventory.mjs`;
`device-epr.mjs`; the bin store's `published_on` and ingest provenance; the hook lines cited. Ran
`node --test genesis/orchestrator/gate-fence-scope.test.mjs` (10 of 10 pass). Read the roll push log
and computed the range classifications of section 6 with a scratch script against the governance
list at this commit.

Assumed: that `gateMachineryInventoryAt` is complete where it returns a digest (the carry relies on
the same claim); that brit step fingerprints are content-based, though step 3 does not need it,
because K(G) is taken from the closure's own path-bound components; that the DEC superset is
computable natively from a glob declaration without porting the JavaScript inventory readers.

Not examined: the Rust side of `epr peer verdicts` and whether a typed row's method key binds the
machinery; whether `epr peer status` can name the running daemon's build; what brit passes on the
hook's stdin for the remote sha, beyond that the hook reads it; whether ark depends on `eprfs-peer`
(if it does, SUB paths are machinery for gates run as ark tasks, and step 3 would refuse them, which
the inventory would show); the CI side; `gate-runner.test.mjs` was not run.

## 9. Rulings asked of the steward

1. **Is the shared decision closure (DEC) fenced for the whole push, with K-equivalence applying
   only outside it?** Recommended: yes. Cost if wrong: if DEC could be narrowed safely, about 87 of
   117 governance-changing landings keep paying full runs they did not need; if it were narrowed and
   should not have been, a push that changes how reuse is decided is judged by its own bytes.
2. **Does a governance path inside a gate's own closure key count as no objection for that gate
   (K-equivalence)?** Recommended: yes, outside DEC. Cost if wrong: a defect in a keyed program
   (`gate-steps.sh`, `cargo-lint.mjs`) is reused from a sibling instead of found by the lander, which
   is the same defect the lander's own run would have passed.
3. **Under a crossing-substrate change (`eprfs-peer/**`, `peer.rs`), may a sibling's green stand in,
   and which?** Recommended: only a signed, typed row verified by a reader whose release commit is on
   the destination; this amends D5's "crossing or provenance code" clause narrowly. Cost if wrong in
   the strict direction: row 262's 10,742 s stays unrecovered until signed rows spread. Cost if the
   looser answer (legacy rows) were taken and wrong: a defect in a sibling's candidate daemon could
   present a red as green on an unsigned note, which the lander cannot detect.
4. **Does `genesis/agentic/pool-policy.json` stay whole in DEC until a per-key classification is
   reviewed?** Recommended: yes. Cost if wrong: two of the 87 DEC landings had it as their only DEC
   path, so little is lost; splitting it wrongly would let a reuse enrolment change judge itself.
5. **Are `suite-reads.json` and the test files matched by the `gate-*.mjs` governance glob per-gate
   (the orchestrator gates) rather than DEC?** Recommended: yes, once the built classifier shows
   `suite-reads.json` is inside the orchestrator suite's key. Cost if wrong: if the runner reads
   `suite-reads.json` to decide for other gates, a change to it is judged by itself; the table would
   then move it into DEC.
6. **Is the hook (`.husky/**`) added to DEC, a tightening of today's list?** Recommended: yes. Cost:
   3 of 244 landings in section 6 changed the hook and no listed path, and would have lost sibling
   reuse.
7. **Is the native check (section 3.2) a new `epr flow gate-fence` verb, or a leg of
   `epr flow carry admit-verdict`?** Recommended: a new verb, because it answers once per push and
   admit-verdict is asked once per row. Cost if wrong: one more verb to keep, or a per-row repetition
   of a per-push read.
8. **Is the call-site residual of section 3.2 accepted for this station, with the ledger check and
   the structural test as its mitigation?** Recommended: yes; closing it needs the hook itself to run
   from installed code. Cost if wrong: an accidental edit that removes the fence call goes unnoticed
   until the ledger is read, as it would today.
9. **Does CD-fence-scope count a landing only when at least one gate on it would admit, and report
   the gate total beside it?** Recommended: yes. Cost if wrong: the station closes on refusals that
   prove nothing about admission, or stays open longer than needed if the steward prefers a gate
   count (for example, thirty admitted gate readings) over a landing count.

## Steward rulings, 2026-12-18

Matthew ruled on this design's nine questions on 2026-12-18, in session d07191f5 on Shem. He was shown each
question with the author's recommendation and the session's own, and answered "Agreed.. carry on". The
session's recommendation, which is what he agreed to:

- Questions 1 to 6, 8 and 9: ruled yes, as this design recommends. Question 3 narrowly amends D5: under a
  change to the crossing code, only signed rows read by a provenance-clean reader are admitted.
- Question 7 (a new native verb, or a leg of `epr flow carry admit-verdict`): held, not ruled. It is decided
  when the rule is built. The session leans to a leg of the existing admission check, so that one place
  answers whether a green may stand in.
- The build is deferred. By this design's own estimate the rule recovers almost nothing until the long gates
  write signed verdict rows, which one gate does today. The shadow stays as it is and decides nothing. Station
  Fence-scope stays open, waiting on signed rows for the long gates.

## Proposal, 2026-12-23: question 7 as its own verb, `epr flow gate-fence` (NOT RULED)

This section is a proposal. Both peer sessions (Ethosengine and Shem) agree with it; Matthew has not ruled
on it. It replaces the lean in the rulings above towards a leg of `admit-verdict`.

**Why a verb of its own.** `admit-verdict` answers whether carried work is consented to, once per row, and
has a setting that switches it off. The fence answers whether a push may keep any sibling green, once per
push. Inside the admission check, a carry setting could switch the fence off.

**What it answers.** One answer per push, bound to the exact candidate, destination commit, destination
ref, table version and reader release. It names each gate's answer, the step that decided and the paths.

**How it is used.**

- The hook asks once, writes the answer to a file, and passes the file with its hash to the gates.
- A missing answer, or one for another candidate, destination or table, refuses.
- No carry setting (`GATE_CARRY_ADMIT` or another) may turn the fence off.
- Row checks (signature, derivation, signer) stay in the peer reader. Consent stays in `admit-verdict`.
- JavaScript still checks for itself that the reader's source commit is on the destination. A reader cannot
  vouch for its own provenance.
- The verb's own source is DEC. The table already names its expected home,
  `elohim/eprfs/epr-cli/src/flow/gate_fence.rs`.

**What waits.** The verb is native work and is not started. The SUB step for the long gates waits for the
signed rows of station F1r-long-gates, on the reading side as well as the writing side. Turning the rule on
waits for the steward. Fence-scope ends at one proving push; the ten shadow landings belong to
CD-fence-scope.

**A question the build must settle.** Step 5 keeps today's per-gate checks. One of them refuses a gate when
a path of its joined inventory changed (`gate recipe program changed`), and that inventory certifies every
governance file for every gate. Step 3 can find no objection to such a file. The shadow resolves this by
giving step 5 the push without the paths step 3 has answered. The live check has no such exception, so
switching the rule on needs the same one there, or step 3 can never admit.

## Proposal, 2026-12-23: the machinery that steps 3 and 4 compare (NOT RULED)

This proposes an amended definition. The ruled text in section 2.1 is unchanged, and Matthew has not ruled on it.

**Ruled text.** M(G) is every path of `gateMachineryInventoryAt` for G, which joins the programs G's recipe runs
to the shared bootstrap inventory.

**Proposed text.** M(G) is the `programs` half of that inventory: what G's recipe runs. Step 3 asks whether a
path is in that half, and step 4 compares that half's digest. The bootstrap half must be complete at every commit
compared. A path that it certifies and the table does not class is DEC.

**Reason.** The bootstrap half certifies a carried execution, so it names every governance file for every gate.
With the joined inventory, step 3 refuses every gate for any such file, and step 4 refuses every row minted
before one changed. The rule could then admit nothing. Carry keeps the joined inventory and its digest.

**What it gives up.** A governed test that changed since the row was made is in the bootstrap half and not in
G's programs, so such a row can stand. By the ruled text it could not. The shadow follows the proposed text, so
it records an admission as `proposed-admit`, prints `proposed admit` where section 7 says `would admit`, and its
admissions count toward the ruled design only once this is ruled.

**Several siblings.** A no from the ordinary checks, from admission or from an unfinished read ends the shadow's
reading, and so does a no about this workspace's own older green. It undercounts on purpose in those cases.

**Pushes outside the rule.** A push with no GOV, DEC or SUB path keeps today's decision, as section 2.2 says. The
live per-gate check already compares its changed names with the joined inventory, so the shadow reads none there,
and its `not applicable` is no evidence for the rule.
