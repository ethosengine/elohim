# eprfs

`eprfs` is the native Elohim filesystem projection layer.

It does not replace `elohim-storage`, and it is not a `bridges/` adapter.

- `elohim-storage` owns EPR records, blobs, custody, replication, DHT/notary, and transport.
- `eprfs` owns local filesystem projection semantics: paths, sparse materialization, byte presence, projection manifests, and writeback/attestation seams.
- Consumers such as `brit` own domain interpretation: git commits, trees, blobs, refs, build attestations, and repository reach.

The intended composition is:

```text
brit / other domain adapters
  -> eprfs projection contract
  -> elohim-storage data plane
  -> iroh/libp2p/Holochain substrate
```

## Crates

- `eprfs-core` — pure model + traits. No git, no FUSE, no storage HTTP client.
- `eprfs-host` — host filesystem capability profiles for Linux, macOS, Windows, portable directories, and peer-managed projections.
- `eprfs-local` — materializes projection manifests into ordinary filesystem trees.
- `eprfs-meta` — parses, resolves, and natively evaluates authored `.epr-meta` cascades and version-pinned policies.
- `eprfs-storage` — storage-facing adapter scaffolding and test doubles for `elohim-storage` integration.
- `elohim-epr-cli` — the `epr` onboarding, local coherence, path explanation, and reach-readiness interface.

## Repository Governance CLI

The native `epr` tool keeps two moments distinct:

- `epr check` advises on local working-tree authoring and always leaves local agency intact.
- `epr ready` evaluates the committed change set that is asking for reach and exits non-zero when a governance-floor finding blocks that boundary.

For repository contributors and adapter developers: start at the **Elohim
repository root**, with Git, a native Rust toolchain compatible with this
workspace, and the repository's Cargo registry access configured. The checked-in
pre-push gate also uses Python 3, Node.js, pnpm and Just. First contact is local:

```bash
env RUSTFLAGS= CARGO_TARGET_DIR=/tmp/eprfs-onboarding-target \
  cargo run --manifest-path elohim/eprfs/Cargo.toml -q -p elohim-epr-cli -- setup
# Make the binary just built available in this shell; no global installation.
export PATH="/tmp/eprfs-onboarding-target/debug:$PATH"
epr doctor
```

`setup` only points this clone's local Git configuration at the checked-in
`.husky/pre-push` gate. It does not publish, install global state, or change the
working tree. Other onboarding commands include `doctor`, `explain <path>`, `check`,
and `ready [--target <ref>] [--deep]`. Each report is available as JSON.

## Native feature entry and repository attribution

A repository declares its own flow container in `.epr-meta/repository.yaml`:

```yaml
version: 1
agent: repo:example/project
```

This is local attribution, not a human identity or network authority. Flow writes
refuse missing or malformed declarations. Elohim declares its historical
`repo:ethosengine/elohim` value so existing record addresses remain unchanged;
Brit declares its own value. No remote URL or sibling checkout supplies identity.

A **recipe** declares intended work and its steps; a **habit** names a behavior
with a runnable check; a **commitment** records an actor's claim on a step.
Projecting recipes creates or refreshes private local work records, without
claiming or accepting work.

From the Elohim repository root, these are existing inputs, not placeholders:

```sh
epr flow project --root . --recipes .claude/epr-meta/recipes.yaml
epr flow context genesis/docs/superpowers/plans/2026-09-28-brit-governed-readiness.md --root .
epr flow context genesis/docs/superpowers/plans/2026-09-28-brit-governed-readiness.md --root . --json
```

For other work, replace the plan path with an existing plan or
`.epr-meta/<id>.habit.md` in that repository. Successful context output identifies
the target, its applicable gate and the evidence or unresolved work it finds;
its `actionable` section names the next useful step. Missing evidence is a
reported state, not a promise that the feature is ready.

