---
id: artifact-store-f2r-runbook
status: active
habits: [sprint-lands-each-closure-once]
---

# F2r runbook: the 454 MB sibling fetch, shem ⇄ ethosengine

This is the receipt sprint 2 owes (RESULT.md, owed item 1). One device builds the mesh storage
binary and records it (a `Produce`). The other runs the same build, and the build resolves the
record and fetches the binary over the tier instead of compiling it (a `Use`). The figures go into
`genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md` as a DELTA.

## Preconditions (both devices)

- An `epr` carrying the F2 verbs (`epr artifact describe|key|fetch|put`). On shem:
  `/projects/.claude-config/tools/bin-store/epr/bafyreiexj56thxwc46nc24ulxjfsdcij6q67nmydcdjevmk6iyrzcy3zki/epr`
  (source 86e1395e0, clean, local gate). Check with `"$EPR_BIN" artifact` (it prints its usage).
- `epr peer serve` running on that `epr`, so the tier serves the artifact store (E3). Restart it
  with the devfile env, `EPR_PEER_RELAY_URL` included, or the sibling goes silent.
- `epr peer status` on each side hears the other (`ageS < 90`).
- Both checkouts at the **same dev commit**. The key is the closure at HEAD, so any selected-source
  change between the two builds is a miss, by design.
- The household mesh is down on the building device. The build uses the gate's pool slot and jobs=1.

## Run

On the producing device, from a worktree at dev:

```bash
export EPR_BIN=<the F2-capable epr>
MESH_BUILD_DRY_RUN=1 just mesh build storage    # read the fetch/put lines first
/usr/bin/time -v just mesh build storage 2>&1 | tee genesis/docs/superpowers/sprints/2026-11-07-artifact-store/evidence/f2r-produce-<device>.log
```

Expect a fetch miss (no record yet), then a cargo build, then
`[mesh build] … artifact put … --cross` printing the record. Note the wall-clock, the binary's
bytes (`stat -c %s`) and its byte CID.

On the fetching device, at the same commit:

```bash
export EPR_BIN=<the F2-capable epr>
/usr/bin/time -v just mesh build storage 2>&1 | tee genesis/docs/superpowers/sprints/2026-11-07-artifact-store/evidence/f2r-fetch-<device>.log
```

Expect `[mesh build] ok … (fetched from a sibling)`. Record the wall-clock and bytes moved, and run
`b3sum` on both sides; they must be byte-identical. Any gap (no record, key mismatch, daemon down,
refused, deadline, integrity, transport) prints a typed reason and builds locally. That is a
result to record, not a failure of the lane.

Before the fetch, compare the two devices' `tool:` lines in the method JSON
(`<pool>/<slot>/mesh-bin/.method-elohim-storage.json`). The key carries the resolved cc/ld paths and
versions, so different toolchains are a legitimate miss.

Then repeat in the reverse direction for `doorway`, and run a second successive storage build to
measure byte-weighted reuse.

## What to record (the DELTA)

Fetch vs rebuild wall-clock and bytes; chunk count; whether the binary was byte-identical; the
per-transport result (iroh measured; libp2p and dual are typed gaps); and the key's basis. The key
is still `basis-key:git-tree`, the interim; Track A's projected view is the F1r frontier, so this
receipt does not close F2.

## Rehearse the storage compiler floor before a reciprocal draw

Run the preflight from this sprint directory in the current checkout.
Use the device store with both historical input documents. Set `ARCHIVE`
to the verified Shem v2 sysroot archive and `CACHE` to a private materialization
directory. Reserve a separate clean checkout of `f664a1bfb4435d4ddd8203f6595632a5e868f1df`
for historical Cargo key reads, running those from its root.
Use
Python 3.10+ and the Python `blake3` package. Set `CC_FLOOR` to the absolute
path of the verified AlmaLinux 10.2 x86_64_v2 GCC 14.3.1 driver. Keep its
adjacent cc1 and collect2 installation intact. The probe checks all three,
the system assembler and the linker by SHA-256. It uses a temporary working
directory and a clean environment.