`brit context` delegates to this same installed evaluator. The additive
`actionable` section explains covenant rank, authored order, current owners,
environment/seal blockers and the next claim, resume, review or revalidation
step. Missing identity/habit evidence is explicit. A habit atom as the target
follows its declared `refs` and accounted commitments, with a disclosed scope
limit. Context reads never claim work; source changes and rejected reviews
remain visible independently of production and acceptance.

Habit declarations under each directory's `.epr-meta` are authoritative and
repository-local. The parent does not walk submodule habits. Generated legacy
registers remain a compatibility input for undeclared archives, not a fallback
that can resurrect a deleted modern declaration. `.eprfs/status` carries private
local projections and flow records; keep it out of version control. Bounded
memory recall can find further sources; similarity does not grant acceptance.

## Host Profiles

`eprfs` must be able to collapse a projection onto many host filesystems without
making the host the source of truth. `eprfs-host` models what the target surface
can preserve: native symlinks, executable bits, case sensitivity, xattrs, atomic
rename, and whether the directory is peer-managed.

Peer-managed projection directories are the Elohim-native analogue to familiar
sync-folder clients: they expose normal files where possible and sidecar markers
where the host cannot preserve projection semantics.

## Projection Source Identity

Projection entries may carry a domain-neutral source identity:

- `content` — byte-bearing content such as a file blob.
- `container` — an object that organizes child entries, such as a tree.
- `link` — link content whose bytes name another path.
- `external` — a boundary to another resource, repository, or projection.

Domain adapters decide the namespace and source id. For example, `brit` uses
git object ids, but `eprfs-core` only validates the projection shape.

## EPR Meta Head Coupling

`.epr-meta` is the authored source form for EPR meta around a path or subtree.
`eprfs` treats it as the seed of a broader head-coupling model, not merely as
directory-local governance.

An EPR meta record can carry:

- `story` — knowledge/story context for the path or resource.
- `value` — value or REA context.
- `governance` — who/policy/rules/validators for the path or subtree.
- `place` — place or locality context.
- `attestations` — attestations that stand around the subject.
- `claims` — claims made by or about the subject.

`eprfs-meta` resolves the `.epr-meta` ancestor cascade into `EprMetaResolution`,
answering "what EPR head/meta applies to this file?" Governance is one leg in
that answer, alongside story, value, place, attestations, and claims.

## EPR Cards and Projection Awareness

Static projection manifests remain the truth of a snapshot. Mutable protocol
state lives beside that truth as awareness:

- `EprCard` — protocol-facing summary of subject, byte presence, resiliency,
  peer visibility, verification, and local overlay state.
- `ProjectionAwareness` — root card plus per-entry awareness for filesystem
  status surfaces, sidecars, CLIs, FUSE, WinFsp, Finder, or Explorer views.
- `ProjectionAwarenessProvider` — trait for Elohim protocol/storage services to
  supply observed peer and resiliency state without making `eprfs` own that
  truth.

`eprfs-local` can persist awareness under `.eprfs/status/`:

```text
.eprfs/status/projection.json
.eprfs/status/entries.jsonl
```

This keeps the boundary explicit:

```text
manifest = static snapshot truth
awareness = mutable protocol/local status around that truth
overlay = local changes relative to that truth
```

## Design Rule

`eprfs` knows how EPR-governed data collapses into a filesystem tree on this machine. It does not know what that tree means. A repository, household archive, learning path bundle, or application source tree should all be able to use the same projection contract.

## Compare two meanings

On December 16, a peer discovered work without a cue during the F4 handover. A live
session still answered. On December 25 the stronger test called for execution
under a grant without an answering session. Read both passages from the
checkout root with a current build of `epr`.

```sh
plan=genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
habit=genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md
epr flow meaning explain "$plan.meaning.json" "$plan" "$habit" --json
epr flow planning --on "$plan" --limit 2
epr flow context "$plan"
```