```bash
set -eu
work=$(mktemp -d)
epr artifact inputs diff \
  bafyreic2q5vsiuf3etc2sskh7e2tnfvcgrnfjiuxq4nhlmmq3bwy45x3vi \
  bafyreief4oo5u476gvb3ufutblqe37zbijo7tfcevf4sjztarjnsje34k4 \
  --json > "$work/diff.json" || test "$?" -eq 1
epr artifact sysroot materialize --archive "$ARCHIVE" \
  --output bafkr4ic3gyme6ajwr7ctshk4jbarcby7vss75fhviiugl477rv4weqbhxq \
  --dest "$CACHE" --json > "$work/floor.json"
python3 -B f2r_preflight.py probe --compiler "$CC_FLOOR" \
  --floor "$work/floor.json" --diff "$work/diff.json" > "$work/probe.json"
cmp evidence/f2r-storage-floor-1216.json "$work/probe.json"
python3 -B test_f2r_preflight.py
```

The 14 rows cover the historical differences. The link traces include both
PIE and non-PIE startup objects. For the full storage build, the method,
compiler probes, Cargo C compiler and final Rust linker must consume the
same verified floor. Compare both `epr artifact key --method "$METHOD" --print lines`
documents before allocating a build slot. Keep publication blocked while
absolute linker-script referents resolve on the host or the native recorder
refuses an unrealized target.sysroot. A key match alone cannot establish
the output's ISA requirements.

For K7, run this on each device against the other device's independently
recorded key, output and DID. Use a fresh destination. Both output selector
flags disable the family trial. A direct key hit has no family selection
fields and the checker refuses it.

```bash
epr artifact fetch --method "$METHOD" --dest "$work/storage" --json > "$work/draw.json"
python3 -B f2r_preflight.py draw "$work/draw.json" --requested "$LOCAL_KEY" \
  --produced "$SIBLING_KEY" --family "$FAMILY" --peer "$SIBLING_DID" --output "$OUTPUT" --manifest "$MANIFEST"
```

Keep both fetch receipts, the native Use references and Ark admission
decisions together. Check a v2-compatible build and an incompatible v3
build on the same emulated v2 CPU. The latter must refuse before launch
and identify the ISA requirement. Record cached chunks separately from
transferred chunks. F1r also requires the lander's sibling reuse line.

## Rehearse the storage link on the shared floor

Run from the checkout root in a prepared worktree with its own storage
pool slot. Use the archive, cache, compiler installation, Python environment
and historical diff from the probe above. The offline build needs the
locked crates already present. Allow time for a one-job build.

```bash
sprint=genesis/docs/superpowers/sprints/2026-11-07-artifact-store
python3 -B "$sprint/test_f2r_preflight.py"
python3 -B "$sprint/f2r_storage.py" --compiler "$CC_FLOOR" \
  --archive "$ARCHIVE" --cache "$CACHE" --diff "$work/diff.json" \
  > "$work/storage-link.json"
```

The experiment rechecks the materialized archive and the fourteen probe
rows before and after Cargo. It passes the floor to the target C build
and the final Rust linker and requests a private GNU BFD link map. The
map must contain the PIE probe inputs and may also contain the floor’s
other libraries, Rust standard libraries, crate archives and generated
objects. A resolved system library outside the floor refuses the check.
The map measures the final link. It cannot establish which headers every
build script opened or the instruction set of the resulting binary.

Keep this receipt separate from native derivations. The additional flags
and paths differ from the historical method. The experiment never calls
`artifact put` and supplies no authorization to reuse or launch the output.

## Produce storage natively on the verified v2 floor

Use a prepared worktree on Ethosengine. The compiler installation must contain
the pinned GCC driver, cc1 and collect2. The assembler and BFD linker must
match the digests in the [storage declaration](../../../../../elohim/eprfs/epr-cli/src/artifact/storage-floor.json).
Use the verified archive and compiler from the rehearsal. The cache and Cargo
pool must be private to the builder. Set EPR_BIN to an absolute path to the
updated EPR executable built with support for this device’s payload store.

From the checkout root, run the same request twice.