The adjacent file pins both sources by their full byte content. A changed
source needs review. The passage helps a person locate the claim. A matching
passage alone cannot prove that the interpretation is sound. A household agent
can propose predicates and look for counterexamples locally. A reader still
has to check the proposed scope, supporting evidence and omissions.

A predicate is addressed by the raw CID of its exact UTF-8 wording. Each
definition is a conjunction. An omitted predicate leaves a question open.
An explicit false conflicts with a true requirement. The comparison reports
which reading is broader and retains every condition unique to either side.
A proposal's DAG-CBOR CID changes with its purpose, parties, terms, source
versions, references or predecessor. A new CID needs its own votes.

`epr flow meaning compare <file> --json` shows the full disclosure and
`proposalCid`. To send those passages and their references to the steward's
admitted devices, use `epr flow meaning share <file> <proposalCid> proposal`.
A peer can return a revised file with its own CID, the original CID in
`supersedes`, and `qualification` as the last argument. Both ends need the
`meaning@1` validator and active channel policy. Check `epr flow meaning inbox`
for historical reports. Queuing does not establish receipt or agreement.
Source files and local planning records stay on the device.

The governance verbs `propose`, `respond`, `ratify`, `withdraw` and `reading`
prepare local Holochain calls. They print `submitted: false`. The fixture
client in `genesis/a2o/scripts/meaning-reconciliation.ts` submits them using
each participant's own cell. The observer checks current founder stewardship,
distinct authors, the proposal and electorate, standing votes, and the closing
time. Its answer describes evidence available at that instant. It cannot
accept work, transfer resources or grant rights.

Run `genesis/a2o/scripts/meaning-fixture.sh` with absolute paths in `EPR_BIN`
and `IROH_RELAY_BIN`. Supply the storage `iroh_planes` test executable built
with `p2p-iroh` in `MEANING_TRANSPORT_TEST` for the combined run. Without
that executable the script only exercises governance. Each trial creates
three local conductors and a local relay under `genesis/local-dev/meaning`.
The test introduces them with signed agent information. The transport test
uses loopback libp2p and iroh endpoints, independent of the conductor sockets.
The shared proposal CID joins the two observations. No Doorway, translation
service or household inference endpoint is needed.

### Follow a qualification back to the original proposal

In `flow planning --on <plan> --convergence --json`, read
`convergence.meaning.peerHistory`. The proposal and qualification counts
describe the exact CID. A revised qualification has its own CID.
`directQualificationDevices` counts distinct admitted devices whose
qualification names the original in `supersedes`. Two revisions from one
device count once. A reply to a revision belongs to that revision.
A null history means the reader could not establish the channel view
for both kinds. A partial policy still permits exchange of its enabled kind.
None of these counts establishes agreement.

The Resiliency fixture pins the July plan and Chapter 12 feature as they
stood at `3384b5be45`. The historical run covered eleven chapters. Finding
the missing chapter still leaves its custody policy to check. To replay
the exchange from the eprfs workspace, set `EPR_MEANING_REPLAY_ROOT` to the
absolute path of a checkout of that revision. Run the following command
with the native Cargo pool and toolchain configured.

```sh
cargo test --locked -p elohim-epr-cli --test peer meaning_qualification_returns
```

Without that variable, the test pins the two quoted passages as reduced
sources in temporary checkouts. Both modes use isolated identities and
loopback iroh. The test reads the original proposal after reconnecting,
checks the count in planning and then removes the channel permission.

### Find and challenge an interpretation locally

Start at the repository root. This example uses two small passages so you
can inspect each draft before sharing anything. Choose the lines after
reading the sources. The words in the example are proposed conditions.

```sh
plan=genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
habit=genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md
epr flow meaning discover --on "$plan" --source "$habit" --limit 5 --json
```

Continue with `--offset` set to `nextOffset`. Discovery lists headings,
bullets, numbered items, ticks and scenario markers. It can miss prose.
Use `--against` with a planning review JSON under
`genesis/docs/superpowers/sprints/` to compare its forward quotes with
the selected files. Review mode includes other nonblank lines as
`context`. Check `quotedPassages` for excerpts contained in each line.
A quote match can cover only part of a line or span several lines.
`noExactQuote` asks for inspection. `stale` means the file changed.
Neither finding settles the obligation. When the review pins an earlier
plan, pass its full commit hash with `--revision`. This reads the plan
from that commit and reports the working copy's CID separately. Additional
`--source` files still come from the working copy.

```sh
draft=$(mktemp -d)
epr flow meaning propose-mapping --from handover-readers --to grant-reviewers --purpose handoff \
  --left "$plan" --left-lines 936 --left-term discovery --left-scope handover \
  --right "$habit" --right-lines 26 --right-term execution --right-scope grant \
  --shared 'find the work' --right-only 'execute without a live session' \
  --out "$draft/base.json" --json
```

Check the one-based lines at your revision. The plan at line 936 records
a live acknowledgement. Habit line 26 describes execution with nobody
asked. Habit line 342 raises an unanswered proposal. Ranges like `12-14` work
too. Each command checks the preceding draft against its proposal CID.
The examples use `jq` to extract that CID from the local comparison.

```sh
base=$(epr flow meaning compare "$draft/base.json" --json | jq -r .proposalCid)
epr flow meaning challenge "$base" --file "$draft/base.json" \
  --source "$habit" --lines 342 --out "$draft/child.json" --json
child=$(epr flow meaning compare "$draft/child.json" --json | jq -r .proposalCid)
epr flow meaning revise "$child" --file "$draft/child.json" --side right \
  --source "$habit" --lines 26 --scope 'explicitly granted execution' \
  --out "$draft/revision.json" --json
epr flow meaning lineage "$child" --file "$draft/base.json" \
  --file "$draft/child.json" --file "$draft/revision.json" --json
```

A challenge pins both the source and the quoted passage. Keep the source
and command output for inspection. Revision retains counterexamples and
clears supporting evidence. Lineage follows one hop in each direction.
When peer history is unavailable, the files you provide still work.
A local file cannot establish that a peer received it. To check delivery,
compare the receiver's inbox before and after an explicit share and check
the sending device and proposal CID. No command above publishes or votes.

### Ask another session to check the reading

Add `--assist --json` to discovery to prepare a local review request.
The `assistance` object includes an `inputCid` and a packet containing the
**whole** selected texts and matching review excerpts, even outside the
displayed page. Inspect this material before sharing it. For a blind
reading, leave out `--against` and give the reader only the assistance
object. Keep later revisions and expected findings private until the
reader has frozen their observations. No inference service is required.

A packet can contain up to 64 KiB. The plan and habit in the walkthrough
each exceed that limit. Use the smaller scenario for this example. The
first command prepares a blind reading. After the reader has frozen it,
the second includes the comparison for a challenge.

```sh
scenario=genesis/a2o/features/devflow/carry-under-steward-grant.feature
epr flow meaning discover --on "$scenario" --assist --json | jq .assistance
epr flow meaning challenge "$base" --file "$draft/base.json" \
  --source "$scenario" --assist --json | jq .assistance
```

The reviewer returns a JSON object with the request's `inputCid`, their
`session` and up to 20 `findings`. Each finding supplies a `sourceCid`,
a verbatim `passage` from that source and a `question`. Save the blind
reader’s response as `answer.json` and check the full result with
`epr flow meaning discover --on "$scenario" --assist --findings answer.json --json`.
For a response to the challenge, add `--findings answer.json` to the
challenge command instead. The CLI checks the packet CID and every quote. A changed source requires a new reading.
The session name is self-reported. Check the sender through the peer
channel separately. A question remains a suggestion until a participant
chooses what to do with it. To draft a challenge, select the lines and
run the ordinary challenge without `--assist`.