```bash
export EPR_STORAGE_GCC="$CC_FLOOR"
export EPR_STORAGE_ARCHIVE="$ARCHIVE"
export EPR_STORAGE_CACHE="$CACHE"
genesis/orchestrator/storage-produce.sh
genesis/orchestrator/storage-produce.sh
```

The script saves the method, key and result in the printed request directory.
The storage recipe uses the mesh build’s source manifest, dev profile and
p2p and p2p-iroh features. It runs Cargo offline with the lockfile and one
job. The recorder creates an isolated directory under the storage pool slot.
Its evidence directory holds Cargo JSON and the GNU BFD map. The commands
directory holds successful object hashes and compiler arguments. Keep these
machine-local files on the producer.

A cold request must print the output and manifest CIDs and the derived reach.
The recorder requests crossing under existing grants. A private result stays
local. A repeat with a compatible, verified record prints `"local":true`
with the same key, output and manifest. It verifies the signed build note,
checks the recorded requirements against this host and streams the local
chunks. A local selection does not install or run the binary.

An archive mismatch, a changed compiler, an unexpected linker input or a
moved source closure invalidates the attempt. Correct the named input and
repeat the request. Keep the Python diagnostic independent. For K7, compare
the input CIDs before requesting a sibling variant. A shared target alone
cannot authorize a draw across different compiler inputs.

## K7 peer preparation and recovery

On each device, record the serving checkout, loaded policy and running
release with `epr device status` and `epr bin status --tool epr --json`.
Keep the exact current release and its dependencies available for rollback.
Compare each candidate against its own signed source, custody, build inputs
and host requirements. Require independent verification of both releases,
including tier copy isolation, variant membership and installation refusal
tests. A CLI build on the coordinator alone gives no peer readiness.

Before **each** transition, obtain an explicit quiet window from Shem and
the current device-ark lease holder. Drain active requests. Use the existing
supervised release procedure one device at a time. Recheck the running CID,
loaded policy, peer exchange and installation scope before continuing.
If the candidate fails, pause all draws. Within the authorized recovery
window, revert with `epr bin land --tool epr "$PREVIOUS" --expect "$CANDIDATE" --revert`
using the recorded release CIDs. A revert does not restart children. Have
the lease holder run `epr device supervise` and verify the restored serving
CID, policy and exchange. If the compare fails, reconcile the intervening
change with the holder. Never overwrite a later release.

## K7 verification across distinct compiler profiles

Use the same reviewed EPR build for the client and the serving daemon. Check
`just status device`, the active lease, the roster and the live mesh-build
serving and disclosure grants on both devices. A peer head alone proves none
of the build or conformance claims. Keep the tests at self reach.

The policy pins BLAKE3 byte CIDs for a complete compiler profile (gcc, cc1,
collect2, version and target macros). The assembler and linker retain their
SHA-256 pins. Verify each profile against the signed distribution and actual
native input lines before adding it. The approved AlmaLinux x86_64_v2 GCC profiles
are 14.3.1-4.4.el10.alma.2 and 14.4.1-5.el10_3.alma.3. Keep each device's
actual GCC. Changing the policy changes the recipe line on both devices. Recompute both clean inputs after any change. Stop unless the only
differences are pinned compiler rows and at least one executable differs.

For a shared v2 assembler and linker, use the same signed
`binutils-2.41-63.el10.alma.1.x86_64_v2.rpm` on both devices. Verify the
RPM signature against AlmaLinux key `EE6DB7B98F5BF5EDD9DA0DE5DEE5C11CC2A1E572`
and SHA-256 `8ebe266002df27ea80291732b2225bbb8588f86f623eddda1d5ababa85b6b99f`.
Extract privately. With `rpm_root` pointing at the extracted tree, run in Bash

```bash
export EPR_STORAGE_BINUTILS="$(mktemp -d "$EPR_STORAGE_CACHE/tools.XXXXXXXX")"
cp -L "$rpm_root"/usr/bin/{as,ld.bfd} "$EPR_STORAGE_BINUTILS/"
cp "$EPR_STORAGE_BINUTILS/ld.bfd" "$EPR_STORAGE_BINUTILS/ld"
cp -L "$rpm_root"/usr/lib64/{libbfd-2.41-63.el10.alma.1.so,libctf.so.0,libsframe.so.1} "$EPR_STORAGE_BINUTILS/"
```

EPR stages only these six verified files. Keep the export for every key,
build, conformance and draw. With the variable unset, the existing host
binutils pins apply. The two modes produce distinct input documents.

Before either build, run `genesis/orchestrator/storage-produce.sh --inputs-only`
on each clean checkout with the exports above. The printed request directory
contains `method.json`, `key.json` and `input.lines`. Compare the head and method
in the key receipts and diff the two input files. This mode stops before
`artifact put`. A floor refusal means the comparison is incomplete.

For the retained `05a0f3c85` builds use the [pinned script and original
checkout](STATE.md#2026-12-17--k7-native-storage-on-the-shared-floor)
for every storage command below. Substitute `bash genesis/local-dev/verify-storage.sh`
for `genesis/orchestrator/storage-produce.sh`. Run the receipt checker by
absolute path from the reviewed sprint checkout.

After both devices produce on that revision, retain the independently
verified test copies in a separate conformance directory. Use an isolated
notes checkout with the sibling's device-specific build notes available to
`brit-build-ref build get`. Never overwrite shared notes. In the same scrubbed
storage environment used to compute the method, run the following on each
device. The conformance step executes both verified binaries locally.
Both destinations must be fresh and inside the daemon's install scope.
Use the sibling output CID verified against its signed Produce for `OUTPUT`.
The tier fetch stages a private conformance copy without warming the payload
cache. Check the copy receipt for `conformanceCopy: true` and its local Use for
`purpose:conformance-copy`. Only the later method draw counts toward K7.
Older daemons reject the copy request and may leave the client waiting until
its deadline. Upgrade both ends before testing.

```bash
# From the clean checkout root, keep the production exports and use absolute paths.
set -e
SIBLING_BINARY="$work/sibling-conformance"
epr artifact fetch --output "$OUTPUT" --conformance-copy --dest "$SIBLING_BINARY" \
  --json > "$work/copy.json"
genesis/orchestrator/storage-produce.sh --conform "$LOCAL_BINARY" "$SIBLING_BINARY" "$SIBLING_NOTES_REPO" > "$work/conformance.json"
genesis/orchestrator/storage-produce.sh --draw "$work/storage" > "$work/draw.json"
python3 -B genesis/docs/superpowers/sprints/2026-11-07-artifact-store/f2r_preflight.py draw "$work/draw.json" --requested "$LOCAL_KEY" \
  --produced "$SIBLING_KEY" --family "$FAMILY" --peer "$SIBLING_DID" \
  --output "$OUTPUT" --manifest "$MANIFEST" --membership "$work/verified-references.json" --copy "$work/copy.json"
```

Supply `variantSet`, `suite`, `proof`, `produce`, `requires`, `buildNote`, `use`,
`copyUse`, `producerBuildMs` and `bytes` from the independently checked signed set, native events and
producer records. The checker compares references. It does not authenticate
a signature. Verify the Use against the local log and the selected key,
manifest and output, and retain the process trace showing no Cargo invocation
during fetch. Keep the producer's signed build duration as the estimate of
compilation avoided. Repeat Ark admission under emulation and preserve the
refusal for the incompatible output. A cached-only draw or a direct output
request cannot count as a fresh reciprocal transfer.

## Offline recovery and reciprocal comparison

Run `python3 -B -m unittest test_f2r_preflight` in this directory. The fixture
rejects incomplete transfers and a reused event before accepting recovered
receipts. The native peer fetch tests exercise cancellation, corrupt chunks,
resumption and cold conformance copies in isolated stores.

After independent verification on both devices, prepare one JSON file per
direction containing `expected` (the six draw arguments and `membership`
from verified references), `copy` and `draw` (the original JSON receipts).
Run `python3 -B f2r_preflight.py pair ethos.json shem.json`. This checks the
reversed keys, distinct producers, common suite and family, four separate Uses
and actual transferred bytes. A comparison alone cannot establish live reuse.
On interruption retain the failure, discard the incomplete comparison and
rerun the missing leg against the same pinned inputs. Keep ordinary caches
cold through conformance. If input keys or policy change, restart verification.
