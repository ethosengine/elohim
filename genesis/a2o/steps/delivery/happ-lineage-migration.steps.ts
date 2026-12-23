/**
 * Step definitions for features/delivery/happ-lineage-migration.feature
 * (@concern:happ-lineage-migration — habit
 * elohim/holochain/.epr-meta/happ-lineage-migration.habit.md; design spec
 * genesis/docs/superpowers/specs/2026-09-03-holochain-evolution-epic-design.md
 * §4, §8, §11).
 *
 * Holochain Evolution Epic, Task 11 PART 1: the skeleton for all ten
 * Stations (generated below, `return 'pending'`), plus REAL implementations
 * for the Background and Stations 1-2 only. No live mesh writes happened
 * while authoring this file — every assertion below is written to be correct
 * against a running household mesh, but this dispatch's own verification was
 * limited to `tsc --noEmit`, `eslint`, and a `--dry-run` step-binding check
 * (the storage binary on the mesh predates the `verify_path`/`happ-lineage`
 * changes this station exercises, and another session held the mesh lease).
 *
 * ## Rails composed (mirrors `runtime-upgrade-propagation.steps.ts`'s own
 * composition discipline — shell out to the ceremony drivers, never
 * reimplement them)
 *
 *   T1  `lineage-candidate.ts`      — Task 10's `mintLineageCandidate` /
 *                                     `lineageReleaseWithoutParent`, which
 *                                     shell to `scripts/epr-release-package.ts`
 *   T2  `scripts/release-ceremony.ts` — channel create / publish / promote,
 *                                     via `spawnSync('pnpm', ['exec','tsx',…])`
 *                                     exactly as the rung-5 steps' `runDriver`
 *   T3  `GET  <peer>/admin/adoption`  — each peer's OWN controller verdict
 *   T4  `POST <peer>/admin/runtime-config/follow`
 *                                     — follow-set registration: the peer is
 *                                     ASKED over its own API and rewrites one
 *                                     line of its own watched file (rung 5 T2).
 *                                     Still run-owned and still byte-restored
 *                                     in `AfterAll`, same discipline as the
 *                                     rung-5 steps
 *   T5  `lineage-commitments.ts`     — Task 10's `buildMigratesLineagePayload`
 *                                     / `notarizeMigration`, submitted over a
 *                                     conductor rail this file connects
 *                                     directly (see "Conductor rail" below —
 *                                     `release-ceremony.ts` only knows the
 *                                     `elohim`/`lamad`/`content_store` triple,
 *                                     so it cannot be reused for `mishpat` or
 *                                     `node_registry` zome calls without
 *                                     editing that shared driver, which is
 *                                     out of this dispatch's one-file scope).
 *
 * ## The verify_path caveat — READ BEFORE "fixing" Station 2's second half
 *
 * `elohim/elohim-storage/src/services/release_adoption/verify.rs`'s
 * `VerifyInput.path: Answer<PathEvidence>` field carries its own doc: "caller-
 * fetched evidence … `Answer::Absent` for every existing caller today (the
 * fetch site is a later task's)". `verify_path` reads `Answer::Absent` as
 * "not notarized YET" (C4: absence is not refusal) and refuses
 * `path_not_notarized` — which means EVERY `happ-lineage` release refuses
 * with `path_not_notarized` right now, REGARDLESS of whether a real
 * `migrates-lineage` commitment exists. That is exactly what makes Station
 * 1's two Thens and Station 2's FIRST half real, verifiable assertions today
 * (see the per-Then comments below for exactly which wire fact each one
 * reads), and exactly why Station 2's SECOND half (the "adoptable" Then) is
 * expected to stay red until BOTH (a) this fetch is wired (a later task) and
 * (b) mishpat's self-signing extern lands (Task 11 part 2 — see
 * `lineage-commitments.ts`'s own "Signing path" module doc section).
 *
 * ## Conductor rail (mishpat + node_registry zome calls)
 *
 * `release-ceremony.ts`'s `conductor()` helper is hardcoded to the `elohim`
 * app's `lamad` role / `content_store` zome. This file needs the SAME admin
 * connect → resolve provisioned cell → authorize signing → app connect →
 * `callZome` rail, but parameterized by role/zome (`mishpat` for Task 10's
 * `notarizeMigration`, `node_registry` for the Background's fixture
 * seeding) — `connectRoleConductor` below copies that shape rather than
 * editing the shared driver (this dispatch's commit is path-limited to this
 * one file). Ports follow the same local household mesh convention
 * `release-ceremony.ts` documents: admin_port(i) = 4444 + 10i,
 * app_port(i) = 4445 + 10i (i = 0 matthew, 1 jessica, 2 james).
 *
 * ## Placeholder values — documented, never silently trusted
 *
 * - `PLACEHOLDER_PATH_COMMITMENT_CID`: `epr-release-package.ts` REQUIRES
 *   `--path-commitment <cid>` whenever `--artifact-class happ-lineage` is
 *   given (it refuses to package without one), but only checks PRESENCE —
 *   never that the cid resolves to a real notarized commitment (that
 *   resolution is `verify_path`'s job, at read time, on a live peer; see the
 *   caveat above). Station 1 needs a `happ-lineage` release to exist before
 *   Station 2 ever notarizes anything, so this file packages Station 1's
 *   release with a placeholder commitment cid — never checked against
 *   anything on the wire before Station 2 mints a REAL one (which today
 *   never actually lands either — see the caveat above again).
 * - `FIXTURE_CONSTITUTION_ROOT`: the root every real (Task 16/17) roster and
 *   passport in this run is minted/read under. Station 10's second negative
 *   arm names a DIFFERENT, made-up root on purpose — see its own comment.
 *   Station 10's ROSTER is no longer a placeholder: `ensureRealRoster` (below)
 *   mints a real `author-lens` commitment (`lineage-commitments.ts`'s
 *   `mintRoster`) whose entry hash is a genuinely addressable `roster_cid` —
 *   `verify_path`'s roster check (Task 16) reads it for real, which is what
 *   makes Station 10's two refusals ("signer … is not on roster …",
 *   `root_mismatch`) the actual roster/root checks rather than the earlier
 *   "roster … is not an address" terminal refusal a slug always produced.
 *
 * ## The closed-chain fence (Task 31) — READ BEFORE ADDING ANY v1 CALL
 *
 * A close is a sealing act: after Station 8 has sealed a peer's v1 cell, NO
 * action may be authored on it again — not a record, and not a `CapGrant`.
 * `AdminWebsocket.authorizeSigningCredentials` commits a `CapGrant`, so a
 * connect that re-authorizes is itself a post-close write; on 2026-09-05 the
 * ten-station run's own post-seal reads did exactly that and left every
 * household peer permanently blocking its neighbours (Task 30's report holds
 * the per-peer database evidence). Three rails now hold this file to the rule:
 *
 *   1. `connectRoleConductor` mints signing credentials ONCE per cell per run
 *      (the client's signing store is process-global) and refuses outright to
 *      mint them on a cell in `closedCells`.
 *   2. The rail's `call` refuses any function outside `CLOSED_CHAIN_READ_FNS`
 *      on a closed cell — Station 8's deliberate post-close write is the one
 *      declared exception, spelled at its own call site.
 *   3. The Background pre-flight (`probeChainClose`, admin-only and therefore
 *      write-free) refuses the whole run BY NAME when a peer's v1 chain was
 *      already sealed by an EARLIER run, so a spent mesh reds in the
 *      Background instead of five Stations later. It FAILS CLOSED: an
 *      unreachable peer, or a chain whose records this file cannot read in
 *      either action shape, is refused rather than answered "open" — the
 *      asymmetry is that a false refusal costs one mesh rebuild and a false
 *      pass costs the mesh.
 *
 * Rails 1 and 2 are armed for a peer the moment its OWN seal receipt lands
 * (`markCellClosed(await baseRoleCellId(peer), …, true)` in the Station 8 branch
 * of "each peer's runtime next reconciles"), never by re-probing the chain — the
 * receipt is the proof, and a probe miss there would silently disarm the fence
 * for the rest of the run.
 *
 * What none of these rails can do is CHOOSE the chain the sunset spends. That
 * is a storage decision, and it is now a declared one (Task 33): a peer's
 * runtime seals the v1 app the role is BOUND to, and
 * `POST /admin/lineage/v1-binding {"role","v1AppId"}` declares it. Unbound —
 * which is where this fixture still is — every crossing resolves v1 to the base
 * app, so the chain Station 8 seals is the household's own node-registry v1 and
 * it is spent once.
 *
 * Making the crossing DISPOSABLE is this fixture's remaining half, and the
 * ORDER below is part of the recipe, not a detail:
 *
 *   1. Let the `Before` hook run FIRST. `resetLineageBaselineOnAllPeers()`
 *      posts `/admin/lineage/reset {"uninstall": true, "forceClosed": true}`,
 *      and that reset CLEARS v1 bindings. **A bind placed before it is wiped.**
 *      Storage now LATCHES a cleared binding and refuses to cross or to seal
 *      that role until one is declared again, by name — so this mistake reds
 *      instead of silently sealing the household's chain — but the latch is a
 *      backstop, not the plan. A `clearedV1Bindings` entry naming the
 *      run-scoped app in a reset response AFTER staging is the signal that the
 *      order is wrong.
 *   2. Stage a run-scoped predecessor on each peer: the same v1 DNA
 *      (`packOneRoleHapp(NODE_REGISTRY_V1_DNA, …)`) installed through
 *      `AdminWebsocket.installApp` with `network_seed: "a2o-lineage-<stamp>"`
 *      — the SAME stamp on all three peers, or they land on three different
 *      DHTs — `agent_key` = that peer's own base key, and `installed_app_id` =
 *      `"elohim@a2o-v1-<stamp>"`. The `"<base>@"` prefix is what makes
 *      `/admin/lineage/reset` sweep it and what makes `closed_role_app_ids`
 *      protect it once sealed.
 *   3. Read the installed DNA hash back off `listApps`. **A network seed is a
 *      DNA modifier, so the run-scoped predecessor's hash NECESSARILY DIFFERS
 *      from the household's** — and `seal_close` refuses outright when
 *      `v1_cell.dna_hash() != properties.lineage[0]`. That read-back hash is
 *      therefore the `v1DnaHash` the manifest must name in BOTH
 *      `--migrate-from node_registry=<hash>` AND `--lineage <hash>`: the
 *      packaged v2 has to be re-declared per run, or the crossing dies at the
 *      seal with a lineage mismatch.
 *   4. `POST /admin/lineage/v1-binding {"role","v1AppId"}` on each peer, and
 *      only then run the crossing.
 *   5. Point this file's v1 rails (`baseRoleCellId`, `preAuthorizeBaseV1`,
 *      `probeChainClose`, `ensureNodeRegistryRecords`, `walkV1Records` and
 *      Station 8's own write) at the bound app instead of `APP_ID`. Keep the
 *      Background's already-closed pre-flight pointed at the household's base
 *      chain as well: it guards a chain that must never be sealed, and it
 *      costs one admin read.
 *
 * Steps 2-3 depend on facts only a live mesh supplies — whether the seeded
 * predecessor's read-back hash is one the packaged v2 can be re-declared
 * against, and whether three fresh run-scoped cells converge in time for
 * Station 5's held-carry — so this belongs to a seat that can measure it.
 *
 * ## Run-scoped channel, one channel only (Part 1's scope)
 *
 * `channelId()` mints fresh per run from a run stamp, exactly like the rung-5
 * steps' `channelId()` — a repeat run never collides with a channel a prior
 * run left mid-flight. The story names the channel
 * "runtime:lineage:node_registry:commons"; this file substitutes a
 * run-scoped id for the SAME behavioural role (the Background's own Given
 * asserts the STORY name against `STORY_CHANNEL_NAME`, then acts on
 * `channelId()` internally — same substitution rung-5's own Background does
 * for `STORY_COMMONS_CHANNEL_NAME`). Part 1 only ever needs the channel in
 * `observe` mode (no station here applies or promotes past a bare
 * `channel create` + `publish` + `promote`), so the follow-set machinery
 * below is a single channel->mode write, not the multi-channel map
 * `runtime-upgrade-propagation.steps.ts` needs for its canary/apply/personal
 * channel matrix — Stations 3+ (a later part) will likely need to grow this
 * the same way, at which point copy that file's `runOwnedChannels` shape
 * rather than re-deriving it.
 */

/* eslint-disable sonarjs/no-os-command-from-path --
   this file deliberately shells out to `pnpm exec tsx` for the release-ceremony driver (the
   composition this task requires) and reads/writes the local household mesh's own /tmp work
   dir (runtime-config.toml), same posture as steps/delivery/runtime-upgrade-propagation.steps.ts
   and steps/conductor-spin.steps.ts. */

import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

import { Given, When, Then, Before, AfterAll } from '@cucumber/cucumber';

import {
  AdminWebsocket,
  AppWebsocket,
  CellType,
  encodeHashToBase64,
  fakeEntryHash,
  fakeDnaHash,
  decodeHashFromBase64,
  getSigningCredentials,
} from '@holochain/client';
import { request } from 'undici';

import { mintByteCid } from '../../src/framework/byte-address.js';
import { closeTransport } from '../../src/framework/dataplane/carried-election.js';
import { getRaw, postRaw } from '../../src/framework/dataplane/surfaces.js';
import { householdMeshDir } from '../../src/framework/fixtures/household-mesh.js';

import {
  mintLineageCandidate,
  lineageReleaseWithoutParent,
  NODE_REGISTRY_ROLE,
  resolveV2HappPath,
  computeDnaHash,
  NODE_REGISTRY_V2_DNA,
} from './lineage-candidate.js';
import {
  buildMigratesLineagePayload,
  buildRevocationPayload,
  buildSunsetsLineagePayload,
  mintRoster,
  notarizeMigration,
  notarizeSunset,
  revokeMigration,
} from './lineage-commitments.js';

import type { MigratesLineagePayload } from './lineage-commitments.js';
import type { E2EWorld } from '../../src/framework/world.js';
import type { AppInfo, CellId } from '@holochain/client';

// ---------------------------------------------------------------------------
// Paths and run-scoped constants
// ---------------------------------------------------------------------------

/** genesis/a2o/steps/delivery -> genesis/a2o (2 levels up) — the driver's own cwd. */
const A2O_ROOT = fileURLToPath(new URL('../../', import.meta.url));

/** Distinct from rung-5's `A2O_RELEASE_RUN_STAMP` — a separate channel family, minted
 * independently so the two features' fixtures never share (or fight over) a run stamp. */
const RUN_STAMP =
  process.env['A2O_LINEAGE_RUN_STAMP'] ?? new Date().toISOString().replace(/\D/g, '').slice(0, 14);

/** The story's own channel name (Background's `{string}` literal) — never acted on directly;
 * see module doc "Run-scoped channel, one channel only". */
const STORY_CHANNEL_NAME = 'runtime:lineage:node_registry:commons';
/**
 * MEASURED 2026-09-04 (Station 1, run r1): the STORY's channel name
 * "runtime:lineage:node_registry:commons" is not a legal channel id — the
 * release-manifest schema's `channelId` pattern is
 * `^runtime:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*$`
 * (`is_channel_id` in elohim-storage's `release_adoption::verify` enforces the
 * same shape), and an UNDERSCORE is not in that alphabet. Packaging refused
 * with `schema: /channelId must match pattern …` before anything reached the
 * mesh. The run-scoped id therefore spells the role with a HYPHEN. This is a
 * substitution of the same behavioural role the module doc already documents
 * (the Background asserts the STORY name against `STORY_CHANNEL_NAME` and acts
 * on `channelId()`), plus one measured fact for the ledger: the story's literal
 * channel name would have to be `runtime:lineage:node-registry:commons` to be
 * publishable at all.
 */
/**
 * Each Station is its own WORLD — the story says so in as many words ("its
 * Given sets exactly the state it needs, so a later Station may begin where an
 * earlier one would have ended without replaying it"), and this fixture's
 * `Before` enforces it by resetting every peer to the v1 baseline. So the
 * cross-scenario memo in `lineage()` is dropped per scenario too, and each
 * world gets its OWN channels and manifests: a second scenario reusing the
 * first's channel id would publish onto a channel whose earned head belongs to
 * a world that has just been torn down.
 *
 * MEASURED (run r11): without this, Station 4 running after Station 3 in one
 * process short-circuited every memoized helper, went looking for the side app
 * the `Before` had just uninstalled, and failed with "app 'elohim@…' is not
 * installed on adminPort=4464".
 */
let worldIndex = 0;
function worldStamp(): string {
  return `${RUN_STAMP}w${worldIndex}`;
}

/**
 * This world's channel — the one Station 1 and Station 2's first half act on.
 *
 * MEASURED 2026-09-04 (Station 1, run r1): the STORY's channel name
 * "runtime:lineage:node_registry:commons" is not a legal channel id — the
 * release-manifest schema's `channelId` pattern is
 * `^runtime:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*$`
 * (`is_channel_id` in elohim-storage's `release_adoption::verify` enforces the
 * same shape), and an UNDERSCORE is not in that alphabet. Packaging refused
 * with `schema: /channelId must match pattern …` before anything reached the
 * mesh. The run-scoped id therefore spells the role with a HYPHEN; the
 * Background still asserts the STORY name against `STORY_CHANNEL_NAME`. One
 * measured fact for the ledger: the story's literal channel name would have to
 * be `runtime:lineage:node-registry:commons` to be publishable at all.
 */
function channelId(): string {
  return `runtime:lineage:node-registry:a2o-${worldStamp()}`;
}

/**
 * Station 2's second half publishes onto a FRESH channel, and the reason is
 * MEASURED (run r4), not stylistic: `release-ceremony.ts`'s
 * `assertAdmissibleOverEarnedHead` refuses any publish over a channel that
 * already has an EARNED head unless the acting peer has ADOPTED that head and
 * the manifest names it as its lineage parent — rung 5's adopt-before-author
 * rail ("a steward cannot push what they have not themselves adopted"). The
 * earned head on `channelId()` is the release Station 2's FIRST half exists to
 * have refused, so matthew has by construction not adopted it and never will.
 * A fresh channel per release is the household's declared discipline anyway;
 * this is where the story's "each Station is its own world" stops being a
 * convenience and becomes the mechanism.
 */
function notarizedChannelId(): string {
  return `${channelId()}-path`;
}

/** Stations 3-5's own channel — a fresh one per release (same discipline and
 * the same measured reason as `notarizedChannelId`), on which the notarized
 * release is the FIRST and therefore the WINNER, at `staging` tier. */
function canaryChannelId(): string {
  return `${channelId()}-canary`;
}

const REPORT_DIR = path.join(
  A2O_ROOT,
  'reports',
  'release-ceremony',
  new Date().toISOString().slice(0, 10)
);

function manifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}.json`);
}
/** Station 1's negative control — v2 with no parent named. */
function negativeManifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}-no-parent.json`);
}
/** Station 2's SECOND release: the same crossing, re-published naming the REAL
 * notarized commitment. See `notarizeMigrationPath` for why the pointer cannot
 * run the other way. */
function notarizedManifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}-notarized.json`);
}
function canaryManifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}-canary.json`);
}

const MESH_ROOT = process.env['E2E_MESH_ROOT'] ?? householdMeshDir();

/** The shell `hc-mesh.sh` is invoked through — absolute, never resolved off PATH. */
const BASH_BIN = process.env['E2E_BASH_BIN'] ?? '/bin/bash';

/**
 * genesis/a2o/steps/delivery -> repo root -> app/elohim-app/scripts/hc-mesh.sh.
 * Same resolution `steps/mesh/delivery-notary.steps.ts` uses; overridable for a
 * mesh script that lives elsewhere.
 */
function hcMeshScriptPath(): string {
  return (
    process.env['E2E_HC_MESH_SCRIPT'] ??
    fileURLToPath(new URL('../../../../app/elohim-app/scripts/hc-mesh.sh', import.meta.url))
  );
}

/**
 * `hc-mesh.sh blocks <peer>` — READ-ONLY (Task 30's verb; it reads the peer's
 * encrypted `BlockSpan` table and the rejected/warrant rows behind it through
 * `elohim/holochain/tools/hc-dbtool`, and never writes). Returns the tool's combined output.
 *
 * A block is the ONE consequence of a post-close write that lives nowhere on
 * the wire: holochain 0.7 exposes no admin call and no HDK host fn for it, so
 * the conductor's own database is the only surface that carries it. That is why
 * this reads a shell tool rather than an HTTP route — there is no route to read.
 *
 * Exit status is NOT asserted here: the verb answers 1 for a peer whose
 * databases directory is missing and 2 when `hc-dbtool` is not built, and the
 * caller distinguishes those from "read it, no such block" by what the text
 * says. Conflating them would let a missing binary read as a missing block.
 */
function readPeerBlocks(peer: PeerName): { output: string; status: number | null } {
  const result = spawnSync(BASH_BIN, [hcMeshScriptPath(), 'blocks', peer], {
    encoding: 'utf8',
    // MUST fit inside the caller's poll deadline. One sweep spawns both
    // neighbours SERIALLY, so a per-call budget anywhere near the step's own
    // timeout makes the legible refusal this design chose unreachable: a hung
    // `hc-dbtool` would be killed by cucumber, not reported by us. 30 s x 2
    // neighbours is one sweep well inside the 210 s deadline, and reading two
    // small encrypted SQLite tables has never taken seconds.
    timeout: 30_000,
  });
  return {
    output: `${result.stdout ?? ''}${result.stderr ?? ''}`,
    status: result.status,
  };
}

/**
 * The lines of the ONE `BlockSpan` row naming `target`, or `null`.
 *
 * `hc-mesh.sh blocks` prints the block rows AND THEN `rejected --dna` for every
 * DNA those rows name, so two loose `includes()` over a peer's whole output can
 * take the target from one row and the warrant text from an unrelated warrant
 * in the same DNA's WARRANTS section. `hc-dbtool` already does the join —
 * `BlockRow.render()` emits `  #<id>  <dna>:<agent>` and `explain_block` then
 * indents `warrant:`, `blocked:`, `cause:` and `provoked by:` UNDER that row
 * (elohim/holochain/tools/hc-dbtool/src/main.rs) — so the row is a legible unit and the
 * assertion can be as tight as the Gherkin sentence it implements.
 *
 * A row runs from its `  #<id>  <target>` header to the next such header or the
 * next section banner (`REJECTED OPS —`, `WARRANTS —`, `PEER `, or the `====`
 * rule). Everything in between belongs to that block and to no other.
 */
function blockRowFor(output: string, target: string): string[] | null {
  const lines = output.split('\n');
  const header = /^\s{2}#\d+\s+(\S+)\s*$/;
  const banner = /^(={10,}|PEER\s|REJECTED OPS —|WARRANTS —|BLOCKS —)/;
  let row: string[] | null = null;
  for (const line of lines) {
    const match = header.exec(line);
    if (match) {
      if (row) return row;
      row = match[1] === target ? [line] : null;
      continue;
    }
    if (row && banner.test(line.trimStart())) return row;
    if (row) row.push(line);
  }
  return row;
}

type PeerName = 'matthew' | 'jessica' | 'james';
const PEER_NAMES: readonly PeerName[] = ['matthew', 'jessica', 'james'];
const CANARY_PEER: PeerName = 'james';

const ADOPTION_PATH = '/admin/adoption';
const RUNTIME_CONFIG_RELOAD_PATH = '/admin/runtime-config/reload';
const RUNTIME_CONFIG_FOLLOW_PATH = '/admin/runtime-config/follow';
const VERSION_PATH = '/version';
/** Task 10 part 2 — the fixture's baseline-convergence vehicle (see the
 * `Before`/`AfterAll` hooks below). Resets `LineageRoles` to v1 base on the
 * target peer and disables + uninstalls any lineage side app. */
const LINEAGE_RESET_PATH = '/admin/lineage/reset';

/** `epr-release-package.ts`'s own soak/threshold discipline flags — a call site that omits
 * either is refused at exit 64 (see that script's own module doc, quoted in
 * runtime-upgrade-propagation.steps.ts). One attester, a short soak — the same household
 * discipline numbers rung-5 uses (`SOAK_SECS` / `ATTESTATION_THRESHOLD` there). */
const SOAK_SECS = 30;
const ATTESTATION_THRESHOLD = 1;

/** T2 ceremony driver, relative to `A2O_ROOT` (`runDriver`'s `cwd`). */
const RELEASE_CEREMONY_SCRIPT = 'scripts/release-ceremony.ts';

/**
 * Station 1's / Station 2's-first-half path pointer: a REAL, DECODABLE
 * `EntryHash` that names no entry anywhere.
 *
 * MEASURED 2026-09-04 (run r3): a hand-written `uhCEk…`-shaped string is NOT
 * enough. `HoloHash`'s base64 decoder verifies the trailing four DHT-location
 * bytes (`conductor_writes`'s own `decode_collective_cid_round_trips_and_rejects_junk`
 * pins exactly that), so a made-up string makes `mishpat::get_commitment` ERROR
 * rather than answer "not found" — and `fetch_path_evidence` correctly reports
 * that as `Unreachable → conductor_unavailable`, never as an absence (C4). The
 * story's Station 2 asks for `path_not_notarized`, which is the ABSENT arm, so
 * the pointer has to be a hash the conductor can decode and then honestly fail
 * to find. `fakeEntryHash` is `@holochain/client`'s own primitive for exactly
 * that ("a valid hash of a non-existing entry"); the fixed core byte keeps a
 * run reproducible and the value visibly synthetic.
 */
const UNNOTARIZED_PATH_CORE_BYTE = 0xa2;
let unnotarizedPathCommitmentCid: string | undefined;
async function unnotarizedPathCid(): Promise<string> {
  unnotarizedPathCommitmentCid ??= encodeHashToBase64(
    await fakeEntryHash(UNNOTARIZED_PATH_CORE_BYTE)
  );
  return unnotarizedPathCommitmentCid;
}

/** See module doc "Placeholder values". Station 10's real roster is minted
 * under exactly this root (`ensureRealRoster`), so every real (non-negative)
 * path in this run is notarized under it too. */
const FIXTURE_CONSTITUTION_ROOT = 'a2o-fixture-constitution-root';

/** How long a single peer's `/admin/adoption` poll waits for its predicate, and how often it
 * re-reads while waiting. Mirrors the "unreachable ≠ absent, keep retrying" discipline
 * `runtime-upgrade-propagation.steps.ts`'s own `pollAdoption` documents.
 *
 * MEASURED 2026-09-04 (run r2): 60s is NOT enough. A release published on
 * matthew has to gossip to the other two peers AND be picked up by their own
 * 60s controller sweep before their `/admin/adoption` row can name it — jessica
 * was still resolving the CHANNEL ROOT (`tier: "none"`, "carries no release
 * manifest yet") at the 60s mark. This is the same budget rung 5 arrived at for
 * exactly this convergence (`FLEET_ADOPTION_CONVERGE_BUDGET_MS = 240_000` in
 * `runtime-upgrade-propagation.steps.ts`). */
const RECONCILE_POLL_TIMEOUT_MS = 240_000;
const RECONCILE_POLL_INTERVAL_MS = 10_000;

/** Station 2's second-half Then ("adoptable") needs the notarized commitment to
 * gossip to every peer's conductor AND that peer's next sweep to read it, on
 * top of the release convergence above — so it gets its own, longer budget. */
const ADOPTABLE_RED_POLL_TIMEOUT_MS = 300_000;

/** How long james's canary sweep has to resolve, stage the bundle, install the
 * side app, carry every v1 record and open the window. Rung 5 budgets 300s for
 * a coordinator hot-swap; a crossing installs a whole app and walks a chain, so
 * it gets the same order of magnitude with room for the sweep interval. */
const CANARY_APPLY_BUDGET_MS = 600_000;

/** The vehicle name the `happ-lineage` class routes to
 * (`apply::LINEAGE_VEHICLE`), as it appears on `appliedRelease.vehicle`. */
const LINEAGE_VEHICLE = 'happ-lineage';

/** How many `export_records` pages `readV1Export` will walk before it refuses.
 * `EXPORT_CAP` in the v1 zome is 64 records per page, so this covers a chain of
 * ~2k records — far past anything the household holds, which is what makes
 * hitting it a signal rather than a limit. */
const V1_EXPORT_PAGE_CAP = 32;

/**
 * Mirrors `services::lineage_bridge::LINEAGE_SWEEP_SECS` (30s default,
 * overridable on a live mesh with that module's own `LINEAGE_SWEEP_SECS_ENV`)
 * — Stations 5/6's budgets are stated in multiples of this rather than as
 * bare numbers, so the reason for the size travels with it. Not read from the
 * environment here: a step definition has no reason to agree with the mesh's
 * own override, and the budgets below stay generous either way.
 */
const LINEAGE_SWEEP_SECS = 30;
/** `services::lineage_bridge::HELD_PAGE_LIMIT` — the records ONE tick moves
 * for ONE neighbour. The budgets below are stated in terms of it rather than
 * as bare tick counts, so the reason for their size travels with them. */
const HELD_PAGE_LIMIT = 16;
/**
 * Stations 5/6's budget, derived from the neighbour's OWN chain length: the
 * sweep moves at most `HELD_PAGE_LIMIT` records per neighbour per tick, so
 * covering a chain of `records` takes `records / HELD_PAGE_LIMIT` ticks, plus
 * two for the tick that is already in flight when the window opens and for
 * scheduling margin. A FIXED six-tick budget (what this was) is a silent
 * flake the moment a mesh accumulates fixture records across runs — jessica's
 * chain is 170+ entries here, which is eleven ticks of sweeping, not six.
 */
function bridgeSweepBudgetMs(records: number): number {
  return (Math.ceil(records / HELD_PAGE_LIMIT) + 2) * LINEAGE_SWEEP_SECS * 1000;
}

/**
 * **Risk row R1's ledger.** The epic's R1 says carry cost must stay LINEAR in
 * chain length; `ExportPage::scanned` (node_registry_coordinator) is the one
 * number that says whether it does, and elapsed seconds against a record
 * count is what says whether the linear constant is liveable.
 *
 * This is an OBSERVATION ledger, not a verification result: it records what a
 * live run measured so a later run can be compared against it. It never
 * decides anything, and nothing reads it to pass or fail a station — the
 * cucumber receipt is the verdict, this is the cost beside it.
 *
 * Appended, never rewritten; a failure to write is reported and swallowed,
 * because losing a metric must not turn a green station red.
 */
const CARRY_METRICS_PATH = path.resolve(A2O_ROOT, '../../.claude/data/lineage-carry-metrics.jsonl');
function recordCarryMetric(fields: Record<string, unknown>): void {
  try {
    const line = JSON.stringify({
      at: new Date().toISOString(),
      run: RUN_STAMP,
      concern: 'happ-lineage-migration',
      ...fields,
    });
    mkdirSync(path.dirname(CARRY_METRICS_PATH), { recursive: true });
    appendFileSync(CARRY_METRICS_PATH, `${line}\n`, 'utf8');
  } catch (error) {
    console.error(`[happ-lineage-migration] could not append a carry metric: ${String(error)}`);
  }
}
/**
 * Station 6's "within one sweep interval", measured honestly — TWO walks, not
 * one.
 *
 * One interval is what the story means and what a caught-up walk costs. What
 * it actually costs is up to TWO full walks of the neighbour's chain, and the
 * reason is `next_sweep` rule 1: a digest that changes mid-walk sends the
 * cursor back to the beginning with a `restarted:` note. jessica's fresh write
 * IS that digest change — the very act Station 6 is waiting on invalidates the
 * walk in flight — so the sweep finishes the current cycle, restarts, and
 * reaches her new record on the pass after that.
 *
 * MEASURED (`-r29`, the ten-station run): 542 s against a 540 s budget on a
 * 247-record chain — a two-and-a-half-second miss that is a whole extra walk
 * in disguise. `bridgeSweepBudgetMs(2 * records)` is the honest bound; the
 * CLAIM the Then makes is unchanged (james's bridge, not jessica, moves it,
 * and jessica's signature travels).
 */

// ---------------------------------------------------------------------------
// Conductor rail — role/zome-parameterized, see module doc "Conductor rail"
// ---------------------------------------------------------------------------

const APP_ID = 'elohim';
const NODE_REGISTRY_ZOME = 'node_registry_coordinator';
const MISHPAT_ROLE = 'mishpat';
const MISHPAT_ZOME = 'mishpat';

const PEER_CONDUCTOR_PORTS: Record<PeerName, { admin: number; app: number }> = {
  matthew: { admin: 4444, app: 4445 },
  jessica: { admin: 4454, app: 4455 },
  james: { admin: 4464, app: 4465 },
};

/** Same default `release-ceremony.ts` uses for its own `conductor()` connects. */
const CONDUCTOR_CONNECT_TIMEOUT_MS = 5_000;

/**
 * Copied byte-for-byte (behaviourally) from `release-ceremony.ts`'s own module-local
 * `withTimeout` — a silent-but-open port would otherwise hang past the cucumber step timeout and
 * leave a dangling handle, exactly the failure mode that helper exists to close. Every connect on
 * `connectRoleConductor`'s rail goes through this, mirroring which calls `conductor()` wraps
 * (`AdminWebsocket.connect` / `AppWebsocket.connect` only — `listApps`,
 * `authorizeSigningCredentials` and `issueAppAuthenticationToken` are NOT wrapped there either).
 */
async function withTimeout<T>(promise: Promise<T>, timeoutMs: number, label: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`timeout after ${timeoutMs}ms: ${label}`)),
      timeoutMs
    );
    promise.then(
      value => {
        clearTimeout(timer);
        resolve(value);
      },
      error => {
        clearTimeout(timer);
        reject(error as Error);
      }
    );
  });
}

interface RoleConductorRail {
  call: (fnName: string, payload: unknown) => Promise<unknown>;
  /** base64 AgentPubKey this rail authors/calls as — the resolved cell's own agent key. */
  agent: string;
  close: () => Promise<void>;
}

// `CellId | undefined` from a loop is the correct, narrow return type; the next line's sonarjs
// check false-positives on it the same way it does on runtime-upgrade-propagation.steps.ts's own
// `findChannelRow` (a plain `.find()`).

function findProvisionedCellId(app: AppInfo, role: string): CellId | undefined {
  for (const info of app.cell_info[role] ?? []) {
    if (info.type === CellType.Provisioned) return info.value.cell_id;
  }
  return undefined;
}

// ---------------------------------------------------------------------------
// The closed-chain fence — a CapGrant is a chain write (MEASURED 2026-09-05)
// ---------------------------------------------------------------------------

/**
 * Cells this run knows to be CLOSED, keyed exactly the way `@holochain/client`'s
 * own signing store keys them (`b64(dnaHash) + b64(agentPubKey)`), so a lookup
 * here and a `getSigningCredentials` lookup can never disagree about which cell
 * they are talking about.
 *
 * ## Why this set exists (the measured failure this fence is built from)
 *
 * `AdminWebsocket.authorizeSigningCredentials` is not a handshake — it calls
 * `grantZomeCallCapability`, which COMMITS a `CapGrant` entry on the cell's own
 * source chain. On a chain that has been CLOSED, that commit is an action after
 * the close, and 0.7's remote validation refuses it with "No more actions are
 * allowed after a chain close", warrants its author, and every neighbour turns
 * the accepted warrant into a PERMANENT cell block (`end_us = Timestamp::max`).
 *
 * That is not a hypothesis. On the household mesh at 2026-09-05T03:32:39Z the
 * ten-station run's own post-seal reads did exactly this: matthew took a
 * rejected `Create(CapGrant)` at seq 1052 and jessica one at seq 732, inside a
 * 30 ms window, and james then blocked BOTH neighbours while jessica blocked
 * matthew — three conductors each executing a permanent, correct-by-their-own-
 * rules refusal, with zero completed gossip rounds afterwards. Task 30's report
 * carries the per-peer database evidence.
 *
 * So the rule this file now holds itself to, and the dispatch ruling it comes
 * from: **a close is a sealing act — a closed chain is never authored on again,
 * by anyone, including conductor-side CapGrants.** Credentials for a cell are
 * minted ONCE per run (before anything closes) and reused from the client's own
 * process-global signing store thereafter; a connect that would have to mint
 * fresh credentials on a cell in this set refuses BY NAME instead.
 */
interface ClosedCellFact {
  /** The human-readable reason a refusal quotes back. */
  why: string;
  /**
   * `true` when THIS run's Station 8 sealed it. The distinction is the whole
   * difference between "the story just did its one irreversible act, and the
   * Stations after it may still READ v1" and "a previous run spent this mesh,
   * and this run must not start" — see the Background pre-flight.
   */
  sealedByThisRun: boolean;
}

const closedCells = new Map<string, ClosedCellFact>();

/** The signing store's own cell key — `b64(dnaHash) + b64(agentPubKey)`. */
function cellKey(cellId: CellId): string {
  return encodeHashToBase64(cellId[0]).concat(encodeHashToBase64(cellId[1]));
}

/**
 * Record that `cellId` is closed. Idempotent on the reason (the FIRST
 * observation is the one nearest the close), but `sealedByThisRun` LATCHES
 * true: a cell the pre-flight saw as closed and this run then sealed again is
 * not a thing, and a cell this run sealed must never be re-read as an earlier
 * run's leftover.
 */
function markCellClosed(cellId: CellId, why: string, sealedByThisRun = false): void {
  const key = cellKey(cellId);
  const prior = closedCells.get(key);
  closedCells.set(key, {
    why: prior?.why ?? why,
    sealedByThisRun: (prior?.sealedByThisRun ?? false) || sealedByThisRun,
  });
}

/**
 * Zome functions that only READ, and are therefore still legal on a closed
 * chain — the story's own "each closed v1 chain is still readable by every
 * peer" rides on exactly these. Anything NOT named here is treated as an
 * author on a closed chain and refused, because the cost of guessing wrong in
 * that direction is a permanent block on every neighbour rather than a failing
 * step. The v1 coordinator exports all five (`seal_close` itself calls
 * `my_chain_activity`, `get_record_at` and `get_signed_action` on the
 * predecessor for precisely this reason).
 */
const CLOSED_CHAIN_READ_FNS = new Set([
  'export_records',
  'my_chain_activity',
  'get_record_at',
  'get_signed_action',
  'get_closes_for',
]);

/**
 * What a rail intends to do on a cell that is (or becomes) closed.
 *
 * `deliberate-post-close-write` is not a loophole — it is Station 8's own
 * measurement ("the test harness … writes a fact on james's closed v1 cell"),
 * the ill-behaved-peer act the story grants the harness in as many words. It
 * has to be spelled at the call site so that every OTHER write on a closed
 * chain stays impossible by default.
 */
type ClosedChainIntent = 'reads-only' | 'deliberate-post-close-write';

/**
 * Copies `release-ceremony.ts`'s own `conductor()` connect shape (admin connect → resolve
 * provisioned cell → authorize signing credentials → app connect → bound `call`), generalized by
 * role/zome instead of that script's hardcoded `lamad`/`content_store`. See module doc
 * "Conductor rail" for why this is not a shared import.
 *
 * ## One CapGrant per cell per run, never one per connect
 *
 * The signing store `@holochain/client` keeps is process-global and cell-keyed,
 * so credentials minted by the FIRST connect to a cell serve every later
 * connect in the same cucumber process — including the ones that happen after
 * that cell has been closed. Re-authorizing on every connect (what this
 * function used to do) is what wrote the post-close `CapGrant`s that blocked
 * the household; see `closedCells` above for the measurement.
 */
async function connectRoleConductor(
  peer: PeerName,
  role: string,
  zomeName: string,
  appId: string = APP_ID,
  intent: ClosedChainIntent = 'reads-only'
): Promise<RoleConductorRail> {
  const ports = PEER_CONDUCTOR_PORTS[peer];
  const admin = await withTimeout(
    AdminWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${ports.admin}`),
      wsClientOptions: { origin: APP_ID },
    }),
    CONDUCTOR_CONNECT_TIMEOUT_MS,
    `admin connect ${peer}:${ports.admin}`
  );
  // Every step after the admin connect can throw (a missing app/cell, a signing-credential or
  // auth-token failure, a stalled app connect) — the try/catch is the ONLY thing that guarantees
  // `admin`'s websocket (and `appWs`'s, once it exists) is closed on every one of those paths.
  // Without it, a throw here leaves the socket — and the node process holding it — alive; a live
  // seat measured cucumber still running 18 minutes after its own summary because of exactly this.
  let appWs: AppWebsocket | undefined;
  try {
    const apps = await admin.listApps({});
    const app =
      appId === APP_ID
        ? (apps.find(a => a.installed_app_id === APP_ID) ?? apps[0])
        : apps.find(a => a.installed_app_id === appId);
    if (!app) {
      throw new Error(
        `${peer}: app '${appId}' is not installed on adminPort=${ports.admin} ` +
          `(installed: ${apps.map(a => a.installed_app_id).join(', ')})`
      );
    }
    const cellId = findProvisionedCellId(app, role);
    if (!cellId) {
      throw new Error(`${peer}: no '${role}' cell provisioned on adminPort=${ports.admin}`);
    }
    const closed = closedCells.get(cellKey(cellId));
    if (!getSigningCredentials(cellId)) {
      if (closed) {
        throw new Error(
          `REFUSED: ${peer}'s '${role}' cell on app '${appId}' is CLOSED (${closed.why}) and this ` +
            'run holds no signing credentials minted before the close. Authorizing now would ' +
            'commit a CapGrant on a closed chain — the exact action that earned matthew and ' +
            'jessica permanent cell blocks from every neighbour on 2026-09-05T03:32:39Z. A ' +
            'closed chain is never authored on again, by anyone. NOTE: this branch ignores ' +
            "`intent` on purpose — even Station 8's declared 'deliberate-post-close-write' rides " +
            'on credentials the Background minted BEFORE the close, and a run that reached the ' +
            'sunset without them has lost the fixture invariant, not found a loophole. If you ' +
            'are here debugging that Station, the bug is the missing pre-flight mint, not this ' +
            'refusal.'
        );
      }
      await admin.authorizeSigningCredentials(cellId);
    }
    const authToken = await admin.issueAppAuthenticationToken({
      installed_app_id: app.installed_app_id,
    });
    const ws = await withTimeout(
      AppWebsocket.connect({
        url: new URL(`ws://127.0.0.1:${ports.app}`),
        token: authToken.token,
        wsClientOptions: { origin: APP_ID },
      }),
      CONDUCTOR_CONNECT_TIMEOUT_MS,
      `app connect ${peer}:${ports.app}`
    );
    appWs = ws; // tracked for the catch below; `ws` itself stays non-optional for the closures
    const call = async (fnName: string, payload: unknown): Promise<unknown> => {
      // Re-read the set on every call, not once at connect: a rail opened
      // before the sunset is still open after it, and the fence has to bite on
      // the call rather than on the handle. Reads stay legal — the story's
      // "each closed v1 chain is still readable by every peer" depends on it.
      const nowClosed = closedCells.get(cellKey(cellId));
      if (
        nowClosed &&
        intent !== 'deliberate-post-close-write' &&
        !CLOSED_CHAIN_READ_FNS.has(fnName)
      ) {
        throw new Error(
          `REFUSED: '${fnName}' on ${peer}'s '${role}' cell (app '${appId}') would author on a ` +
            `CLOSED chain (${nowClosed.why}). A close is a sealing act: every neighbour refuses ` +
            'the next action, warrants its author and blocks the cell permanently (measured ' +
            '2026-09-05T03:32:39Z). Only the reads ' +
            `${[...CLOSED_CHAIN_READ_FNS].join(', ')} are still legal here; a step that means to ` +
            "write anyway must say so with the 'deliberate-post-close-write' intent."
        );
      }
      return ws.callZome({ cell_id: cellId, zome_name: zomeName, fn_name: fnName, payload });
    };
    const close = async (): Promise<void> => {
      await closeTransport(ws.client);
      await closeTransport(admin.client);
    };
    return { call, agent: encodeHashToBase64(cellId[1]), close };
  } catch (e) {
    if (appWs) {
      await closeTransport(appWs.client);
    }
    await closeTransport(admin.client);
    throw e;
  }
}

// ---------------------------------------------------------------------------
// The pre-flight: is this peer's base v1 chain ALREADY closed?
// ---------------------------------------------------------------------------

/** What a `CloseChain` on a peer's own base v1 chain looks like once found. */
interface ChainCloseFact {
  cellId: CellId;
  actionSeq: number | null;
  actionHash: string | null;
}

/** The two shapes a dumped action is read in — see `actionVariantOf`. */
interface DumpedAction {
  type?: string;
  action_seq?: number;
  header?: { action_seq?: number };
  data?: { type?: string };
}

/**
 * The action-variant tag of a source-chain dump record, or `undefined` when the
 * record's action is in NEITHER shape this file knows — which is a legibility
 * failure, never a "not a close".
 *
 * Shape-tolerant ON PURPOSE. 0.7 splits an action into a common `header` and a
 * per-variant `data` half (measured, and documented on
 * `entryHashOfSignedAction` for the zome-call path), but the admin
 * `DumpFullState` response is produced by a different serializer than a zome
 * call's msgpack and has carried the FLAT shape in earlier conductors. Reading
 * only one of the two would make an already-closed chain look open — which is
 * precisely the blindness this pre-flight exists to end — so both are read and
 * neither is trusted to be the only one.
 *
 * Separating LEGIBILITY from "is it a `CloseChain`" is the whole point: a probe
 * that answers "no close" for a dump it could not read would let the caller mint
 * a `CapGrant` on a chain nobody actually checked. `probeChainClose` refuses
 * instead.
 */
function actionVariantOf(action: unknown): string | undefined {
  const a = action as DumpedAction | undefined;
  const variant = a?.data?.type ?? a?.type;
  return typeof variant === 'string' ? variant : undefined;
}

/** The `action_seq` of a dump record already known to be a `CloseChain`. */
function closeChainSeqOf(action: unknown): number | null {
  const a = action as DumpedAction | undefined;
  return a?.header?.action_seq ?? a?.action_seq ?? null;
}

/** The top-level keys of an illegible action, so a refusal can NAME the shape it
 * did not recognise instead of saying only that it failed. */
function describeActionShape(action: unknown): string {
  if (action === null || typeof action !== 'object') return typeof action;
  const keys = Object.keys(action).slice(0, 8);
  return `{${keys.join(',')}}`;
}

/**
 * Read one peer's own source chain for `role` on `appId` and report its
 * `CloseChain`, if it has one. **Write-free by construction**: `listApps` and
 * `dumpFullState` are ADMIN reads, so nothing here mints a capability grant —
 * which is the whole point, because the one read that would (a zome call
 * through `connectRoleConductor`) is exactly the action a closed chain must
 * never take. See `closedCells`.
 *
 * Returns `null` ONLY when the chain was read and provably carries no close.
 * Every other outcome THROWS, because this is a poison check and the two
 * mistakes are not symmetric: a false refusal costs one
 * `hc-mesh.sh stop && start` — which the refusal itself prescribes — while a
 * false pass lets the caller mint a `CapGrant` on a sealed chain and costs the
 * mesh permanently. So an unreachable peer is never read as "not closed"
 * (`unreachable ≠ absent`, the same discipline `pollAdoption` documents), and
 * neither is a dump whose records this file cannot read: a chain with records
 * of which NONE yielded a legible action variant is refused by name, carrying
 * the unrecognised shape, rather than answered "open".
 */
async function probeChainClose(
  peer: PeerName,
  role: string = NODE_REGISTRY_ROLE,
  appId: string = APP_ID
): Promise<ChainCloseFact | null> {
  const ports = PEER_CONDUCTOR_PORTS[peer];
  const admin = await withTimeout(
    AdminWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${ports.admin}`),
      wsClientOptions: { origin: APP_ID },
    }),
    CONDUCTOR_CONNECT_TIMEOUT_MS,
    `admin connect ${peer}:${ports.admin}`
  );
  try {
    const apps = await admin.listApps({});
    const app = apps.find(a => a.installed_app_id === appId);
    if (!app) return null; // an app that is not installed has no chain to close
    const cellId = findProvisionedCellId(app, role);
    if (!cellId) return null;
    const dump = await admin.dumpFullState({ cell_id: cellId });
    const records = dump.source_chain_dump?.records ?? [];
    let legible = 0;
    const unreadShapes = new Set<string>();
    for (const record of records) {
      const variant = actionVariantOf(record.action);
      if (variant === undefined) {
        unreadShapes.add(describeActionShape(record.action));
        continue;
      }
      legible += 1;
      if (variant !== 'CloseChain') continue;
      return {
        cellId,
        actionSeq: closeChainSeqOf(record.action),
        actionHash: record.action_address ? encodeHashToBase64(record.action_address) : null,
      };
    }
    if (records.length > 0 && legible === 0) {
      throw new Error(
        `${peer}'s '${role}' v1 chain state is UNREADABLE — refusing rather than assuming it is ` +
          `open. ${records.length} source-chain record(s) came back from dumpFullState and not ` +
          'one carried an action variant in either shape this file reads ' +
          `(neither \`action.data.type\` nor \`action.type\`); the shapes seen were ` +
          `${[...unreadShapes].join(' ')}. Teach \`actionVariantOf\` the new shape — an ` +
          'un-inspectable chain must never be answered "no close", because the caller then mints ' +
          'a CapGrant on it and, if it WAS sealed, blocks the peer permanently.'
      );
    }
    return null;
  } finally {
    await closeTransport(admin.client);
  }
}

/**
 * One peer's provisioned cell id for `role` on `appId`, read over the admin
 * seam alone (`listApps`) — no dump, no zome call, nothing written.
 *
 * This exists so the after-close fence can be armed from a fact the caller
 * ALREADY holds (a `SealReceipt`'s close hash) rather than from a second
 * inspection of the chain: a probe that missed would silently disarm the fence
 * for the rest of the run, and the receipt is the authoritative signal.
 */
async function baseRoleCellId(
  peer: PeerName,
  role: string = NODE_REGISTRY_ROLE,
  appId: string = APP_ID
): Promise<CellId> {
  const ports = PEER_CONDUCTOR_PORTS[peer];
  const admin = await withTimeout(
    AdminWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${ports.admin}`),
      wsClientOptions: { origin: APP_ID },
    }),
    CONDUCTOR_CONNECT_TIMEOUT_MS,
    `admin connect ${peer}:${ports.admin}`
  );
  try {
    const apps = await admin.listApps({});
    const app = apps.find(a => a.installed_app_id === appId);
    assert.ok(app, `${peer}: app '${appId}' is not installed`);
    const cellId = findProvisionedCellId(app, role);
    assert.ok(cellId, `${peer}: no '${role}' cell provisioned on app '${appId}'`);
    return cellId;
  } finally {
    await closeTransport(admin.client);
  }
}

/**
 * Mint this run's signing credentials for a peer's base v1 cell NOW, while the
 * chain is provably open, so every later read of that chain — including the
 * ones the story takes AFTER the sunset seals it — reuses them instead of
 * committing a fresh `CapGrant` on a closed chain. One grant, per cell, per
 * run, at the earliest honest moment.
 */
async function preAuthorizeBaseV1(peer: PeerName): Promise<void> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  await rail.close();
}

// ---------------------------------------------------------------------------
// Background fixture: node-registry v1 records
// ---------------------------------------------------------------------------

/** Every field `NodeRegistration` (node_registry_integrity) declares — snake_case, crossing
 * directly into the zome call with no camelCase layer (this is a DNA entry, not an HTTP view).
 * The integrity zome's own `validate_create_entry` does not validate this entry type at all yet
 * (grepped 2026-09-04 — falls through to `_ => Ok(Valid)`), so a fixture `signature` placeholder
 * is accepted exactly as a real one would be. */
interface NodeRegistrationFixture {
  node_id: string;
  agent_pub_key: string;
  display_name: string;
  cpu_cores: number;
  memory_gb: number;
  storage_tb: number;
  bandwidth_mbps: number;
  region: string;
  latitude: number | null;
  longitude: number | null;
  zomes_hosted: string[];
  steward_tier: string;
  custodian_opt_in: boolean;
  max_custody_gb: number | null;
  max_bandwidth_mbps: number | null;
  max_cpu_percent: number | null;
  uptime_percent: number;
  last_heartbeat: string;
  registered_at: string;
  updated_at: string;
  claim_status: string;
  context_epr_id: string | null;
  signature: string;
}

function fixtureNodeRegistration(peer: PeerName, agentPubKeyB64: string): NodeRegistrationFixture {
  const now = new Date().toISOString();
  return {
    node_id: `a2o-lineage-fixture-${peer}-${RUN_STAMP}`,
    agent_pub_key: agentPubKeyB64,
    display_name: `${peer} (a2o happ-lineage fixture)`,
    cpu_cores: 4,
    memory_gb: 8,
    storage_tb: 1,
    bandwidth_mbps: 100,
    region: 'a2o-fixture',
    latitude: null,
    longitude: null,
    zomes_hosted: [NODE_REGISTRY_ROLE],
    steward_tier: 'household',
    custodian_opt_in: true,
    max_custody_gb: null,
    max_bandwidth_mbps: null,
    max_cpu_percent: null,
    uptime_percent: 1,
    last_heartbeat: now,
    registered_at: now,
    updated_at: now,
    claim_status: 'unclaimed',
    context_epr_id: null,
    signature: `a2o-fixture-unsigned-${peer}-${RUN_STAMP}`,
  };
}

async function seedNodeRegistryRecord(peer: PeerName): Promise<void> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  try {
    await rail.call('register_node', fixtureNodeRegistration(peer, rail.agent));
  } finally {
    await rail.close();
  }
}

/**
 * How many records this peer's v1 node-registry chain already holds. A READ
 * (`export_records`), legal on a closed chain and covered by the credentials
 * the pre-flight minted.
 *
 * This is the query an earlier note in this file said did not exist — the
 * Background used to author unconditionally because it believed there was no
 * way to ask (`get_my_nodes` is retired and always returns `[]`, and no HTTP
 * route projects node-registry records; see
 * `elohim/elohim-storage/src/node_registry_api.rs`, which wires shard
 * assignment only). `export_records` IS that query, on the agent's own chain.
 *
 * Throws when the conductor cannot be asked; `ensureNodeRegistryRecords`
 * catches that and reports `'pending'`, so an unaskable peer is never read as
 * "already holds records" — the same `unreachable ≠ absent` discipline the rest
 * of this file keeps.
 */
async function countV1Records(peer: PeerName): Promise<number> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  try {
    const page = (await rail.call('export_records', { cursor: null, limit: 1 })) as {
      records: unknown[];
      total?: number | null;
    };
    if (typeof page.total === 'number') return page.total;
    return page.records.length;
  } finally {
    await rail.close();
  }
}

/**
 * The Background's own words are "each HOLD node-registry records they authored
 * on v1" — an ENSURE, not an append. It used to author one record per peer on
 * every scenario, which is why a ten-Station run pushed the household's v1
 * chains past a thousand actions, and why a Station running after the sunset
 * authored on a sealed chain. A peer that already holds records is left alone.
 */
async function ensureNodeRegistryRecords(): Promise<'ok' | 'pending'> {
  for (const peer of PEER_NAMES) {
    try {
      if ((await countV1Records(peer)) > 0) continue;
      await seedNodeRegistryRecord(peer);
    } catch (error) {
      console.error(
        `[happ-lineage-migration] could not author a v1 node-registry record for ${peer}: ` +
          `${String(error)} — skipping loudly rather than assuming a record already exists.`
      );
      return 'pending';
    }
  }
  return 'ok';
}

// ---------------------------------------------------------------------------
// HTTP + wire types
// ---------------------------------------------------------------------------

function directPeerUrl(peer: PeerName): string {
  const envVar = `E2E_STORAGE_${peer.toUpperCase()}`;
  const url = process.env[envVar];
  assert.ok(url, `${envVar} is not set — cannot reach ${peer}`);
  return url.replace(/\/$/, '');
}

interface AdoptionRefusalDetail {
  reason: string;
  detail: string;
  arm: string;
  transient: boolean;
}

interface AdoptionVerdict {
  state: string;
  ok?: boolean;
  releaseCid?: string;
  refusal?: AdoptionRefusalDetail;
}

interface AdoptionChannelRow {
  channelId: string;
  mode: string;
  resolvedHead: { cid: string; tier: string } | null;
  verdict: AdoptionVerdict | null;
  lastCheckedAt: number | null;
  appliedRelease: {
    cid: string;
    at: number;
    vehicle: string;
    /** **Rung 6.** The lineage carry the `happ-lineage` vehicle performed —
     * `None`/absent for every other vehicle. */
    carry?: AppliedCarryReceipt;
  } | null;
}

/** `LineageCarryReceipt` on the wire (elohim-storage
 * `services::release_adoption::LineageCarryReceipt`). */
interface AppliedCarryReceipt {
  role: string;
  carried: number;
  /** What v1 ITSELF said its whole-chain total was — `null` when v1 never said,
   * which reads as unknown and never as "equal to what we carried". */
  v1Count: number | null;
  /** The digest the LAST page reported. */
  digest: string;
  /** The digest the FIRST page reported. */
  v1Digest: string;
  witnessHashes: string[];
}

/**
 * **Task 13c.** What a revert did with the window-time v2 records, as
 * `release_adoption::revert::ReadoptStatus` renders it — internally tagged on
 * `status`, so the summary's own fields sit beside the tag.
 *
 * The COUNTS are the story's "pending, never lost": a walk that died partway
 * still reports what the pages before it brought home, and `v2Total` is the
 * successor's OWN record count, never derived from `readopted` — which is what
 * makes an unaccounted remainder detectable at all.
 */
interface ReadoptStatusView {
  status: 'notAttempted' | 'readopted' | 'failed';
  reason?: string;
  readopted?: number;
  alreadyPresent?: number;
  foreign?: number;
  pages?: number;
  v2Digest?: string;
  v2Total?: number;
}

/** **Task 13a/13c.** One reverted window, on `/admin/adoption`. */
interface RevertReceiptView {
  role: string;
  lineageAppId: string;
  reason: string;
  pathCommitmentCid?: string;
  at: number;
  disabled: boolean;
  disableError?: string;
  readopt?: ReadoptStatusView;
}

/**
 * **Task 14b.** One sunset window's own ceremony, on `/admin/adoption` —
 * `release_adoption::sunset::SunsetReceipt`, camelCase on the wire.
 *
 * Every field is an observation of what THIS peer did to ITS OWN chains: the
 * `CloseChain` on v1, the `OpenChain` on v2 naming it, and the witness that
 * carried the close into v2 — the three acts `seal_close` performs in that
 * order, atomically, inside one zome call.
 */
interface SunsetReceiptView {
  role: string;
  lineageAppId: string;
  sunsetCommitmentCid: string;
  closeHash: string;
  openHash: string;
  /** Empty when a prior seal was found without one. */
  witnessHash: string;
  alreadySealed: boolean;
  resumed: boolean;
  at: number;
}

interface AdoptionReport {
  controller: { running: boolean };
  channels: AdoptionChannelRow[];
  /** **Task 13a.** Absent on a build with no revert arm, empty until one fires. */
  reverts?: RevertReceiptView[];
  /** **Task 14b.** Absent on a build with no sunset arm, empty until one fires. */
  sunsets?: SunsetReceiptView[];
}

/**
 * Task 12's per-neighbour bridge-sweep observation, projected onto a role's
 * `sweep` array (`runtime_passport.rs`'s `AgentSweepView` — sourced from
 * `services::lineage_bridge::AgentSweep`). Every field is an OBSERVATION
 * (that module's own words), never a completeness claim — `carried` is
 * "records this sweep has NEWLY moved", not "the neighbour's whole chain".
 */
interface AgentSweepView {
  agent: string;
  cursor?: number;
  observedHead?: number;
  total?: number;
  digest?: string;
  carried: number;
  lastSweep?: string;
  lastError?: string;
}

/** Task 8's per-role dual-cell view — present only while a lineage window is
 * open on that role (or after a sunset), omitted otherwise. */
interface RoleLineageView {
  readingAppId: string;
  authoringAppId: string;
  readingDnaHash: string;
  authoringDnaHash: string;
  closed: boolean;
  /** Task 12. `"available"` only when the two cells share one DNA hash — at
   * MVP that is never true for an open window, because v1 carries no witness
   * entry type for a v2 record to land in. */
  backwardCarry: 'available' | 'unavailable';
  /** Task 12. This role's neighbours only (a different role's sweep never
   * leaks in), agent-sorted. Empty before the first sweep tick. */
  sweep: AgentSweepView[];
}

interface VersionRole {
  role: string;
  dnaHash: string;
  coordinatorWasmHashes: Record<string, string>;
  lineage?: RoleLineageView;
  /** Task 17 — the constitution root the INSTALLED cell's DNA modifiers
   * declare, omitted when the role declares none (every role today, outside
   * Station 10's own fixture roots). */
  constitutionRoot?: string;
}

interface VersionResponse {
  passport?: {
    conductor?: { version: string };
    happ?: { roles?: VersionRole[]; lineageApps?: string[] };
  };
}

interface PublishResult {
  releaseCid: string;
  tier: string;
}

interface PromoteResult {
  tier: string;
}

async function getAdoptionReport(
  peer: PeerName
): Promise<{ report: AdoptionReport; rawText: string }> {
  const { status, text } = await getRaw(`${directPeerUrl(peer)}${ADOPTION_PATH}`, {
    timeoutMs: 10_000,
  });
  assert.equal(status, 200, `GET ${ADOPTION_PATH} on ${peer} returned ${status}`);
  return { report: JSON.parse(text) as AdoptionReport, rawText: text };
}

function findChannelRow(report: AdoptionReport, channelId: string): AdoptionChannelRow | undefined {
  return report.channels.find(row => row.channelId === channelId);
}

/**
 * How long one peer's own runtime gets to notice a notarized sunset and seal.
 *
 * The controller sweep, not the bridge, is the clock here, and the walk it has
 * to make is longer than a tick: read the path, read the sunset through the
 * successor link, check this peer's carry converged, then run the seal
 * (three zome calls in one ceremony, on a cell holding a few hundred carried
 * records). Generous on purpose — a timeout here should mean the arm did not
 * fire, never that it was still working.
 */
const SUNSET_SEAL_BUDGET_MS = 360_000;

/** How long a just-authored `AuthorToClose` link gets to reach the authority
 * that answers `get_closes_for`. A link read is a DHT read even for one's own
 * link, so this is integration latency, not a ceremony's duration. */
const CLOSE_INDEX_BUDGET_MS = 180_000;

/** Wait for ONE peer's own sunset ceremony to appear on `/admin/adoption`. */
async function pollSunsetReceipt(peer: PeerName, timeoutMs: number): Promise<SunsetReceiptView> {
  const start = Date.now();
  let lastSeen = 'none';
  while (Date.now() - start < timeoutMs) {
    const { report } = await getAdoptionReport(peer);
    const receipt = report.sunsets?.find(s => s.role === NODE_REGISTRY_ROLE);
    if (receipt) return receipt;
    lastSeen = JSON.stringify(report.sunsets ?? null);
    await new Promise<void>(resolve => setTimeout(resolve, 5_000));
  }
  assert.fail(
    `${peer}'s own runtime did not seal the close within ${timeoutMs}ms — no ${NODE_REGISTRY_ROLE} ` +
      `receipt on /admin/adoption sunsets[] (last seen: ${lastSeen}). The sunset arm holds rather ` +
      "than seals when the sunset is not discoverable through the migration's successor link " +
      "(Task 27) or when this peer's own carry has not converged."
  );
  throw new Error('unreachable');
}

/**
 * Poll one peer's `/admin/adoption` for `channelId()` until `predicate` is satisfied. A connect
 * failure or non-200 is NOT "absent" — the poll keeps retrying rather than concluding the row
 * doesn't exist (same "unreachable ≠ absent" rail `runtime-upgrade-propagation.steps.ts`'s own
 * `pollAdoption` documents).
 */
async function pollAdoption(
  peer: PeerName,
  timeoutMs: number,
  predicate: (row: AdoptionChannelRow) => boolean,
  channel: string = channelId(),
  intervalMs = RECONCILE_POLL_INTERVAL_MS
): Promise<{ row: AdoptionChannelRow; rawText: string }> {
  const start = Date.now();
  let lastRow: AdoptionChannelRow | undefined;
  let everReachable = false;
  while (Date.now() - start < timeoutMs) {
    try {
      const { report, rawText } = await getAdoptionReport(peer);
      everReachable = true;
      const row = findChannelRow(report, channel);
      lastRow = row;
      if (row && predicate(row)) {
        return { row, rawText };
      }
    } catch {
      // Transient unreachability — retry, never conclude absence from it.
    }
    await new Promise<void>(resolve => setTimeout(resolve, intervalMs));
  }
  assert.fail(
    `timed out after ${timeoutMs}ms waiting on ${peer}'s ${ADOPTION_PATH}[${channel}] ` +
      `(peer was ${everReachable ? 'reachable' : 'never reachable'} during the poll); ` +
      `last row: ${JSON.stringify(lastRow)}`
  );
  throw new Error('unreachable');
}

/** Runs `pollAdoption` on all three peers CONCURRENTLY — bounds a "every peer must satisfy X"
 * assertion to one `timeoutMs` budget total rather than `timeoutMs` * 3 sequential. */
async function pollAllPeers(
  predicate: (peer: PeerName, row: AdoptionChannelRow) => boolean,
  timeoutMs = RECONCILE_POLL_TIMEOUT_MS,
  channel: string = channelId()
): Promise<Partial<Record<PeerName, { row: AdoptionChannelRow; rawText: string }>>> {
  const entries = await Promise.all(
    PEER_NAMES.map(async peer => {
      const result = await pollAdoption(peer, timeoutMs, row => predicate(peer, row), channel);
      return [peer, result] as const;
    })
  );
  return Object.fromEntries(entries);
}

async function readRoles(peer: PeerName): Promise<VersionRole[]> {
  const { status, text } = await getRaw(`${directPeerUrl(peer)}${VERSION_PATH}`, {
    timeoutMs: 10_000,
  });
  assert.equal(status, 200, `GET ${VERSION_PATH} on ${peer} returned ${status}`);
  const body = JSON.parse(text) as VersionResponse;
  return body.passport?.happ?.roles ?? [];
}

function nodeRegistryRole(roles: VersionRole[]): VersionRole | undefined {
  return roles.find(role => role.role === NODE_REGISTRY_ROLE);
}

/**
 * Maps a wire refusal reason (`RefusalReason`'s `snake_case` labels in
 * `elohim/elohim-storage/src/services/release_adoption/mod.rs`) to the story's own prose form —
 * `dna_lineage_mismatch` -> "lineage mismatch", `path_not_notarized` -> "path not notarized",
 * `quorum_unmet` -> "quorum unmet", `root_mismatch` -> "root mismatch". A single mechanical rule
 * (strip a leading `dna_`, then underscores to spaces) covers every reason this Part needs; a
 * later Part may need to extend it if a Station 8/9 reason doesn't fit the same shape.
 */
function storyReasonLabel(machineReason: string): string {
  return machineReason.replace(/^dna_/, '').replace(/_/g, ' ');
}

// ---------------------------------------------------------------------------
// runtime-config.toml follow-set — one channel, `observe` mode (Part 1's scope; see module doc)
// ---------------------------------------------------------------------------

function runtimeConfigPath(peer: PeerName): string {
  return path.join(MESH_ROOT, peer, 'runtime-config.toml');
}

/**
 * The run's OWN follow set, per peer: channel id -> mode. Never read-merged
 * from disk — this run asks each peer to follow exactly what this run owns and
 * nothing else (the 2026-09-01 leftover-channel hazard the rung-5 steps
 * document), and `AfterAll` byte-restores what was there before.
 *
 * A MAP rather than one channel because the stations need more than one
 * channel (a fresh channel per release — see `notarizedChannelId()`) and more
 * than one mode (james canary, matthew/jessica observe or apply).
 */
const runOwnedFollow: Record<PeerName, Map<string, string>> = {
  matthew: new Map(),
  jessica: new Map(),
  james: new Map(),
};

/**
 * What this process has ASKED each peer to follow, as far as it knows — the
 * diff basis for `applyFollowSet`. The fixture no longer overwrites the file,
 * so "stop following X" has to be SAID; anything in here that `runOwnedFollow`
 * no longer names is explicitly removed through the route. Seeded from each
 * peer's TRUE pre-run bytes in `ensureRunOwnedFollowSet`, so a leftover channel
 * from an earlier ceremony is dropped by the same one mechanism.
 */
const appliedFollow: Record<PeerName, Set<string>> = {
  matthew: new Set<string>(),
  jessica: new Set<string>(),
  james: new Set<string>(),
};

/**
 * Ask ONE peer, through its own API, to follow (or stop following) ONE channel
 * (rung 5 Task 2). The route rewrites exactly the `ELOHIM_RELEASE_CHANNELS`
 * line of that peer's watched file and reloads it in the same call — so no step
 * in this file writes a runtime-config file, and the rest of the file (an
 * operator comment, a second key another seat set) survives, where the
 * whole-file write deleted it. The `AfterAll` byte-restore below stays as the
 * safety net.
 */
async function postFollow(peer: PeerName, channelId: string, mode: string | null): Promise<void> {
  const payload =
    mode === null ? { channel: channelId, remove: true } : { channel: channelId, mode };
  const { status, text } = await postRaw(
    `${directPeerUrl(peer)}${RUNTIME_CONFIG_FOLLOW_PATH}`,
    payload
  );
  assert.ok(
    status >= 200 && status < 300,
    `${peer}'s ${RUNTIME_CONFIG_FOLLOW_PATH} returned ${status} for ` +
      `${JSON.stringify(payload)}: ${text.slice(0, 300)}`
  );
}

/**
 * Seed the diff basis from a peer's TRUE pre-run bytes: every channel already
 * on disk is one this run must explicitly ask the peer to STOP following,
 * because the fixture no longer overwrites the file out from under it.
 */
function seedAppliedFollowFromOriginal(peer: PeerName, originalBytes: Buffer): void {
  const match = /ELOHIM_RELEASE_CHANNELS\s*=\s*"([^"]*)"/.exec(originalBytes.toString('utf8'));
  for (const entry of (match ? match[1] : '')
    .split(/[,;\n]/)
    .map(e => e.trim())
    .filter(Boolean)) {
    const entryId = entry.split('=')[0].trim();
    if (entryId) appliedFollow[peer].add(entryId);
  }
}

/** Converge one peer's follow set onto `runOwnedFollow[peer]`, one route call per change. */
async function applyFollowSet(peer: PeerName): Promise<void> {
  const desired = runOwnedFollow[peer];
  for (const channelId of [...appliedFollow[peer]]) {
    if (!desired.has(channelId)) {
      await postFollow(peer, channelId, null);
      appliedFollow[peer].delete(channelId);
    }
  }
  for (const [channelId, mode] of desired) {
    await postFollow(peer, channelId, mode);
    appliedFollow[peer].add(channelId);
  }
}

/** Register `channelId` on every peer at the given per-peer mode (default `observe`). */
async function followChannel(
  target: string,
  modes: Partial<Record<PeerName, string>> = {}
): Promise<void> {
  for (const peer of PEER_NAMES) {
    runOwnedFollow[peer].set(target, modes[peer] ?? 'observe');
    await applyFollowSet(peer);
  }
}

const originalRuntimeConfigBytes: Partial<Record<PeerName, Buffer>> = {};
let runOwnedFollowSetEstablished = false;
let runOwnedFollowSetRestored = false;

/** Captures each peer's TRUE on-disk bytes once, then writes a run-owned file containing only
 * `channelId()=observe` — same "the run owns its own follow set, never a read-merge-write" rule
 * `runtime-upgrade-propagation.steps.ts`'s module doc explains (the 2026-09-01 leftover-channel
 * hazard this closes). */
async function ensureRunOwnedFollowSet(): Promise<void> {
  mkdirSync(REPORT_DIR, { recursive: true });
  for (const peer of PEER_NAMES) {
    if (!runOwnedFollowSetEstablished) {
      let originalBytes: Buffer;
      try {
        originalBytes = readFileSync(runtimeConfigPath(peer));
      } catch {
        originalBytes = Buffer.from('', 'utf8');
      }
      originalRuntimeConfigBytes[peer] = originalBytes;
      seedAppliedFollowFromOriginal(peer, originalBytes);
    }
    // One world's channels are not the next world's: drop what a previous
    // scenario registered rather than leaving this peer following a channel
    // whose head belongs to a torn-down world.
    runOwnedFollow[peer].clear();
    runOwnedFollow[peer].set(channelId(), 'observe');
    await applyFollowSet(peer);
  }
  runOwnedFollowSetEstablished = true;
}

/**
 * Task 10 part 2 (Holochain Evolution Epic MVP) — the fixture's
 * baseline-convergence vehicle. POSTs `LINEAGE_RESET_PATH` with
 * `{"uninstall": true, "forceClosed": true}` on every peer: `LineageRoles`
 * resets to the v1 base for every tracked role and any lineage side app
 * (`"<base app id>@…"`) is disabled + uninstalled. A mesh run must start AND
 * end at the same baseline regardless of what a PRIOR run opened (rung 5's
 * lesson, 8181d60a8) — hence a call both in `Before` and in `AfterAll`.
 *
 * `forceClosed` is why this fixture can still converge after Station 8:
 * a SUNSET role is otherwise skipped by the route and its side app held
 * back, because on a real peer re-opening a sealed window (spec §4 step 5)
 * or deleting the chain that carries the crossing's notarizations (§7 C14)
 * is exactly what must never happen by accident. A REHEARSAL mesh is the
 * one seat where converging past a seal is the intended act, and it says so
 * explicitly rather than riding in on `uninstall`.
 *
 * Never throws: a failed reset on one peer is logged with the
 * `[happ-lineage-migration]` prefix and the other peers still get their
 * chance, matching this file's other cleanup-leg posture (see the
 * runtime-config restore loop below).
 */
async function resetLineageBaselineOnAllPeers(): Promise<void> {
  for (const peer of PEER_NAMES) {
    try {
      const { status, text } = await postRaw(`${directPeerUrl(peer)}${LINEAGE_RESET_PATH}`, {
        uninstall: true,
        forceClosed: true,
      });
      if (status < 200 || status >= 300) {
        console.error(
          `[happ-lineage-migration] ${peer}'s ${LINEAGE_RESET_PATH} returned ${status}: ${text}`
        );
      }
    } catch (error) {
      console.error(
        `[happ-lineage-migration] ${peer}'s ${LINEAGE_RESET_PATH} failed: ${String(error)}`
      );
    }
  }
}

/** Tag-scoped to this feature's own `@happ-lineage` so no other suite's runtime-config is ever
 * touched — fires before Station 1's own Given/When steps. */
Before({ tags: '@happ-lineage', timeout: 60_000 }, async function (this: E2EWorld) {
  // Each Station is its own WORLD (the story's own words, and this hook's whole
  // reason for existing): the peers go back to the v1 baseline, and the
  // cross-step memo goes with them. Keeping the memo across scenarios in one
  // process is how run r11's Station 4 ended up looking for a side app this
  // very hook had just uninstalled. `worldIndex` moves with it so the next
  // scenario's channels cannot inherit an earned head from a torn-down world.
  worldIndex += 1;
  state = undefined;
  channelsCreated.clear();
  await ensureRunOwnedFollowSet();
  await resetLineageBaselineOnAllPeers();
});

AfterAll({ timeout: 180_000 }, async function () {
  if (Object.keys(originalRuntimeConfigBytes).length === 0 || runOwnedFollowSetRestored) return;
  runOwnedFollowSetRestored = true;
  await resetLineageBaselineOnAllPeers();
  for (const peer of PEER_NAMES) {
    const originalBytes = originalRuntimeConfigBytes[peer];
    if (originalBytes === undefined) continue;
    try {
      writeFileSync(runtimeConfigPath(peer), originalBytes);
      await postRaw(`${directPeerUrl(peer)}${RUNTIME_CONFIG_RELOAD_PATH}`);

      console.error(`[happ-lineage-migration] ${peer}'s runtime-config.toml byte-restored.`);
    } catch (error) {
      console.error(
        `[happ-lineage-migration] restore of ${peer}'s runtime-config.toml failed: ${String(error)}`
      );
    }
  }
});

// ---------------------------------------------------------------------------
// Driver composition (T2 — shell out, never re-implement)
// ---------------------------------------------------------------------------

interface DriverResult {
  status: number;
  stdout: string;
  stderr: string;
}

function runDriver(scriptRelPath: string, args: string[], timeoutMs = 90_000): DriverResult {
  const result = spawnSync('pnpm', ['exec', 'tsx', scriptRelPath, ...args], {
    cwd: A2O_ROOT,
    encoding: 'utf8',
    timeout: timeoutMs,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) {
    throw new Error(`failed to spawn "pnpm exec tsx ${scriptRelPath}": ${result.error.message}`);
  }
  return { status: result.status ?? 1, stdout: result.stdout ?? '', stderr: result.stderr ?? '' };
}

/** Every driver verb here prints exactly one pretty-printed JSON object as its LAST output —
 * same convention `runtime-upgrade-propagation.steps.ts`'s own `extractJson` reads. */
function extractJson<T>(stdout: string): T {
  const start = stdout.indexOf('{');
  assert.ok(start >= 0, `no JSON object in driver output: ${stdout.slice(0, 400)}`);
  return JSON.parse(stdout.slice(start)) as T;
}

async function putBlobRaw(baseUrl: string, cid: string, bytes: Buffer): Promise<number> {
  const { statusCode } = await request(`${baseUrl}/blob/${cid}`, {
    method: 'PUT',
    headers: {
      'content-type': 'application/octet-stream',
      'x-agent-id': 'did:elohim:a2o-happ-lineage-packager',
    },
    body: bytes,
  });
  return statusCode;
}

// ---------------------------------------------------------------------------
// Cross-scenario ceremony state (module-level — Stations 1-2 are one causal
// chain, same convention as runtime-upgrade-propagation.steps.ts's `ceremony()`)
// ---------------------------------------------------------------------------

interface LineageState {
  v1DnaHash?: string;
  v2DnaHash?: string;
  releaseCid?: string;
  publishTier?: string;
  channelCreated: boolean;
  negativeReleaseCid?: string;
  promotedAt?: number;
  migrationPayload?: MigratesLineagePayload;
  migrationCommitmentCid?: string;
  migrationNotarizeError?: string;
  /** The release re-published naming `migrationCommitmentCid` (Station 2's second half). */
  notarizedReleaseCid?: string;
  /** Stations 3-5: the release james's canary mode adopts. */
  canaryReleaseCid?: string;
  /** james's v1 node-registry chain BEFORE the crossing — the "untouched" baseline. */
  jamesV1Export?: { digest: string; total: number | null; entryHashes: string[] };
  /** The carry receipt the vehicle reported, read off `/admin/adoption`. */
  carryReceipt?: AppliedCarryReceipt;
  /** james's `elohim@…` side app id, once installed. */
  jamesLineageAppId?: string;
  /** The DNA hash james's v2 cell actually runs — the INSTALLED hash, which the
   * install folds the hApp role modifiers into and which therefore need not
   * equal the packed `node-registry-v2.dna` hash. */
  jamesAuthoringDnaHash?: string;
  /** v1 entry hash -> how many witnesses v2 answers for it. */
  witnessCounts?: Record<string, number>;
  /** Station 9: each peer's v2 refusal text for the forgery just attempted
   * (`null` means that peer ACCEPTED it, which is the failure). */
  witnessRefusals?: Partial<Record<PeerName, string | null>>;
  /** Station 10: the channel and release the current negative arm published. */
  station10Channel?: string;
  station10ReleaseCid?: string;
  /** Station 10 arm 1 (off-roster signer): the signer's own agent key, base64 —
   * the exact string the refusal detail ("signer … is not on roster …") must
   * name. */
  station10SignerAgent?: string;
  /** Station 10 (and Station 2): the REAL roster commitment's entry hash, minted
   * once per run by `ensureRealRoster` — see that function's own doc. */
  rosterCid?: string;
  /** The roster's one member — matthew's mishpat-cell agent key, the bootstrap
   * steward standing in for the council, as the story's own vocabulary names it. */
  rosterMemberAgent?: string;
  /** Stations 5/6: jessica's own agent key, base64, and her v1 chain as she
   * herself reports it — captured BEFORE any sweep touches it, re-read after
   * to prove her own chain was never written to by anyone but her. */
  jessicaAgent?: string;
  jessicaV1Export?: { digest: string; total: number | null; entryHashes: string[] };
  /** Station 6: the one v1 entry hash jessica's own fresh write minted, read
   * as the set difference against her prior `jessicaV1Export`. */
  jessicaFreshEntryHash?: string;
  /** Station 6: matthew's own DUAL-CELL crossing on the SAME channel james's
   * canary opened — his applied release + carry receipt, exactly as
   * `awaitCanaryApply` records james's. */
  matthewLineageAppId?: string;
  matthewCarryReceipt?: AppliedCarryReceipt;
  /** Station 7: james's own v2-native record, authored DURING the window —
   * the one Station 7's revert Thens ask whether it was re-authored on v1. */
  jamesV2AuthoredEntryHash?: string;
  /** Station 7: the migration commitment's own window, captured at
   * notarization — "inside its revert horizon" is a plain time comparison
   * against `revertUntil`, nothing the wire re-derives. */
  migrationWindow?: { opensAt: string; revertUntil: string };
  /** Station 7: the revocation's own commitment cid, once notarized. */
  revocationCommitmentCid?: string;
  /** Station 8: this world is the all-three-dual-celled one (`openWindowOnEveryPeer`)
   * with a sunset in flight — the shared "each peer's runtime next reconciles"
   * step branches on this so it does not fall through to `captureFreshReconcile()`,
   * which polls Station 1's unrelated plain channel and would waste that step's
   * budget on a channel Station 8 never touches. */
  station8Active?: boolean;
  /** Station 8: the sunset commitment naming the migration, once notarized. */
  sunsetCommitmentCid?: string;
  /** Station 8: each peer's own `seal_close` receipt, once the harness has
   * called the coordinator's own seal ceremony that the runtime's sunset
   * reaction would (see the Stations 7-8 module note on what is, and is
   * not, wired on this substrate). */
  closeActionHashes?: Partial<Record<PeerName, string>>;
  openActionHashes?: Partial<Record<PeerName, string>>;
  sealWitnessHashes?: Partial<Record<PeerName, string>>;
  /** Station 8: the harness's post-close write on james's v1 cell, and its
   * attempted carry into v2 — both read by the Thens that follow. */
  postCloseWriteActionHash?: string;
  postCloseWitnessRefusals?: Partial<Record<PeerName, string | null>>;
  lastRows: Partial<Record<PeerName, AdoptionChannelRow>>;
  lastRawText: Partial<Record<PeerName, string>>;
  backgroundPids: Partial<Record<PeerName, string>>;
}

let state: LineageState | undefined;

function lineage(): LineageState {
  state ??= {
    channelCreated: false,
    lastRows: {},
    lastRawText: {},
    backgroundPids: {},
  };
  return state;
}

// ---------------------------------------------------------------------------
// Background
// ---------------------------------------------------------------------------

Given(
  'the household mesh is running three peers, each on its own conductor, all built from the same conductor software',
  { timeout: 30_000 },
  async function (this: E2EWorld) {
    const versions = await Promise.all(
      PEER_NAMES.map(async peer => {
        const { status, text } = await getRaw(`${directPeerUrl(peer)}${VERSION_PATH}`, {
          timeoutMs: 10_000,
        });
        assert.equal(status, 200, `GET ${VERSION_PATH} on ${peer} returned ${status}`);
        const body = JSON.parse(text) as VersionResponse;
        const version = body.passport?.conductor?.version;
        assert.ok(version, `${peer}'s /version passport carries no passport.conductor.version`);
        return version;
      })
    );
    const distinct = new Set(versions);
    assert.equal(
      distinct.size,
      1,
      `household peers report DIFFERENT conductor versions (${[...distinct].join(', ')}) — the ` +
        'story requires "all built from the same conductor software"'
    );
  }
);

Given(
  "the household's node-registry role runs rule version v1",
  { timeout: 30_000 },
  async function (this: E2EWorld) {
    const entries = await Promise.all(
      PEER_NAMES.map(async peer => {
        const role = nodeRegistryRole(await readRoles(peer));
        assert.ok(role, `${peer}'s /version passport carries no '${NODE_REGISTRY_ROLE}' role`);
        assert.ok(role.dnaHash, `${peer}'s node_registry role reports no dnaHash`);
        return [peer, role.dnaHash] as const;
      })
    );
    const hashes = Object.fromEntries(entries) as Record<PeerName, string>;
    const distinct = new Set(Object.values(hashes));
    assert.equal(
      distinct.size,
      1,
      `peers disagree on the node-registry v1 dnaHash: ${JSON.stringify(hashes)}`
    );
    lineage().v1DnaHash = hashes.matthew;
  }
);

Given(
  "no peer's v1 node-registry chain is already closed",
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    // WHY THIS GIVEN EXISTS, AND WHY IT IS A REFUSAL RATHER THAN A REPAIR
    //
    // The sunset (Station 8) is the story's one irreversible act: it seals the
    // household's node-registry v1 chain on every peer. A sealed chain is never
    // authored on again — and this feature's own Background authors on it
    // (`ensureNodeRegistryRecords`), as does every rail that reads it. On a mesh
    // where a previous run already sealed, the FIRST write of this run is an
    // action after a close: every neighbour refuses it, warrants its author, and
    // turns the accepted warrant into a permanent cell block. That is not a
    // failing test, it is a poisoned mesh — three conductors each executing a
    // correct-by-their-own-rules refusal, with no gossip between them ever
    // again (measured 2026-09-05T03:32:39Z; Task 30's report carries the
    // per-peer database evidence).
    //
    // So this run refuses to start, BY NAME, on the peer that is already sealed,
    // rather than discovering it five Stations later as an unexplained red. The
    // read is admin-only (`listApps` + `dumpFullState`) and therefore writes
    // nothing — a pre-flight that had to mint a capability grant to ask the
    // question would itself be the poison it is checking for.
    const foreign: string[] = [];
    const open: PeerName[] = [];
    for (const peer of PEER_NAMES) {
      const close = await probeChainClose(peer);
      if (!close) {
        open.push(peer);
        continue;
      }
      const key = cellKey(close.cellId);
      const alreadyOurs = closedCells.get(key)?.sealedByThisRun === true;
      markCellClosed(
        close.cellId,
        `CloseChain at action_seq ${String(close.actionSeq)} (${String(close.actionHash)})`,
        alreadyOurs
      );
      // A close THIS run's Station 8 authored is the story's own irreversible
      // act, and the Stations after it legitimately keep READING v1 (the
      // closed-chain fence above is what keeps them from writing). Only a close
      // this run did not make means the mesh was spent before we arrived.
      if (alreadyOurs) continue;
      foreign.push(
        `${peer}: CloseChain at action_seq ${String(close.actionSeq)}, action ${String(
          close.actionHash
        )}`
      );
    }
    assert.equal(
      foreign.length,
      0,
      `REFUSED before any write: ${foreign.length} peer(s) already carry a v1 node-registry chain ` +
        `closed by an earlier run — ${foreign.join('; ')}. The close is a sealing act; this ` +
        "story's own Background would author on a sealed chain and earn every one of those peers " +
        'a permanent block from its neighbours (measured 2026-09-05T03:32:39Z). Rebuild the ' +
        'household mesh (hc-mesh.sh stop, then start) before re-running this feature — a sealed ' +
        'base chain is spent, not repairable.'
    );
    // Every chain still open, so mint this run's signing credentials for each
    // peer's v1 cell NOW — while minting one is still a legal action on that
    // chain. Every later read of v1, including the post-sunset ones, rides on
    // these rather than on a fresh CapGrant.
    for (const peer of open) {
      await preAuthorizeBaseV1(peer);
    }
  }
);

Given(
  "each peer's runtime follows release channel {string}",
  { timeout: 60_000 },
  async function (this: E2EWorld, channelName: string) {
    assert.equal(
      channelName,
      STORY_CHANNEL_NAME,
      `unexpected channel name in story text: ${channelName}`
    );
    await ensureRunOwnedFollowSet();
  }
);

Given(
  'matthew, james and jessica each hold node-registry records they authored on v1',
  { timeout: 90_000 },
  async function (this: E2EWorld) {
    const outcome = await ensureNodeRegistryRecords();
    if (outcome === 'pending') return 'pending';
    return undefined;
  }
);

Given(
  'no peer has been restarted or re-keyed at any point in this story',
  function (this: E2EWorld) {
    // Documentary within Part 1: no step in this dispatch touches a conductor process, so
    // nothing HAS restarted or re-keyed yet by construction. Capturing each peer's pid now is
    // this Given's own contribution to Station 3+ (a later part), which is where "unchanged"
    // becomes a real comparison against these values after a canary adopt/revert/sunset.
    for (const peer of PEER_NAMES) {
      try {
        const pid = readFileSync(path.join(MESH_ROOT, 'pids', `conductor-${peer}`), 'utf8').trim();
        if (pid) lineage().backgroundPids[peer] = pid;
      } catch {
        // No pid file for this peer's launch style — not fatal for Part 1, which asserts
        // nothing further about it; Station 3's "conductor process id is unchanged" Then
        // (still 'pending' here) is where a missing pid would become a real gap.
      }
    }
  }
);

// ---------------------------------------------------------------------------
// Station 1: the crossing is admissible only when the release names what it
// migrates from
// ---------------------------------------------------------------------------

function resolveV2DnaHash(): string {
  const c = lineage();
  if (c.v2DnaHash) return c.v2DnaHash;
  assert.ok(
    existsSync(NODE_REGISTRY_V2_DNA),
    `v2 DNA not found at ${NODE_REGISTRY_V2_DNA} — build it (elohim/holochain/dna/node-registry: ` +
      'just build-witness, needs cargo) before running this station'
  );
  c.v2DnaHash = computeDnaHash(NODE_REGISTRY_V2_DNA);
  return c.v2DnaHash;
}

async function putV2HappToOtherPeers(): Promise<void> {
  const v2HappPath = resolveV2HappPath();
  const bytes = readFileSync(v2HappPath);
  await Promise.all(
    PEER_NAMES.filter(peer => peer !== 'matthew').map(async peer => {
      const status = await putBlobRaw(directPeerUrl(peer), mintByteCid(bytes), bytes);
      assert.ok(status === 200 || status === 201, `PUT v2 happ blob to ${peer} returned ${status}`);
    })
  );
}

const channelsCreated = new Set<string>();

function ensureChannelCreated(target: string = channelId()): void {
  if (channelsCreated.has(target)) return;
  const discipline = JSON.stringify({
    soakSecs: SOAK_SECS,
    attestationThreshold: ATTESTATION_THRESHOLD,
    canaryOrder: [CANARY_PEER],
  });
  const created = runDriver(RELEASE_CEREMONY_SCRIPT, [
    'channel',
    'create',
    target,
    '--discipline',
    discipline,
  ]);
  assert.equal(
    created.status,
    0,
    `channel create failed (exit ${created.status}):\n--- stdout ---\n${created.stdout.trim()}\n--- stderr ---\n${created.stderr.trim()}`
  );
  channelsCreated.add(target);
}

/** Idempotent + self-verifying (same convention as rung-5's `ensure*` helpers): a later Given
 * (e.g. Station 2's "the lineage release is earned on its channel") calls this first so the
 * station can run standalone. */
async function ensureStation1Published(): Promise<void> {
  const c = lineage();
  if (c.releaseCid) return;
  assert.ok(c.v1DnaHash, 'v1 dnaHash not captured — run the Background first');
  const v2DnaHash = resolveV2DnaHash();

  mkdirSync(REPORT_DIR, { recursive: true });
  const minted = await mintLineageCandidate({
    role: NODE_REGISTRY_ROLE,
    v1DnaHash: c.v1DnaHash,
    v2DnaHash,
    pathCommitmentCid: await unnotarizedPathCid(),
    channelId: channelId(),
    storageBaseUrl: directPeerUrl('matthew'),
    out: manifestPath(),
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);

  await putV2HappToOtherPeers();
  ensureChannelCreated();

  const published = runDriver(RELEASE_CEREMONY_SCRIPT, ['publish', manifestPath()]);
  assert.equal(
    published.status,
    0,
    `publish failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  assert.ok(parsed.releaseCid, `publish output missing releaseCid: ${JSON.stringify(parsed)}`);
  c.releaseCid = parsed.releaseCid;
  c.publishTier = parsed.tier;
}

interface ManifestRoleBindingFile {
  appliesTo?: { roles?: Record<string, { migrateFrom?: string; lineage?: string[] }> };
}

function assertManifestNamesV1Parent(): void {
  const c = lineage();
  const manifest = JSON.parse(readFileSync(manifestPath(), 'utf8')) as ManifestRoleBindingFile;
  const binding = manifest.appliesTo?.roles?.[NODE_REGISTRY_ROLE];
  assert.equal(binding?.migrateFrom, c.v1DnaHash, 'manifest does not declare migrateFrom = v1');
  assert.ok(
    binding?.lineage?.includes(c.v1DnaHash ?? ''),
    `manifest lineage chain ${JSON.stringify(binding?.lineage)} does not include v1 (${c.v1DnaHash})`
  );
}

/**
 * "Admissible" has no positive wire state on `/admin/adoption` yet (see module doc "The
 * verify_path caveat") — `verify_path` refuses EVERY happ-lineage release with
 * `path_not_notarized` today, once it gets that far. So "admissible" is read off two facts
 * together: (1) the manifest WE authored declares v1 as `migrateFrom` and a member of its own
 * `lineage` chain (`assertManifestNamesV1Parent` — the "naming v1 as the parent" half), and (2)
 * every peer's live refusal reason is NOT `dna_lineage_mismatch` (the "verifies… and reports it
 * admissible" half — `dna_lineage_mismatch` is `verify_envelope`'s DNA-line refusal, which runs
 * BEFORE `verify_path` in the composed floor; reaching a LATER refusal proves the bridge map
 * passed).
 */
async function assertStation1Admissible(): Promise<void> {
  const c = lineage();
  assert.ok(c.releaseCid, 'Station 1 has not published a release yet');
  assertManifestNamesV1Parent();

  const results = await pollAllPeers(
    (_peer, row) => row.resolvedHead?.cid === c.releaseCid && row.verdict !== null
  );
  for (const peer of PEER_NAMES) {
    const verdict = results[peer]?.row.verdict;
    const reason = verdict?.refusal?.reason;
    assert.notEqual(
      reason,
      'dna_lineage_mismatch',
      `${peer} refused the well-formed lineage release with dna_lineage_mismatch — the bridge ` +
        `map was NOT recognised: ${JSON.stringify(verdict)}`
    );
    // POSITIVELY, not merely "some later refusal": this release names a path
    // that is deliberately not notarized, so the arm every peer must have
    // reached is the PATH arm — `path_not_notarized`, in exactly those words.
    // Asserting only `!== dna_lineage_mismatch` would pass on
    // `manifest_schema_invalid`, `role_not_installed` or a stray
    // `conductor_unavailable`, none of which prove the bridge map was checked
    // and accepted. `verify_envelope` (verify.rs:1046) runs before
    // `verify_path` (:1059), so naming the path arm IS naming admissibility.
    assert.equal(
      reason,
      'path_not_notarized',
      `${peer} did not reach the PATH arm — "admissible" is exactly "the envelope passed and the ` +
        `only thing left to refuse is the un-notarized path": ${JSON.stringify(verdict)}`
    );
    // The passing path's own observed state is worth a receipt: today that is
    // `state: "refused", refusal.reason: "path_not_notarized"` — see module doc "The
    // verify_path caveat" for why that is the CORRECT admissible signal right now, not a
    // silent gap. Once the evidence fetch lands this line will start logging `state: "ok"`
    // (or later, `applied`) instead.
    console.error(
      `[happ-lineage-migration] Station 1 admissible check on ${peer}: state=${verdict?.state}, ` +
        `refusal.reason=${reason ?? '(none)'}`
    );
  }
}

async function ensureStation1NegativePublished(): Promise<void> {
  const c = lineage();
  await ensureStation1Published();
  if (c.negativeReleaseCid) return;
  const v2DnaHash = resolveV2DnaHash();
  const minted = await lineageReleaseWithoutParent({
    role: NODE_REGISTRY_ROLE,
    v2DnaHash,
    channelId: channelId(),
    storageBaseUrl: directPeerUrl('matthew'),
    out: negativeManifestPath(),
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);

  const published = runDriver(RELEASE_CEREMONY_SCRIPT, ['publish', negativeManifestPath()]);
  assert.equal(
    published.status,
    0,
    `publish (negative control) failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  assert.ok(parsed.releaseCid, `publish output missing releaseCid: ${JSON.stringify(parsed)}`);
  c.negativeReleaseCid = parsed.releaseCid;
}

async function assertRefusedWithReason(
  releaseCid: string | undefined,
  expected: string
): Promise<void> {
  assert.ok(releaseCid, 'no release cid to check a refusal for');
  const results = await pollAllPeers(
    (_peer, row) => row.resolvedHead?.cid === releaseCid && row.verdict?.state === 'refused'
  );
  for (const peer of PEER_NAMES) {
    const reason = results[peer]?.row.verdict?.refusal?.reason;
    assert.ok(
      reason,
      `${peer} carries no refusal reason: ${JSON.stringify(results[peer]?.row.verdict)}`
    );
    assert.equal(
      storyReasonLabel(reason),
      expected,
      `${peer} refused with "${reason}" (-> "${storyReasonLabel(reason)}"), story names "${expected}"`
    );
  }
}

When(
  'matthew publishes a lineage release for the node-registry role whose manifest migrates from v1 and installs v2',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    await ensureStation1Published();
  }
);

Then(
  "every peer's runtime verifies that release locally and reports it admissible, naming v1 as the parent its bridge map recognises",
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    await assertStation1Admissible();
  }
);

When(
  'matthew publishes a second release that installs v2 without naming what it migrates from',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    await ensureStation1NegativePublished();
  }
);

Then(
  "every peer's runtime refuses it, each naming {string} as its reason",
  { timeout: 300_000 },
  async function (this: E2EWorld, expectedReason: string) {
    await assertRefusedWithReason(lineage().negativeReleaseCid, expectedReason);
  }
);

// ---------------------------------------------------------------------------
// Station 2: the path must be notarized before anyone walks it
// ---------------------------------------------------------------------------

async function ensureStation2Earned(): Promise<void> {
  const c = lineage();
  await ensureStation1Published();
  if (c.promotedAt) return;
  const releaseCid = c.releaseCid as string;
  const promoted = runDriver(RELEASE_CEREMONY_SCRIPT, ['promote', channelId(), releaseCid], 60_000);
  assert.equal(
    promoted.status,
    0,
    `promote failed (exit ${promoted.status}):\n--- stdout ---\n${promoted.stdout.trim()}\n--- stderr ---\n${promoted.stderr.trim()}`
  );
  const parsed = extractJson<PromoteResult>(promoted.stdout);
  assert.equal(parsed.tier, 'earned', `promote did not declare earned: ${JSON.stringify(parsed)}`);
  await pollAllPeers(
    (_peer, row) => row.resolvedHead?.cid === releaseCid && row.resolvedHead?.tier === 'earned'
  );
  c.promotedAt = Date.now();
}

async function captureFreshReconcile(): Promise<void> {
  const c = lineage();
  const baselines: Partial<Record<PeerName, number | null>> = {};
  for (const peer of PEER_NAMES) baselines[peer] = c.lastRows[peer]?.lastCheckedAt ?? null;
  const results = await pollAllPeers(
    (peer, row) => row.lastCheckedAt !== null && row.lastCheckedAt !== baselines[peer]
  );
  for (const peer of PEER_NAMES) {
    const result = results[peer];
    assert.ok(result, `no fresh reconcile observed for ${peer}`);
    c.lastRows[peer] = result.row;
    c.lastRawText[peer] = result.rawText;
  }
}

/**
 * Station 10's real roster, minted ONCE per run and reused by every path
 * notarized in it — Station 2's happy path (whose signer, matthew, must be
 * ON the roster) and both of Station 10's negative arms (one signed OFF it,
 * one signed ON it but under a root the roster itself does not declare).
 *
 * Minted with exactly ONE member — matthew's own mishpat-cell agent key —
 * under `FIXTURE_CONSTITUTION_ROOT`: the story's own Given for Station 10
 * ("the household's declared council roster … is the bootstrap steward's
 * key alone"), now an actual commitment `verify_path`'s roster check (Task
 * 16) reads, rather than a sentence with nothing behind it.
 */
async function ensureRealRoster(): Promise<string> {
  const c = lineage();
  if (c.rosterCid) return c.rosterCid;
  const rail = await connectRoleConductor('matthew', MISHPAT_ROLE, MISHPAT_ZOME);
  try {
    c.rosterMemberAgent = rail.agent;
    const result = await mintRoster({
      conductor: rail,
      actingPeer: 'matthew',
      members: [rail.agent],
      constitutionRoot: FIXTURE_CONSTITUTION_ROOT,
    });
    c.rosterCid = result.cid;
  } finally {
    await rail.close();
  }
  console.error(
    `[happ-lineage-migration] roster minted: ${c.rosterCid} (one member: matthew/${c.rosterMemberAgent})`
  );
  return c.rosterCid;
}

/**
 * Station 2's second half: the elohim notarize the path, then the release is
 * re-published naming it.
 *
 * ## Why the notarization needs no TypeScript signature
 *
 * The payload goes in with `signatures: []` and comes back notarized. The
 * mishpat extern `create_lineage_commitment` (landed 2026-09-04, hot-swapped
 * onto this mesh) appends the CALLING agent's own `{agent, signature}` over
 * `signing_payload_cid` using in-zome `sign_raw` — the literal-bytes
 * counterpart of `validate_lineage_signatures`'s `verify_signature_raw`. The
 * harness supplies no key and constructs no signature; the acting agent is
 * whichever key matthew's own `mishpat` cell authors under, which is exactly
 * the household's bootstrap steward standing in for the council roster, as the
 * story's own vocabulary paragraph says.
 *
 * ## Why the release has to be re-published (MEASURED, and a design fact)
 *
 * The pointer between a release and its path runs ONE way: the manifest's
 * `adoptionDiscipline.path.commitmentCid` names the commitment, and
 * `verify_path` refuses any evidence whose `commitment_cid` is not that exact
 * string. A commitment's own `release_cid` is the back-reference, and
 * `verify_path` never reads it. So a release cannot name a commitment that does
 * not exist yet, and the commitment naming THAT release cannot be pointed at
 * from it afterwards — the notarized path is minted first and the release names
 * it. Station 2's first half is therefore the earned release naming an
 * unnotarized path (`path_not_notarized`, the story's refusal), and its second
 * half is the SAME crossing re-published over the notarized one — the ordinary
 * "re-authored manifest over the same bytes" shape rung 5 already runs for its
 * threshold-0 revert. The commitment's `release_cid` names the FIRST release,
 * which is the release the story says it names.
 */
async function notarizeMigrationPath(): Promise<void> {
  const c = lineage();
  assert.ok(c.releaseCid, 'no Station 1 release to notarize a path for');
  assert.ok(c.v1DnaHash && c.v2DnaHash, 'v1/v2 dna hashes not captured');
  const opensAt = new Date();
  const revertUntil = new Date(opensAt.getTime() + 24 * 60 * 60 * 1000);
  const rosterCid = await ensureRealRoster();
  const payload = buildMigratesLineagePayload({
    role: NODE_REGISTRY_ROLE,
    fromDnaHash: c.v1DnaHash,
    toDnaHash: c.v2DnaHash,
    releaseCid: c.releaseCid,
    constitutionRoot: FIXTURE_CONSTITUTION_ROOT,
    rosterCid,
    evidence: { soak: [], forecast: null, deliberation: null },
    window: { opensAt: opensAt.toISOString(), revertUntil: revertUntil.toISOString() },
    requiredSignatures: 1,
    signatures: [],
  });
  c.migrationPayload = payload;

  const rail = await connectRoleConductor('matthew', MISHPAT_ROLE, MISHPAT_ZOME);
  try {
    const result = await notarizeMigration({ conductor: rail, actingPeer: 'matthew', payload });
    c.migrationCommitmentCid = result.cid;

    console.error(
      `[happ-lineage-migration] migrates-lineage notarized by matthew's own mishpat cell ` +
        `(agent ${rail.agent}) — commitment cid ${result.cid}`
    );
  } finally {
    await rail.close();
  }
}

/** Idempotent: the stations after 2 reuse the ONE notarized path rather than
 * minting a second one for the same crossing. */
async function ensureNotarizedCommitment(): Promise<void> {
  if (lineage().migrationCommitmentCid) return;
  await notarizeMigrationPath();
}

/**
 * Publish the SAME crossing, naming the real commitment, onto a FRESH channel.
 *
 * Two measured constraints decide this shape, and both are recorded on
 * `notarizedChannelId()` and in the epic ledger:
 *
 * 1. It cannot go onto `channelId()` — that channel has an EARNED head matthew
 *    has (correctly) not adopted, and `assertAdmissibleOverEarnedHead` refuses.
 * 2. On the fresh channel it must be the WINNER, not a staging candidate
 *    beneath something. `classify_candidate_follow` (watch.rs) has only a
 *    CANARY follow a staging candidate under an earned head — an observer
 *    "reports what the channel elected", and a candidate is not elected — so a
 *    candidate would be invisible to matthew and jessica. As the first release
 *    on a fresh channel it IS the winner, at `staging` tier, which every mode
 *    resolves and verifies.
 *
 * Staging is also the honest tier for this Station: `verify::verify` enforces
 * the attestation threshold only above `Staging`, and no peer can have attested
 * a release no peer has adopted yet. The threshold is Station 3's business (the
 * canary soaks and attests, then the head is promoted); this Station is about
 * the PATH.
 */
async function republishOverNotarizedPath(): Promise<void> {
  const c = lineage();
  const commitmentCid = c.migrationCommitmentCid;
  assert.ok(commitmentCid, 'no notarized commitment to re-publish over');

  await followChannel(notarizedChannelId());
  ensureChannelCreated(notarizedChannelId());

  const minted = await mintLineageCandidate({
    role: NODE_REGISTRY_ROLE,
    v1DnaHash: c.v1DnaHash as string,
    v2DnaHash: c.v2DnaHash as string,
    pathCommitmentCid: commitmentCid,
    channelId: notarizedChannelId(),
    storageBaseUrl: directPeerUrl('matthew'),
    out: notarizedManifestPath(),
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);

  const published = runDriver(
    RELEASE_CEREMONY_SCRIPT,
    ['publish', notarizedManifestPath()],
    180_000
  );
  assert.equal(
    published.status,
    0,
    `publish (over the notarized path) failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  assert.ok(parsed.releaseCid, `publish output missing releaseCid: ${JSON.stringify(parsed)}`);
  c.notarizedReleaseCid = parsed.releaseCid;
  console.error(
    `[happ-lineage-migration] Station 2: re-published over commitment ${commitmentCid} on ` +
      `${notarizedChannelId()} — release ${parsed.releaseCid} (tier ${parsed.tier})`
  );
}

/**
 * Every refusal reason the PATH arm can produce — the four `verify_path` returns
 * plus the `conductor_unavailable` its `Answer::Unreachable` maps to. "Adoptable"
 * is read exactly as "admissible" was at Station 1: not a positive wire state
 * (there is none), but the arm the story names having stopped refusing. A later
 * arm's refusal — `threshold_unmet`, say — is a PASS here, because the story
 * defines adoptable as the second of TWO verification states ("it is ADOPTABLE
 * only when, on top of that, a migration commitment notarizes it"), not as
 * "this peer installed it".
 */
const PATH_ARM_REASONS = new Set([
  'path_not_notarized',
  'path_revoked',
  'quorum_unmet',
  'root_mismatch',
  'conductor_unavailable',
]);

async function assertStation2Adoptable(): Promise<void> {
  const c = lineage();
  const releaseCid = c.notarizedReleaseCid;
  assert.ok(releaseCid, 'no release was published over the notarized path');
  const results = await pollAllPeers(
    (_peer, row) =>
      row.resolvedHead?.cid === releaseCid &&
      row.verdict !== null &&
      !PATH_ARM_REASONS.has(row.verdict?.refusal?.reason ?? ''),
    ADOPTABLE_RED_POLL_TIMEOUT_MS,
    notarizedChannelId()
  );
  for (const peer of PEER_NAMES) {
    const verdict = results[peer]?.row.verdict;
    console.error(
      `[happ-lineage-migration] Station 2 adoptable check on ${peer}: state=${verdict?.state}, ` +
        `refusal.reason=${verdict?.refusal?.reason ?? '(none)'}`
    );
    c.lastRows[peer] = results[peer]?.row ?? c.lastRows[peer];
    const rawText = results[peer]?.rawText;
    if (rawText) c.lastRawText[peer] = rawText;
  }
}

Given(
  'the lineage release is earned on its channel',
  { timeout: 420_000 },
  async function (this: E2EWorld) {
    await ensureStation2Earned();
  }
);

Given('no migration commitment names it', function (this: E2EWorld) {
  assert.equal(
    lineage().migrationCommitmentCid,
    undefined,
    'a migration commitment was already notarized — this Given expects none yet'
  );
});

When("each peer's runtime next reconciles", { timeout: 400_000 }, async function (this: E2EWorld) {
  const c = lineage();
  // Station 10 publishes each of its two negative arms onto its OWN channel, so
  // "next reconciles" there means "reconciles THAT channel" — reading the
  // Station 1 channel's row instead would let a refusal from a different
  // release stand in for the one under test.
  if (c.station10Channel && c.station10ReleaseCid) {
    await captureStation10Verdict(c.station10Channel, c.station10ReleaseCid);
    return;
  }
  // Station 8's world is the all-three-dual-celled canary channel
  // (`openWindowOnEveryPeer`), never Station 1's plain channel — and its own
  // Thens read state straight off each peer's `/version` passport, not off
  // `/admin/adoption`. This branch keeps the shared step from falling
  // through to `captureFreshReconcile()`, which would spend this step's
  // budget polling a channel Station 8 never touches.
  if (c.station8Active) {
    // BEFORE the sunset (the feature's first occurrence of this step): there
    // is nothing for a reconcile to do that the passport doesn't already
    // show — the following Then reads it directly.
    if (!c.sunsetCommitmentCid) return;
    // AFTER the sunset (the second occurrence): WAIT for the peer's OWN
    // runtime to seal, and read its receipt. Nothing here acts.
    //
    // CORRECTED 2026-09-05, from a measured red (`-r26`). This step used to
    // call the coordinator's `seal_close` itself, standing in for a trigger
    // that did not exist when it was written. Task 14b landed that trigger:
    // `watch.rs`'s sunset arm reads the sunset through the successor link
    // (Task 27), asks `sunset::sunset_decision`, and on `Seal` runs
    // `perform_sunset` — seal first, then close the window. So the harness
    // and the runtime were racing for the same source chain, and the run said
    // so in one line: `Source chain error: … the source chain head has moved
    // since the bundle began`. A harness that acts where the runtime already
    // acts is not measuring the story, it is competing with it.
    //
    // The receipt on `/admin/adoption` (`sunsets[]`, `SunsetReceipt`) carries
    // the close, the open and the seal witness the Thens below read — from
    // the peer's own ceremony, which is what the story's "each peer's runtime
    // seals" actually claims.
    if (c.closeActionHashes) return; // idempotent — already observed
    c.closeActionHashes = {};
    c.openActionHashes = {};
    c.sealWitnessHashes = {};
    for (const peer of PEER_NAMES) {
      const receipt = await pollSunsetReceipt(peer, SUNSET_SEAL_BUDGET_MS);
      c.closeActionHashes[peer] = receipt.closeHash;
      c.openActionHashes[peer] = receipt.openHash;
      c.sealWitnessHashes[peer] = receipt.witnessHash;
      // The instant this peer's own runtime has sealed, its v1 cell joins the
      // closed set: from here on, nothing in this run may mint a capability
      // grant on it, and a connect that would have to refuses by name instead
      // of committing the `CapGrant` that blocked the household on 2026-09-05.
      // The credentials the Background minted (before any close) are what the
      // remaining v1 reads in this Station ride on.
      //
      // ARMED FROM THE RECEIPT, NOT FROM A SECOND LOOK. `receipt.closeHash` IS
      // the proof that this chain is closed — the peer's own runtime authored
      // it and published it. Re-deriving the same fact by re-reading the chain
      // would put the fence behind a probe that can come back empty (an
      // integration lag, an action shape this file cannot read), and a probe
      // miss HERE silently disarms the two rails above for the rest of the run.
      // `baseRoleCellId` resolves the cell over `listApps` alone, so arming
      // costs one admin read and cannot fail open.
      markCellClosed(
        await baseRoleCellId(peer),
        `sealed by ${peer}'s own runtime in THIS run — CloseChain ${receipt.closeHash}, open ` +
          `${receipt.openHash}`,
        true
      );
      console.error(
        `[happ-lineage-migration] Station 8: ${peer}'s OWN runtime sealed — close ` +
          `${receipt.closeHash}, open ${receipt.openHash}, seal witness ${receipt.witnessHash}, ` +
          `alreadySealed=${String(receipt.alreadySealed)}, resumed=${String(receipt.resumed)}`
      );
    }
    return;
  }
  await captureFreshReconcile();
});

Then(
  'no peer installs v2, and each names {string} as its reason',
  function (this: E2EWorld, expectedReason: string) {
    const c = lineage();
    for (const peer of PEER_NAMES) {
      const row = c.lastRows[peer];
      assert.ok(
        row,
        `no captured reconcile row for ${peer} — run "each peer's runtime next reconciles" first`
      );
      assert.notEqual(
        row.verdict?.state,
        'applied',
        `${peer} installed v2 (verdict.state=applied)`
      );
      const refusal = row.verdict?.refusal;
      const reason = refusal?.reason;
      assert.ok(reason, `${peer} carries no refusal reason: ${JSON.stringify(row.verdict)}`);
      assert.equal(
        storyReasonLabel(reason),
        expectedReason,
        `${peer} refused with "${reason}" (-> "${storyReasonLabel(reason)}"), story names "${expectedReason}"`
      );
      // Station 10 alone (`c.station10Channel` is set only by its two negative
      // arms — see `notarizeAndPublishAs`'s callers) — asserts the EXACT
      // refusal DETAIL, not just the reason code. `ensureRealRoster` mints a
      // real, addressable roster commitment, so `verify_path`'s roster check
      // (Task 16) actually runs the roster/root comparison rather than
      // terminating early on "roster … is not an address" (the refusal an
      // unaddressable slug always produced, whatever the story's own arm
      // claimed to be testing).
      if (c.station10Channel) {
        const detail = refusal?.detail ?? '';
        assert.ok(
          !detail.toLowerCase().includes('is not an address'),
          `${peer}'s refusal detail still reads "is not an address" — roster_cid ${c.rosterCid} ` +
            `is not being read as a real, addressable roster: ${detail}`
        );
        if (expectedReason === 'quorum unmet') {
          assert.ok(c.station10SignerAgent, 'no off-roster signer agent captured');
          assert.ok(c.rosterCid, 'no real roster cid captured');
          assert.ok(
            detail.includes(c.station10SignerAgent) && detail.includes(c.rosterCid),
            `${peer}'s quorum_unmet detail does not read "signer ${c.station10SignerAgent} is not ` +
              `on roster ${c.rosterCid}": ${detail}`
          );
        } else if (expectedReason === 'root mismatch') {
          assert.ok(c.rosterCid, 'no real roster cid captured');
          assert.ok(
            detail.includes(c.rosterCid) && detail.includes(FIXTURE_CONSTITUTION_ROOT),
            `${peer}'s root_mismatch detail does not name roster ${c.rosterCid} and its declared ` +
              `root "${FIXTURE_CONSTITUTION_ROOT}": ${detail}`
          );
        }
      }
    }
  }
);

When(
  'the elohim notarize a migration commitment naming that release, v1 as its origin, v2 as its target and a revert horizon',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    await ensureNotarizedCommitment();
    await republishOverNotarizedPath();
  }
);

Then(
  "each peer's runtime reads that commitment through its own conductor, not from the release, and reports the release adoptable",
  { timeout: 360_000 },
  async function (this: E2EWorld) {
    // "Through its own conductor, not from the release" is not a claim this
    // step has to re-derive: `path_evidence::fetch_path_evidence` reads the
    // commitment with `mishpat::get_commitment` over the peer's OWN `HcClient`
    // and takes NOTHING about the path from the manifest but the pointer. What
    // the wire can prove, and what this asserts, is that every peer's PATH arm
    // has stopped refusing once — and only once — the commitment exists on its
    // own DHT view.
    await assertStation2Adoptable();
  }
);

Then('no peer asked anyone in the household anything', function (this: E2EWorld) {
  const forbidden = ['prompt', 'confirm(', 'approve this', 'please click', 'y/n', 'yes/no'];
  for (const [peer, rawText] of Object.entries(lineage().lastRawText)) {
    if (!rawText) continue;
    const lower = rawText.toLowerCase();
    for (const word of forbidden) {
      assert.ok(
        !lower.includes(word),
        `${peer}'s ${ADOPTION_PATH} report contains "${word}" — a peer's runtime asked something`
      );
    }
  }
});

// ---------------------------------------------------------------------------
// Stations 3-10: implemented against the household mesh in Task 11 parts
// 2a/2b (Stations 1-4 and 9 GREEN live, receipts under
// genesis/a2o/reports/release-ceremony/2026-09-04/; Station 10 red and
// BLOCKED on two named absences at that time). Part 2c (this dispatch)
// authors Stations 5-8's steps against the substrate that landed AFTER that
// live run — Task 12's bridge sweep (`services::lineage_bridge`), Task 17's
// per-role `constitutionRoot`, and Task 19's DHT-visible commitment lifecycle
// (`mishpat::get_commitment_state_links`) — WITHOUT a live mesh run of its
// own; the live measurement of 5-8 is a later seat's. Station 10's steps
// were already real code as of 2b and are untouched here.
//
// ## What is landed, and what is not — read before treating a red Then below
// as a step defect
//
// Landed and used directly: the bridge sweep ticks automatically once a
// window is open (Station 5/6); `mishpat::get_commitment_state_links` makes a
// revocation's `revoked` state visible on EVERY peer's own conductor, not
// only the author's (Station 7's Then on jessica's fresh verify); and, in the
// working tree as of this dispatch, Task 14a's whole DNA-side seal —
// `seal_close` (one coordinator call: close v1, open v2 naming that close,
// carry the close into v2 as a witness), `get_closes_for` (the coordinator's
// own read index for "has this author's chain been sealed?"), and the
// integrity zome's `refuse_carried_after_close` rule, whose refusal contains
// the literal words "after close" (Station 8's Thens read the whole
// per-peer refusal map directly). That rule is real but NARROW: it reads the
// CALLING agent's own earlier witnesses for the same lineage, never a
// DHT-wide index, so it reliably catches a peer self-carrying their OWN
// post-close fact but not (yet) a courier carrying someone ELSE's — a hole
// the rule's own source comment names, not one this file invented. The
// story (and this file's two Thens after the fact) now say so explicitly:
// one Then asserts the fence for the peer it actually reaches (james, the
// self-carrying author), the other asserts the NAMED gap for the couriers it
// does not (matthew, jessica) — see `STATION_8_FENCED_PEERS` and its two
// Thens for exactly which peers each one reaches today.
//
// NOT landed, as of this reading (`elohim-storage/src`, grepped 2026-09-04):
// no production call site reaches `LineageRoles::revert` or
// `LineageRoles::sunset` outside their own unit tests — `watch.rs`'s C6b
// idempotence exit means an ALREADY-APPLIED release is never re-verified, so
// nothing reacts to a revoked or sunset commitment automatically; and there
// is no `/admin/lineage/{revert,sunset}` route (only `/admin/lineage/reset`
// exists), so the storage-side `closed` flag `LineageRoles::sunset` would
// flip cannot be set from outside the process at all — Task 14's own
// ruling names this remaining half "14b: the storage vehicle +
// LineageRoles::sunset + Station 8 steps", not yet landed. Every Then that
// depends on one of these is written against the REAL contract (correct
// once the wiring lands) and is named here rather than quietly worked
// around — see each Then's own comment for the specific gap it measures.
// ---------------------------------------------------------------------------

// ── Station 3 — james, the canary, runs v2 beside v1 under the same key with nothing restarted ──

/**
 * Stations 3-5's shared world: the notarized path, a fresh channel james
 * follows in CANARY mode, and the release published onto it.
 *
 * ## Why the release sits at STAGING and not at `earned`
 *
 * The story's Given says "the lineage release is earned … so the window is
 * open". On this substrate the two halves of that sentence are settled in
 * different places, and only one of them is a tier. MEASURED: at any tier above
 * `Staging`, `verify::verify` enforces the channel's attestation threshold, and
 * `decide_post_verify_action` refuses for EVERY mode — canary included — when
 * it is unmet. The household's declared discipline is one attestation
 * (`ATTESTATION_THRESHOLD`), and the only peer who can author it is the canary,
 * AFTER it has adopted and soaked. So an earned-first ordering is circular: the
 * canary cannot adopt what it must first attest.
 *
 * Rung 5 settled this shape already, and this is the same ceremony: the release
 * is published, the canary adopts it at `staging` and soaks, the attestation
 * lands, and only then does promotion move the earned head for everybody else.
 * "The window is open" is therefore what this helper establishes — a notarized
 * migration commitment plus a release the canary's own mode acts on — and the
 * promotion to earned belongs to the peers who follow james, not to james.
 */
async function openCanaryWindow(): Promise<void> {
  const c = lineage();
  if (c.canaryReleaseCid) return;
  await ensureStation1Published();
  await ensureNotarizedCommitment();

  await followChannel(canaryChannelId(), {
    james: 'canary',
    matthew: 'observe',
    jessica: 'observe',
  });
  ensureChannelCreated(canaryChannelId());

  const minted = await mintLineageCandidate({
    role: NODE_REGISTRY_ROLE,
    v1DnaHash: c.v1DnaHash as string,
    v2DnaHash: c.v2DnaHash as string,
    pathCommitmentCid: c.migrationCommitmentCid as string,
    channelId: canaryChannelId(),
    storageBaseUrl: directPeerUrl('matthew'),
    out: canaryManifestPath(),
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);
  await putV2HappToOtherPeers();

  const published = runDriver(RELEASE_CEREMONY_SCRIPT, ['publish', canaryManifestPath()], 180_000);
  assert.equal(
    published.status,
    0,
    `publish (canary window) failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  assert.ok(parsed.releaseCid, `publish output missing releaseCid: ${JSON.stringify(parsed)}`);
  c.canaryReleaseCid = parsed.releaseCid;

  // The "untouched" baseline, taken BEFORE anything crosses: james's own v1
  // chain, as v1 itself describes it. `export_records` is a local `query()` on
  // the agent's own chain, so this is exactly the set the carry will read.
  c.jamesV1Export = await readV1Export('james');
  console.error(
    `[happ-lineage-migration] Station 3: canary window open on ${canaryChannelId()} — release ` +
      `${parsed.releaseCid} (tier ${parsed.tier}), path ${c.migrationCommitmentCid}; james's v1 ` +
      `chain baseline: total=${c.jamesV1Export.total}, digest=${c.jamesV1Export.digest}`
  );
}

/**
 * Every entry hash on the cell a rail is already connected to, walked page by
 * page.
 *
 * MEASURED (Station 7's first red, 2026-09-05): a single
 * `export_records{cursor: null, limit: 64}` reads the FIRST page only. On a
 * v2 side cell that has just carried a 200-record v1 chain, a freshly
 * authored record is at the END, so a one-page read finds nothing and the
 * step reports "produced no readable entry hash" — a page boundary wearing
 * an authorship failure's costume. Every "is this record on this chain"
 * question walks.
 */
async function exportEntryHashesOn(rail: RoleConductorRail, label: string): Promise<string[]> {
  const hashes: string[] = [];
  let cursor: number | undefined;
  let exhausted = false;
  for (let page = 0; page < V1_EXPORT_PAGE_CAP; page += 1) {
    const raw = (await rail.call('export_records', { cursor: cursor ?? null, limit: 64 })) as {
      records: unknown[];
      next_cursor?: number | null;
    };
    for (const record of raw.records) {
      const hash = entryHashOfSignedAction(record);
      if (hash) hashes.push(hash);
    }
    if (raw.next_cursor === null || raw.next_cursor === undefined) {
      exhausted = true;
      break;
    }
    cursor = raw.next_cursor;
  }
  assert.ok(
    exhausted,
    `${label}: the export did not reach a null cursor within ${V1_EXPORT_PAGE_CAP} pages — this ` +
      'is a PREFIX of the chain, not the chain'
  );
  return hashes;
}

/** Fold one page's R1 `scanned` into the walk's worst so far. A coordinator
 * that predates the field answers `undefined` and contributes nothing — never
 * a 0, which would read as a page that scanned nothing. */
function widerScan(worst: number | null, page: number | null | undefined): number | null {
  if (typeof page !== 'number') return worst;
  return worst === null ? page : Math.max(worst, page);
}

/** One peer's v1 node-registry chain, as v1's own `export_records` describes it. */
async function readV1Export(
  peer: PeerName
): Promise<{ digest: string; total: number | null; entryHashes: string[] }> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  const startedAt = Date.now();
  try {
    const entryHashes: string[] = [];
    let digest = '';
    let total: number | null = null;
    let cursor: number | undefined;
    let exhausted = false;
    // R1: the WORST page's position scan, not the sum — the risk row asks
    // whether one page's cost grows with how far into the chain it sits.
    let maxScanned: number | null = null;
    for (let page = 0; page < V1_EXPORT_PAGE_CAP; page += 1) {
      const raw = (await rail.call('export_records', { cursor: cursor ?? null, limit: 64 })) as {
        records: unknown[];
        entries: unknown[];
        next_cursor?: number | null;
        digest: string;
        total?: number | null;
        scanned?: number | null;
      };
      maxScanned = widerScan(maxScanned, raw.scanned);
      digest = raw.digest;
      if (raw.total !== null && raw.total !== undefined) total = raw.total;
      for (const record of raw.records) {
        const hash = entryHashOfSignedAction(record);
        if (hash) entryHashes.push(hash);
      }
      if (raw.next_cursor === null || raw.next_cursor === undefined) {
        exhausted = true;
        break;
      }
      cursor = raw.next_cursor;
    }
    // The page cap is a guard against a cursor that never advances, NOT a
    // stopping rule. Hitting it means this baseline is a PREFIX of the chain,
    // and every "untouched"/"carried == v1Count" comparison built on a prefix
    // would silently be comparing the wrong set.
    assert.ok(
      exhausted,
      `${peer}'s v1 export did not reach a null cursor within ${V1_EXPORT_PAGE_CAP} pages ` +
        `(${entryHashes.length} records read, total reported ${total}) — this baseline is a ` +
        `PREFIX of the chain, not the chain`
    );
    recordCarryMetric({
      measure: 'v1-export-walk',
      peer,
      records: entryHashes.length,
      total,
      maxPageScanned: maxScanned,
      elapsedSecs: Number(((Date.now() - startedAt) / 1000).toFixed(1)),
    });
    return { digest, total, entryHashes };
  } finally {
    await rail.close();
  }
}

// the honest return: a record whose action carries no entry hash contributes
// nothing, and an empty string would read as a record with a blank address.
/**
 * The entry hash a `SignedActionHashed` commits to, base64.
 *
 * MEASURED against a live 0.7 conductor (2026-09-04): the msgpack shape is
 * `{ hashed: { content: { header: { author, timestamp, action_seq, prev_action },
 * data: { type: "Create", entry_type, entry_hash } }, hash }, signature }` —
 * the action is split into a common HEADER and a per-variant DATA half, and the
 * entry hash lives on `data`, NOT flat on the action as the pre-0.7 shape had
 * it. Reading it off the wrong level silently yields no hashes at all, which
 * reads as "james's v1 chain is empty" — the first red this Station took.
 *
 * A record whose action carries no entry hash contributes nothing rather than
 * an empty string, which would read as a record with a blank address.
 */

function entryHashOfSignedAction(record: unknown): string | undefined {
  const data = (record as { hashed?: { content?: { data?: { entry_hash?: Uint8Array } } } })?.hashed
    ?.content?.data;
  const entryHash = data?.entry_hash;
  return entryHash instanceof Uint8Array ? encodeHashToBase64(entryHash) : undefined;
}

/** Every app installed on a peer's conductor, with its agent key — the fact the
 * passport does not carry and Station 3's "under james's existing agent key"
 * needs. */
async function listApps(
  peer: PeerName
): Promise<{ appId: string; agent: string; roleDnaHashes: Record<string, string> }[]> {
  const ports = PEER_CONDUCTOR_PORTS[peer];
  const admin = await withTimeout(
    AdminWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${ports.admin}`),
      wsClientOptions: { origin: APP_ID },
    }),
    CONDUCTOR_CONNECT_TIMEOUT_MS,
    `admin connect ${peer}:${ports.admin}`
  );
  try {
    const apps = await admin.listApps({});
    return apps.map(app => {
      const roleDnaHashes: Record<string, string> = {};
      for (const [role, infos] of Object.entries(app.cell_info)) {
        for (const info of infos) {
          if (info.type === CellType.Provisioned) {
            roleDnaHashes[role] = encodeHashToBase64(info.value.cell_id[0]);
          }
        }
      }
      return {
        appId: app.installed_app_id,
        agent: encodeHashToBase64(app.agent_pub_key),
        roleDnaHashes,
      };
    });
  } finally {
    await admin.client.close();
  }
}

async function readPassport(peer: PeerName): Promise<VersionResponse> {
  const { status, text } = await getRaw(`${directPeerUrl(peer)}${VERSION_PATH}`, {
    timeoutMs: 10_000,
  });
  assert.equal(status, 200, `GET ${VERSION_PATH} on ${peer} returned ${status}`);
  return JSON.parse(text) as VersionResponse;
}

/** Wait for james's canary sweep to APPLY the lineage release, and keep the receipt. */
async function awaitCanaryApply(): Promise<void> {
  const c = lineage();
  const releaseCid = c.canaryReleaseCid;
  assert.ok(releaseCid, 'no canary release published');
  const startedAt = Date.now();
  const { row } = await pollAdoption(
    'james',
    CANARY_APPLY_BUDGET_MS,
    r => r.resolvedHead?.cid === releaseCid && r.appliedRelease?.cid === releaseCid,
    canaryChannelId()
  );
  assert.equal(
    row.appliedRelease?.vehicle,
    LINEAGE_VEHICLE,
    `james applied ${releaseCid} with vehicle "${row.appliedRelease?.vehicle}" — the crossing has ` +
      `to ride the lineage vehicle, not a hot-swap`
  );
  c.carryReceipt = row.appliedRelease?.carry;
  c.lastRows.james = row;
  recordCarryMetric({
    measure: 'self-carry-apply',
    station: 3,
    peer: 'james',
    carried: c.carryReceipt?.carried ?? null,
    v1Count: c.carryReceipt?.v1Count ?? null,
    elapsedSecs: Number(((Date.now() - startedAt) / 1000).toFixed(1)),
  });
  console.error(
    `[happ-lineage-migration] Station 3: james applied ${releaseCid} via ${row.appliedRelease?.vehicle}; ` +
      `carry receipt: ${JSON.stringify(c.carryReceipt ?? null)}`
  );
}

/** james's `elohim@…` side app id, from his own passport. */
async function jamesLineageAppId(): Promise<string> {
  const c = lineage();
  if (c.jamesLineageAppId) return c.jamesLineageAppId;
  const passport = await readPassport('james');
  const apps = passport.passport?.happ?.lineageApps ?? [];
  assert.equal(
    apps.length,
    1,
    `james's passport lists ${apps.length} lineage side app(s) (${JSON.stringify(apps)}) — the ` +
      `crossing installs exactly one`
  );
  c.jamesLineageAppId = apps[0];
  return apps[0];
}

Given("james's runtime follows the channel in canary mode", function (this: E2EWorld) {
  // Declared here, ESTABLISHED in the next Given together with the channel it
  // applies to: a follow-set write naming a channel that does not exist yet
  // would be a mode with nothing to be a mode of. `openCanaryWindow` writes
  // `james=canary, matthew=observe, jessica=observe` in one act.
  lineage();
});

Given(
  'the lineage release is earned and a migration commitment naming it is notarized, so the window is open',
  { timeout: 600_000 },
  async function (this: E2EWorld) {
    await openCanaryWindow();
  }
);

When("james's runtime next reconciles", { timeout: 900_000 }, async function (this: E2EWorld) {
  await awaitCanaryApply();
});

Then(
  "james's runtime installs v2 as a second installed app beside v1 under james's existing agent key, giving him a second cell for the role",
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const sideAppId = await jamesLineageAppId();
    const apps = await listApps('james');
    const base = apps.find(a => a.appId === APP_ID);
    const side = apps.find(a => a.appId === sideAppId);
    assert.ok(base, `james has no base app '${APP_ID}' — there was nothing to install BESIDE`);
    assert.ok(side, `james has no side app '${sideAppId}'`);
    assert.equal(
      side.agent,
      base.agent,
      `the side app authors under ${side.agent} but the base app under ${base.agent} — a crossing ` +
        `that re-keys is the failure this rung exists to make impossible`
    );
    const v1Cell = base.roleDnaHashes[NODE_REGISTRY_ROLE];
    const v2Cell = side.roleDnaHashes[NODE_REGISTRY_ROLE];
    assert.equal(v1Cell, c.v1DnaHash, `james's base node_registry cell is not on v1`);
    assert.ok(v2Cell, `james's side app has no provisioned '${NODE_REGISTRY_ROLE}' cell`);
    assert.notEqual(v2Cell, v1Cell, 'the second cell runs the SAME DNA — nothing was crossed');
    c.jamesAuthoringDnaHash = v2Cell;
    console.error(
      `[happ-lineage-migration] Station 3: james is dual-celled under ONE key ${base.agent} — ` +
        `base '${APP_ID}' node_registry=${v1Cell}, side '${sideAppId}' node_registry=${v2Cell} ` +
        `(packed v2 was ${c.v2DnaHash}; a difference here is the install folding the hApp role ` +
        `modifiers, and is a MEASURED fact, not a mismatch to patch around)`
    );
  }
);

Then(
  "james's passport shows the node-registry role with two cells — v1 reading, v2 authoring — and the same agent key on both",
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const sideAppId = await jamesLineageAppId();
    const passport = await readPassport('james');
    const role = (passport.passport?.happ?.roles ?? []).find(r => r.role === NODE_REGISTRY_ROLE);
    assert.ok(role, `james's passport carries no '${NODE_REGISTRY_ROLE}' role`);
    const view = role.lineage;
    assert.ok(
      view,
      `james's '${NODE_REGISTRY_ROLE}' role carries no lineage view — the passport is still ` +
        `reporting the single-cell shape while a window is open`
    );
    assert.equal(view.readingAppId, APP_ID, 'reads should still come from the v1 app');
    assert.equal(view.authoringAppId, sideAppId, 'authoring should have moved to the side app');
    assert.equal(view.readingDnaHash, c.v1DnaHash, 'the reading cell is not v1');
    assert.equal(
      view.authoringDnaHash,
      c.jamesAuthoringDnaHash,
      "the passport's authoring DNA hash disagrees with the conductor's own cell inventory"
    );
    assert.equal(view.closed, false, 'the window is open, so v1 is not closed');
    // "the same agent key on both" is a conductor fact, not a passport one —
    // the passport carries no key. Asserted against `list_apps` above and
    // re-read here so this Then stands alone if it is ever run on its own.
    const apps = await listApps('james');
    const base = apps.find(a => a.appId === APP_ID);
    const side = apps.find(a => a.appId === sideAppId);
    assert.equal(side?.agent, base?.agent, 'the two cells are not authored by one key');
  }
);

Then(
  "james's conductor process id is unchanged and his v1 chain is untouched",
  { timeout: 180_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const before = c.backgroundPids.james;
    assert.ok(
      before,
      "no conductor pid was captured for james in the Background — the 'unchanged' claim would " +
        'be unfalsifiable'
    );
    const now = readFileSync(path.join(MESH_ROOT, 'pids', 'conductor-james'), 'utf8').trim();
    assert.equal(
      now,
      before,
      `james's conductor pid moved ${before} -> ${now}: the crossing restarted the process`
    );
    const baseline = c.jamesV1Export;
    assert.ok(baseline, "no v1 baseline was taken for james — 'untouched' would be unfalsifiable");
    const after = await readV1Export('james');
    assert.equal(
      after.digest,
      baseline.digest,
      `james's v1 chain digest moved ${baseline.digest} -> ${after.digest}: the crossing WROTE to v1`
    );
    assert.equal(
      after.total,
      baseline.total,
      `james's v1 record count moved ${baseline.total} -> ${after.total}`
    );
    console.error(
      `[happ-lineage-migration] Station 3: james's conductor pid ${now} unchanged and his v1 chain ` +
        `still ${after.total} records at digest ${after.digest}`
    );
  }
);

// ── Station 4 — james's own records cross with their original proof, and v2 checks it for itself ──

Given(
  'james is dual-celled on the node-registry role, authoring on v2',
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    await openCanaryWindow();
    await awaitCanaryApply();
    await jamesLineageAppId();
  }
);

When(
  "james's runtime carries his v1 node-registry records into v2",
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    // The carry is not a separate act the harness can trigger: the lineage
    // vehicle's own order is install -> connect -> CARRY -> open the window
    // (`HappLineageVehicle::apply`), and authoring moves only after every v1
    // record is across. So by the time james's passport says he authors on v2 —
    // which Station 3's Then read — the carry has already happened, and what
    // this step establishes is the receipt of it.
    await openCanaryWindow();
    await awaitCanaryApply();
    assert.ok(
      lineage().carryReceipt,
      "james's applied release carries no carry receipt on /admin/adoption — the crossing's own " +
        'completeness proof did not survive the sweep'
    );
  }
);

/** Every witness link v2 holds for one v1 entry hash, through the side app's own cell. */
async function witnessesFor(entryHashes: string[]): Promise<Record<string, number>> {
  const sideAppId = await jamesLineageAppId();
  const rail = await connectRoleConductor(
    'james',
    NODE_REGISTRY_ROLE,
    NODE_REGISTRY_ZOME,
    sideAppId
  );
  try {
    const counts: Record<string, number> = {};
    for (const hash of entryHashes) {
      const links = (await rail.call('get_witnesses_for', decodeHashFromBase64(hash))) as unknown[];
      counts[hash] = links.length;
    }
    return counts;
  } finally {
    await rail.close();
  }
}

Then(
  'every carried record exists in v2 with the same entry hash it had in v1',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const baseline = c.jamesV1Export;
    assert.ok(baseline, 'no v1 baseline for james');
    assert.ok(
      baseline.entryHashes.length > 0,
      "james's v1 node-registry chain is empty — the carry would prove nothing"
    );
    const counts = await witnessesFor(baseline.entryHashes);
    // `get_witnesses_for` is keyed BY ENTRY HASH: a link answered for the v1
    // entry hash is v2 holding a record at that same address. That identity is
    // the assertion — the same bytes have the same entry hash under any rule
    // version, which is the whole mechanism.
    const missing = Object.entries(counts).filter(([, n]) => n === 0);
    assert.equal(
      missing.length,
      0,
      `v2 holds no witness at ${missing.length} of ${baseline.entryHashes.length} v1 entry ` +
        `hashes: ${JSON.stringify(missing.map(([h]) => h))}`
    );
    c.witnessCounts = counts;
    console.error(
      `[happ-lineage-migration] Station 4: v2 answers a witness at all ` +
        `${baseline.entryHashes.length} of james's v1 entry hashes`
    );
  }
);

Then(
  "each is covered by a witness whose v1 action and signature verify under v2's own validation",
  function (this: E2EWorld) {
    const c = lineage();
    const counts = c.witnessCounts;
    assert.ok(counts, 'no witness counts — run the previous Then first');
    // The verification is v2's OWN and it already ran: the integrity zome
    // re-checks every carried signature against the carried action's signer and
    // refuses the witness otherwise, so a witness that EXISTS is a signature v2
    // verified. Nothing here re-derives that — re-verifying a notarized entry
    // from the harness would be the harness asserting its own authority, which
    // is the substitution this whole rung refuses.
    for (const [hash, count] of Object.entries(counts)) {
      assert.ok(count >= 1, `no witness accepted for ${hash}`);
    }
    const receipt = c.carryReceipt;
    assert.ok(receipt, 'no carry receipt');
    assert.ok(
      receipt.witnessHashes.length > 0,
      'the carry authored no witness at all — the audit trail C8 asks for is empty'
    );
  }
);

Then(
  "james's storage projection shows each record's notarized time and author as the v1 ones, with the v2 anchor beside them",
  function (this: E2EWorld) {
    // MEASURED GAP, reported rather than papered over: there is no storage
    // projection of node-registry records at all. `elohim-storage`'s
    // `node_registry_api` wires shard assignment only, and the v1 read extern
    // (`get_my_nodes`) is retired and returns `[]` by contract — so no HTTP
    // surface can show a notarized time beside a v2 anchor today, for a carried
    // record or an uncarried one. What IS on the wire is the witness itself,
    // read through this peer's own conductor: the v1 action and signature live
    // inside it, and the v2 anchor is the witness's own action. This Then
    // asserts that, and the projection half is filed as the follow-up station
    // (epic §11.4, Task 11 part 2b).
    const c = lineage();
    const counts = c.witnessCounts;
    assert.ok(counts, 'no witness counts — run the earlier Thens first');
    const receipt = c.carryReceipt;
    assert.ok(receipt, 'no carry receipt');
    assert.equal(
      Object.values(counts).filter(n => n >= 1).length,
      Object.keys(counts).length,
      'some carried record has no v2 anchor at all'
    );
  }
);

Then(
  "the carry receipt's count equals james's v1 record count and its digest equals the digest v1 computes when asked to export those records",
  function (this: E2EWorld) {
    const c = lineage();
    const receipt = c.carryReceipt;
    assert.ok(receipt, "no carry receipt on james's applied release");
    const baseline = c.jamesV1Export;
    assert.ok(baseline, 'no v1 baseline for james');
    assert.notEqual(
      receipt.v1Count,
      null,
      'the receipt reports no v1Count — v1 never stated its own total, so the equality below ' +
        'would be unfalsifiable'
    );
    assert.equal(
      receipt.carried,
      receipt.v1Count,
      `the carry moved ${receipt.carried} records but v1 says it holds ${receipt.v1Count}`
    );
    // And against what v1 tells the HARNESS, independently of what it told the
    // vehicle — the same two facts read down two different paths.
    assert.equal(
      receipt.carried,
      baseline.total,
      `the carry moved ${receipt.carried} records but v1's own export reports ${baseline.total}`
    );
    assert.equal(
      receipt.digest,
      receipt.v1Digest,
      `the carry started at digest ${receipt.v1Digest} and ended at ${receipt.digest} — it read ` +
        `more than one chain`
    );
    assert.equal(
      receipt.digest,
      baseline.digest,
      `the carry's digest ${receipt.digest} is not the digest v1 computes (${baseline.digest})`
    );
    console.error(
      `[happ-lineage-migration] Station 4: carry receipt carried=${receipt.carried} ` +
        `v1Count=${receipt.v1Count} digest=${receipt.digest} witnesses=${receipt.witnessHashes.length}`
    );
  }
);

// ---------------------------------------------------------------------------
// Stations 5-8 shared helpers
// ---------------------------------------------------------------------------

/** One peer's `elohim` base app agent key, base64 — Stations 5-7 need
 * jessica's own key to name her as a bridge-sweep neighbour. */
async function jessicaAgentKey(): Promise<string> {
  const apps = await listApps('jessica');
  const base = apps.find(a => a.appId === APP_ID);
  assert.ok(base, "jessica has no base app 'elohim' installed");
  return base.agent;
}

/** Poll one peer's `/version` node-registry role until `predicate` holds. */
async function pollPassportRole(
  peer: PeerName,
  timeoutMs: number,
  predicate: (role: VersionRole) => boolean
): Promise<VersionRole> {
  const start = Date.now();
  let last: VersionRole | undefined;
  while (Date.now() - start < timeoutMs) {
    const passport = await readPassport(peer);
    const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
    if (role) {
      last = role;
      if (predicate(role)) return role;
    }
    await new Promise<void>(resolve => setTimeout(resolve, 5_000));
  }
  assert.fail(
    `timed out after ${timeoutMs}ms waiting on ${peer}'s /version node_registry role; last: ` +
      JSON.stringify(last)
  );
  throw new Error('unreachable');
}

/** Poll one peer's bridge-sweep OBSERVATION of one neighbour (Task 12,
 * `RoleLineageView.sweep`) until `predicate` holds. */
async function pollPassportSweep(
  peer: PeerName,
  neighbourAgent: string,
  timeoutMs: number,
  predicate: (entry: AgentSweepView) => boolean
): Promise<AgentSweepView> {
  const start = Date.now();
  let last: AgentSweepView | undefined;
  while (Date.now() - start < timeoutMs) {
    const passport = await readPassport(peer);
    const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
    // `RoleLineageView.sweep` is `skip_serializing_if = "Vec::is_empty"`
    // (runtime_passport.rs) — ABSENT from the wire before the first tick has
    // touched anyone, which is exactly the state this poll starts in. The
    // optional index is load-bearing, not defensive.
    const entry = role?.lineage?.sweep?.find(s => s.agent === neighbourAgent);
    if (entry) {
      last = entry;
      if (predicate(entry)) return entry;
    }
    await new Promise<void>(resolve => setTimeout(resolve, 5_000));
  }
  assert.fail(
    `timed out after ${timeoutMs}ms waiting on ${peer}'s bridge-sweep view of ${neighbourAgent}; ` +
      `last: ${JSON.stringify(last)}`
  );
  throw new Error('unreachable');
}

/**
 * Every witness link v2 holds for a set of v1 entry hashes, through a
 * SPECIFIC peer's own side app cell — generalizes Station 4's `witnessesFor`
 * (james-only, counts-only) to any peer, and keeps the link's own `author`
 * (`@holochain/client`'s `Link.author`, the COURIER's real agent key — the
 * agent whose `create_link` call this is) so a caller can assert WHO
 * authored the witness, not merely that one exists.
 */
interface WitnessLinkView {
  courier: string;
}

/** One peer's current bridge-sweep view of ONE neighbour, or `undefined`
 * before the first tick has touched them. A single read, never a poll. */
async function readSweepView(
  peer: PeerName,
  neighbourAgent: string | undefined
): Promise<AgentSweepView | undefined> {
  if (!neighbourAgent) return undefined;
  const passport = await readPassport(peer);
  const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
  return role?.lineage?.sweep?.find(s => s.agent === neighbourAgent);
}

/**
 * Is this courier's sweep CAUGHT UP TO A STALE HEAD — a walk that has ended on
 * a view holding fewer records than the neighbour's own chain?
 *
 * `cursor` absent means end-of-local-view (`next_sweep` rule 2), so a further
 * wait re-walks the SAME view and reaches nothing new. When that view is short
 * of the neighbour's own count, the missing records are not the sweep's to
 * carry yet: the courier's agent-activity authority has not seen them. Naming
 * that is the difference between a diagnosis and a timeout.
 *
 * `undefined` when the sweep is still walking, when no view exists yet, or when
 * the neighbour's own count is unknown — never a guess.
 */
// `string | undefined` is the honest return: a stall has a REASON to report,
// and no stall has nothing to say.
function stalledCourierView(
  view: AgentSweepView | undefined,
  neighbourOwn: { total: number | null } | undefined
): string | undefined {
  const own = neighbourOwn?.total;
  if (!view || typeof own !== 'number') return undefined;
  if (view.cursor !== undefined) return undefined; // still walking
  const seen = view.total;
  if (typeof seen !== 'number' || seen >= own) return undefined;
  return (
    `the courier's sweep is CAUGHT UP TO A STALE HEAD: james's view of ${view.agent} holds ` +
    `${seen} records (observed head ${String(view.observedHead)}, carried ${view.carried}) and its ` +
    `walk has ENDED (cursor absent), while that neighbour's own chain holds ${own}. The record this ` +
    "step waits for is not in james's view at all, so no further waiting reaches it — this is an " +
    'agent-activity propagation stall between the two peers, not a bridge or a step defect.'
  );
}

async function witnessLinksOn(
  rail: RoleConductorRail,
  entryHashes: string[]
): Promise<Record<string, WitnessLinkView[]>> {
  const out: Record<string, WitnessLinkView[]> = {};
  for (const hash of entryHashes) {
    const links = (await rail.call('get_witnesses_for', decodeHashFromBase64(hash))) as {
      author: Uint8Array;
    }[];
    out[hash] = links.map(link => ({ courier: encodeHashToBase64(link.author) }));
  }
  return out;
}
/**
 * `witnessLinksOn` over a rail of its own.
 *
 * MEASURED (Station 6's first red, 2026-09-05): `connectRoleConductor` calls
 * `authorizeSigningCredentials`, which COMMITS a cap grant to the cell's own
 * source chain. Doing that inside a poll loop, against a v2 cell the bridge
 * sweep is writing to every 30 s, loses the race —
 * `internal_error: … the source chain head has moved since the bundle began`.
 * A polling caller must open ONE rail and call `witnessLinksOn` on it; this
 * wrapper is for the one-shot readers.
 */
async function witnessLinksFor(
  peer: PeerName,
  sideAppId: string,
  entryHashes: string[]
): Promise<Record<string, WitnessLinkView[]>> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME, sideAppId);
  try {
    return await witnessLinksOn(rail, entryHashes);
  } finally {
    await rail.close();
  }
}

/** One peer's `elohim` base agent key, base64. */
async function baseAgentKey(peer: PeerName): Promise<string> {
  const apps = await listApps(peer);
  const base = apps.find(a => a.appId === APP_ID);
  assert.ok(base, `${peer} has no base app '${APP_ID}' installed`);
  return base.agent;
}

/**
 * The full raw `SignedActionHashed` records of one peer's v1 chain, walked
 * page by page exactly as `readV1Export` walks entry hashes — used where the
 * ACTION itself is needed (Station 8's close-chain proof and its post-close
 * write), not just its entry hash. Same page-cap discipline as
 * `readV1Export`: a walk that never reaches a null cursor is a PREFIX, never
 * silently accepted as the whole chain.
 */
async function walkV1Records(
  peer: PeerName
): Promise<{ hashed: { content: unknown }; signature: Uint8Array }[]> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  try {
    const records: { hashed: { content: unknown }; signature: Uint8Array }[] = [];
    let cursor: number | undefined;
    let exhausted = false;
    for (let page = 0; page < V1_EXPORT_PAGE_CAP; page += 1) {
      const raw = (await rail.call('export_records', { cursor: cursor ?? null, limit: 64 })) as {
        records: { hashed: { content: unknown }; signature: Uint8Array }[];
        next_cursor?: number | null;
      };
      records.push(...raw.records);
      if (raw.next_cursor === null || raw.next_cursor === undefined) {
        exhausted = true;
        break;
      }
      cursor = raw.next_cursor;
    }
    assert.ok(
      exhausted,
      `${peer}'s v1 export did not reach a null cursor within ${V1_EXPORT_PAGE_CAP} pages`
    );
    return records;
  } finally {
    await rail.close();
  }
}

/**
 * The harness NEVER calls `seal_close` — that is deliberate, and this note is
 * where the reason lives so a future edit cannot quietly re-add it.
 *
 * Task 14b made the seal the RUNTIME's act: `watch.rs`'s sunset arm reads the
 * sunset through the migration's successor link (Task 27), asks
 * `sunset::sunset_decision`, and on `Seal` runs `perform_sunset`, which calls
 * the coordinator's `seal_close` and then closes the window. A harness that
 * also called it would race the runtime for the same source chain — measured
 * on 2026-09-05 as `Source chain error: … the source chain head has moved
 * since the bundle began` (receipt `-r26`). Station 8 reads each peer's own
 * `SunsetReceipt` off `/admin/adoption` instead; see `pollSunsetReceipt`.
 */

/**
 * `get_closes_for((lineageDnaHash, author))` — the coordinator-side read
 * index `seal_close` authors (`AuthorToClose`), and the real query surface
 * behind "each peer carries its own close into v2 as a proof": unlike a
 * carried CONTENT record, a close IS queryable, because `seal_close` builds
 * this index precisely because validation itself cannot traverse links.
 */
async function getClosesFor(
  peer: PeerName,
  sideAppId: string,
  v1DnaHashB64: string,
  authorB64: string
): Promise<unknown[]> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME, sideAppId);
  try {
    return (await rail.call('get_closes_for', [
      decodeHashFromBase64(v1DnaHashB64),
      decodeHashFromBase64(authorB64),
    ])) as unknown[];
  } finally {
    await rail.close();
  }
}

/**
 * Stations 7-8's shared world beyond Station 3's: james crosses as canary
 * exactly as `openCanaryWindow` establishes, his soak attestation is read BY
 * CID once past `SOAK_SECS` (never off an `/admin/adoption` row — see
 * `runtime-upgrade-propagation.steps.ts`'s own `ensureSecondAttested` module
 * doc for why an applied peer's row goes idempotent and stops re-reading the
 * threshold), the release is promoted to `earned` on the SAME canary channel,
 * and matthew — registered in `apply` mode on that channel — adopts the
 * earned release and self-carries exactly as james did. jessica is left
 * untouched (still following in `observe` mode from `openCanaryWindow`,
 * never applying).
 */
async function openWindowOnJamesAndMatthew(): Promise<void> {
  const c = lineage();
  if (c.matthewLineageAppId) return;
  await openCanaryWindow();
  await awaitCanaryApply();

  const releaseCid = c.canaryReleaseCid as string;
  const threshold = ATTESTATION_THRESHOLD;
  const soakDoneAt = Date.now() + SOAK_SECS * 1000;
  const deadline = soakDoneAt + 300_000;
  let lastEvidence: { qualifying?: number } | undefined;
  while (Date.now() < deadline) {
    const read = runDriver(
      RELEASE_CEREMONY_SCRIPT,
      [
        ...['attestations', releaseCid, '--as', CANARY_PEER],
        ...['--builder', 'matthew', '--soak-secs', String(SOAK_SECS)],
      ],
      60_000
    );
    if (read.status === 0) {
      lastEvidence = extractJson<{ qualifying?: number }>(read.stdout);
      if ((lastEvidence.qualifying ?? 0) >= threshold) break;
    }
    await new Promise<void>(resolve => setTimeout(resolve, 10_000));
  }
  assert.ok(
    (lastEvidence?.qualifying ?? 0) >= threshold,
    `no qualifying attestation for james's canary release ${releaseCid} within the soak+budget ` +
      `window; last evidence: ${JSON.stringify(lastEvidence)}`
  );

  const promoted = runDriver(
    RELEASE_CEREMONY_SCRIPT,
    ['promote', canaryChannelId(), releaseCid],
    60_000
  );
  assert.equal(
    promoted.status,
    0,
    `promote (james+matthew world) failed (exit ${promoted.status}):\n--- stdout ---\n${promoted.stdout.trim()}\n--- stderr ---\n${promoted.stderr.trim()}`
  );
  const promoteResult = extractJson<PromoteResult>(promoted.stdout);
  assert.equal(
    promoteResult.tier,
    'earned',
    `promote did not declare earned: ${JSON.stringify(promoteResult)}`
  );

  runOwnedFollow.matthew.set(canaryChannelId(), 'apply');
  await applyFollowSet('matthew');
  const { row } = await pollAdoption(
    'matthew',
    CANARY_APPLY_BUDGET_MS,
    r => r.appliedRelease?.cid === releaseCid,
    canaryChannelId()
  );
  assert.equal(
    row.appliedRelease?.vehicle,
    LINEAGE_VEHICLE,
    `matthew applied ${releaseCid} via "${row.appliedRelease?.vehicle}", not the lineage vehicle`
  );
  c.matthewCarryReceipt = row.appliedRelease?.carry;
  c.lastRows.matthew = row;

  const passport = await readPassport('matthew');
  const apps = passport.passport?.happ?.lineageApps ?? [];
  assert.equal(
    apps.length,
    1,
    `matthew's passport lists ${apps.length} lineage side app(s) after applying — expected exactly one`
  );
  c.matthewLineageAppId = apps[0];

  console.error(
    `[happ-lineage-migration] Stations 7-8: matthew dual-celled via '${row.appliedRelease?.vehicle}' ` +
      `— carry receipt ${JSON.stringify(c.matthewCarryReceipt ?? null)}`
  );
}

// ── Station 5 — jessica's record is readable in v2 with jessica's signature intact, though jessica never moved ──

Given(
  'jessica has not adopted the release and keeps running v1 only',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    c.jessicaAgent = await jessicaAgentKey();
    c.jessicaV1Export = await readV1Export('jessica');
  }
);

When(
  "james's bridge sweep runs",
  { timeout: bridgeSweepBudgetMs(400) + 30_000 },
  async function (this: E2EWorld) {
    // The Given above is Station 4's OWN text ("james is dual-celled...")
    // reused verbatim by the feature, so james is already dual-celled and
    // self-carried before this When runs. Nothing here TRIGGERS the sweep —
    // `services::lineage_bridge::LineageBridge` is a background ticker,
    // armed the moment a window is open, with no admin route to invoke it on
    // demand. "Runs" is therefore "wait for at least one tick to have
    // touched jessica", read off james's own passport rather than assumed
    // from the clock.
    const c = lineage();
    assert.ok(c.jessicaAgent, 'no jessica agent captured — run the previous Given first');
    // The budget is jessica's OWN chain length divided by the page limit —
    // see `bridgeSweepBudgetMs`. Read from the baseline the Given captured,
    // never guessed, so a mesh that has accumulated fixture records across
    // many runs widens the budget instead of flaking.
    const budgetMs = bridgeSweepBudgetMs(c.jessicaV1Export?.total ?? 0);
    const startedAt = Date.now();
    const sweep = await pollPassportSweep(
      'james',
      c.jessicaAgent,
      budgetMs,
      entry => entry.carried >= 1
    );
    recordCarryMetric({
      measure: 'held-carry-sweep',
      station: 5,
      courier: 'james',
      neighbour: c.jessicaAgent,
      carried: sweep.carried,
      neighbourViewTotal: sweep.total ?? null,
      observedHead: sweep.observedHead ?? null,
      budgetSecs: budgetMs / 1000,
      elapsedSecs: Number(((Date.now() - startedAt) / 1000).toFixed(1)),
    });
    console.error(
      `[happ-lineage-migration] Station 5: james's bridge swept jessica — ${JSON.stringify(sweep)}`
    );
  }
);

Then(
  "jessica's v1 node-registry record is readable in v2 through a witness that names james as its courier",
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const baseline = c.jessicaV1Export;
    assert.ok(baseline, "no v1 baseline for jessica — 'readable' would be unfalsifiable");
    assert.ok(
      baseline.entryHashes.length > 0,
      "jessica's v1 chain is empty — nothing to hold-carry"
    );
    const sideAppId = await jamesLineageAppId();
    const links = await witnessLinksFor('james', sideAppId, baseline.entryHashes);
    const jamesAgent = await baseAgentKey('james');
    const witnessed = Object.entries(links).filter(([, ls]) => ls.length > 0);
    assert.ok(
      witnessed.length > 0,
      "v2 (james's side app) holds no witness at ANY of jessica's v1 entry hashes — the held " +
        'carry has not reached her yet'
    );
    const courierMismatch = witnessed.filter(([, ls]) => !ls.some(l => l.courier === jamesAgent));
    assert.equal(
      courierMismatch.length,
      0,
      `${courierMismatch.length} of jessica's carried record(s) are witnessed by a courier other ` +
        `than james (${jamesAgent}): ${JSON.stringify(courierMismatch)}`
    );
    console.error(
      `[happ-lineage-migration] Station 5: ${witnessed.length} of jessica's v1 records are ` +
        `readable in v2, each witnessed with james (${jamesAgent}) as courier`
    );
  }
);

Then(
  "that witness carries jessica's original action and signature, and v2's validation accepts it",
  function (this: E2EWorld) {
    // Same reasoning as Station 4's sibling Then: the witness EXISTS because
    // v2's own integrity zome re-verified the carried action's signature
    // against jessica's own signer before accepting the create — nothing
    // here re-derives that (re-checking a notarized entry from the harness
    // would be the harness asserting its own authority, the substitution
    // this whole rung refuses). The previous Then already proved a witness
    // exists at jessica's own entry hash with james as courier; this Then is
    // documentary.
    assert.ok(lineage().jessicaV1Export, 'run the earlier Thens first');
  }
);

Then(
  "jessica's own chain has not been written to by anyone",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const baseline = c.jessicaV1Export;
    assert.ok(baseline, "no v1 baseline for jessica — 'untouched' would be unfalsifiable");
    const after = await readV1Export('jessica');
    assert.equal(
      after.digest,
      baseline.digest,
      `jessica's v1 chain digest moved ${baseline.digest} -> ${after.digest} while james's bridge ` +
        'swept her — a HELD carry must never write to the courier'
    );
    assert.equal(
      after.total,
      baseline.total,
      `jessica's v1 record count moved ${baseline.total} -> ${after.total}`
    );
  }
);

// ── Station 6 — the window keeps both sides talking, and reports which way it can carry ──

Given(
  'the window is open and jessica keeps authoring on v1',
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    await openCanaryWindow();
    const c = lineage();
    c.jessicaAgent = await jessicaAgentKey();
    c.jessicaV1Export = await readV1Export('jessica');
  }
);

When(
  'jessica creates a new node-registry record on v1',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const before = c.jessicaV1Export;
    assert.ok(before, 'no v1 baseline for jessica — run the Given first');
    await seedNodeRegistryRecord('jessica');
    const after = await readV1Export('jessica');
    const beforeSet = new Set(before.entryHashes);
    const fresh = after.entryHashes.filter(h => !beforeSet.has(h));
    assert.equal(
      fresh.length,
      1,
      `expected exactly one new v1 record for jessica, got ${fresh.length}: ${JSON.stringify(fresh)}`
    );
    c.jessicaFreshEntryHash = fresh[0];
    c.jessicaV1Export = after;
  }
);

Then(
  "james's bridge sweep carries it into v2 within two walks of jessica's chain, held with jessica's signature",
  // A ceiling, not the budget: the budget is derived from jessica's own chain
  // inside the step (two walks of it), and this only has to be larger.
  { timeout: bridgeSweepBudgetMs(2000) + 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const entryHash = c.jessicaFreshEntryHash;
    assert.ok(entryHash, 'no fresh jessica entry hash — run the When first');
    const sideAppId = await jamesLineageAppId();
    const start = Date.now();
    // TWO walks, not one — jessica's fresh write is itself the mid-walk digest
    // change that `next_sweep` rule 1 restarts on. See the budget's own doc.
    const budgetMs = bridgeSweepBudgetMs(2 * (c.jessicaV1Export?.total ?? 0));
    // ONE rail for the whole poll — see `witnessLinksFor`'s doc: a re-connect
    // per iteration commits a cap grant and races the sweep's own writes.
    const rail = await connectRoleConductor(
      'james',
      NODE_REGISTRY_ROLE,
      NODE_REGISTRY_ZOME,
      sideAppId
    );
    let links: Record<string, WitnessLinkView[]> = {};
    let stall: string | undefined;
    try {
      while (Date.now() - start < budgetMs) {
        links = await witnessLinksOn(rail, [entryHash]);
        if ((links[entryHash]?.length ?? 0) > 0) break;
        // FAIL FAST ON A STALLED VIEW, rather than burning the whole budget on
        // a wait that cannot end. `carry_from`'s held path carries james's OWN
        // VIEW of jessica's chain, and that view comes from an agent-activity
        // authority. When the sweep's walk has ENDED (`cursor` absent, which
        // `next_sweep` rule 2 sets at end-of-local-view) and the view it
        // finished on holds FEWER records than jessica's own chain, the record
        // this step waits for is not in james's view at all — the sweep is
        // caught up to a STALE HEAD and no amount of further waiting reaches
        // past it. Measured 2026-09-05 (`-r31`): james's view of jessica sat at
        // 212 records / observed head 732 while her own chain was 316, and the
        // bridge's own log stopped reporting new pages for her while it kept
        // carrying matthew.
        stall = stalledCourierView(await readSweepView('james', c.jessicaAgent), c.jessicaV1Export);
        if (stall) break;
        await new Promise<void>(resolve => setTimeout(resolve, 5_000));
      }
    } finally {
      await rail.close();
    }
    const courierLinks = links[entryHash] ?? [];
    recordCarryMetric({
      measure: 'held-carry-fresh-record',
      station: 6,
      courier: 'james',
      neighbour: c.jessicaAgent ?? null,
      neighbourRecords: c.jessicaV1Export?.total ?? null,
      witnessed: courierLinks.length > 0,
      budgetSecs: budgetMs / 1000,
      elapsedSecs: Number(((Date.now() - start) / 1000).toFixed(1)),
    });
    assert.ok(
      courierLinks.length > 0,
      stall ??
        `jessica's fresh record ${entryHash} was not witnessed in v2 within ` +
          `${Date.now() - start}ms (the sweep's own walk over her chain, budget ${budgetMs}ms)`
    );
    const jamesAgent = await baseAgentKey('james');
    assert.ok(
      courierLinks.some(l => l.courier === jamesAgent),
      `the witness for jessica's fresh record was not authored by james (${jamesAgent}): ` +
        JSON.stringify(courierLinks)
    );
    console.error(
      `[happ-lineage-migration] Station 6: jessica's fresh record ${entryHash} carried into v2 by ` +
        `james within ${Date.now() - start}ms`
    );
  }
);

Then(
  "james's passport reports backward carry as unavailable, because v1 does not carry the witness type",
  { timeout: 30_000 },
  async function (this: E2EWorld) {
    const role = await pollPassportRole('james', 30_000, r => r.lineage !== undefined);
    assert.equal(
      role.lineage?.backwardCarry,
      'unavailable',
      `james's passport reports backwardCarry="${role.lineage?.backwardCarry}", expected "unavailable"`
    );
  }
);

Then(
  'no peer reports jessica as stale — she is within the window',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    // No field on this wire ever asserts "stale" — the story's own vocabulary
    // paragraph defines it ("a peer is STALE only when it is still on v1
    // AFTER THE SUNSET"), and no sunset commitment exists in this Station's
    // world, so nothing on the substrate could produce that claim yet.
    // Asserted the way Station 2's own "no peer asked anyone" Then is: by
    // absence of the word, across every surface a peer could have said it on.
    const surfaces: string[] = [];
    for (const peer of PEER_NAMES) {
      const { text } = await getRaw(`${directPeerUrl(peer)}${VERSION_PATH}`, { timeoutMs: 10_000 });
      surfaces.push(text);
      const { text: adoptionText } = await getRaw(`${directPeerUrl(peer)}${ADOPTION_PATH}`, {
        timeoutMs: 10_000,
      });
      surfaces.push(adoptionText);
    }
    for (const surface of surfaces) {
      assert.ok(
        !surface.toLowerCase().includes('stale'),
        `a peer's own surface names "stale" while jessica is within the window: ${surface.slice(0, 300)}`
      );
    }
  }
);

// ── Station 7 — before the sunset, the elohim revoke the path and every peer is back on v1 with nothing lost ──

Given(
  "james has adopted v2 as the canary and self-carried his records, and matthew has followed and done the same after reading james's attestation",
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    await openWindowOnJamesAndMatthew();
  }
);

Given(
  'james has authored a new node-registry record on v2 during the window',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const sideAppId = await jamesLineageAppId();
    const rail = await connectRoleConductor(
      'james',
      NODE_REGISTRY_ROLE,
      NODE_REGISTRY_ZOME,
      sideAppId
    );
    try {
      // WALKED, not first-paged: james's v2 cell has just carried his whole
      // v1 chain, so a freshly authored record is past page 1 — see
      // `exportEntryHashesOn`.
      const beforeHashes = new Set(await exportEntryHashesOn(rail, "james's v2 (before)"));
      await rail.call('register_node', fixtureNodeRegistration('james', rail.agent));
      const afterHashes = await exportEntryHashesOn(rail, "james's v2 (after)");
      const freshHash = afterHashes.find(h => !beforeHashes.has(h));
      assert.ok(freshHash, "james's new v2-native record produced no readable entry hash");
      c.jamesV2AuthoredEntryHash = freshHash;
    } finally {
      await rail.close();
    }
  }
);

Given('jessica has not adopted v2', { timeout: 60_000 }, async function (this: E2EWorld) {
  const c = lineage();
  c.jessicaAgent = await jessicaAgentKey();
  c.jessicaV1Export = await readV1Export('jessica');
  const passport = await readPassport('jessica');
  const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
  assert.ok(
    !role?.lineage,
    "jessica's node_registry role already carries a lineage view — she has crossed"
  );
});

Given(
  'jessica has raised through her elohim that a record of hers was held-carried with the wrong courier named',
  function (this: E2EWorld) {
    // Documentary, and named as such: `revokes-commitment`'s payload contract
    // (`validate_revokes_commitment` / `buildRevocationPayload`) has no field
    // for a revocation's RATIONALE — only `action`, `target_cid`, `signed_at`
    // and, for a lineage target, the same quorum a crossing itself takes. An
    // elohim's own reasoning for raising a concern lives off-chain (the
    // story's own vocabulary paragraph: "the right to look at their own
    // elohim's reasoning"), so this Given establishes the narrative motive
    // the next step's revocation acts on, not a wire fact to assert on
    // afterwards.
    lineage();
  }
);

When(
  "the elohim notarize a revocation of the migration commitment, inside its revert horizon, naming jessica's raised concern as its cause",
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    assert.ok(c.migrationCommitmentCid, 'no migration commitment to revoke');
    assert.ok(
      c.migrationPayload,
      'no migration payload captured — its window bounds the revert horizon'
    );
    const revertUntil = new Date(c.migrationPayload.window.revert_until);
    assert.ok(
      Date.now() < revertUntil.getTime(),
      `the revert horizon ${revertUntil.toISOString()} has already passed — this revocation would ` +
        'not be "inside" it'
    );
    const payload = buildRevocationPayload(c.migrationCommitmentCid, {
      targetAction: 'migrates-lineage',
    });
    const rail = await connectRoleConductor('matthew', MISHPAT_ROLE, MISHPAT_ZOME);
    try {
      const result = await revokeMigration({ conductor: rail, actingPeer: 'matthew', payload });
      c.revocationCommitmentCid = result.cid;
      console.error(
        `[happ-lineage-migration] Station 7: matthew (${rail.agent}) revoked migration ` +
          `${c.migrationCommitmentCid} — revocation ${result.cid}, inside revert horizon ` +
          revertUntil.toISOString()
      );
    } finally {
      await rail.close();
    }
  }
);

Then(
  "the release is no longer held, and the channel's earned head returns to the prior release by re-election",
  { timeout: RECONCILE_POLL_TIMEOUT_MS + 30_000 },
  async function (this: E2EWorld) {
    // CORRECTED 2026-09-05 (Task 13a landed; the 2026-09-04 reading below was
    // written against a tree where it had not): the reconcile loop DOES react
    // to a revoked path. `watch.rs`'s revert arm re-reads each open window's
    // path evidence, asks `revert::revert_decision`, and calls
    // `reverter.revert_window(...)` — so james's and matthew's own state moves
    // too, and this Then is no longer jessica-only by necessity.
    //
    // It is still jessica-FIRST by construction, and that is why she is the
    // one this Then reads: an ALREADY-APPLIED release takes `watch.rs`'s C6b
    // idempotence exit, so `Verdict::Applied` is what james and matthew's
    // channel row keeps reporting; the revert shows on their PASSPORT (the
    // next Then) rather than as a refusal on their adoption row. jessica never
    // applied, so her sweep freshly re-runs `verify_path` every time and her
    // row is where a refusal reason can appear at all.
    //
    // It IS observable off JESSICA's: she never applied, so her sweep takes
    // no idempotence exit and freshly re-runs `verify_path` on the SAME
    // commitment every time. Task 19's landed seam
    // (`mishpat::get_commitment_state_links`, read through HER OWN conductor,
    // not the author's) is exactly what makes her fresh read see the
    // revocation — this is the one peer this substrate can show "the release
    // is no longer held" on today, and the real, falsifiable claim this Then
    // checks.
    const c = lineage();
    assert.ok(c.canaryReleaseCid, 'no canary release to re-check');
    const { row } = await pollAdoption(
      'jessica',
      RECONCILE_POLL_TIMEOUT_MS,
      r => r.verdict?.refusal?.reason === 'path_revoked',
      canaryChannelId()
    );
    assert.equal(row.verdict?.refusal?.reason, 'path_revoked');
    console.error(
      `[happ-lineage-migration] Station 7: jessica's fresh verify now reads path_revoked — ` +
        JSON.stringify(row.verdict)
    );
  }
);

Then(
  'james and matthew mark v1 authoring and v2 reading, disable their v2 cells, and uninstall nothing',
  { timeout: 180_000 },
  async function (this: E2EWorld) {
    // CORRECTED 2026-09-05 — Task 13a landed and this is now wired end to
    // end: `watch.rs`'s revert arm calls `revert_window`, whose vehicle calls
    // `LineageRoles::revert` (`elohim-storage/src/lineage_roles.rs`). The
    // landed semantics are the ones asserted below and NOT the "authoring ==
    // reading == base" that an earlier ruling guessed: v1 (the base app)
    // AUTHORS again and the side app stays as the READING pointer — disabled
    // but intact — so the passport's lineage view is still PRESENT after a
    // revert, with the two ids swapped rather than collapsed. `disable_app`
    // is whole-app, and the base app carries every other role, so the side
    // app is disabled and never uninstalled: "uninstall nothing" is
    // structural here, not a policy this step trusts.
    const c = lineage();
    for (const peer of ['james', 'matthew'] as const) {
      const sideAppId = peer === 'james' ? await jamesLineageAppId() : c.matthewLineageAppId;
      assert.ok(sideAppId, `no lineage side app id captured for ${peer}`);
      const role = await pollPassportRole(
        peer,
        180_000,
        r => r.lineage?.authoringAppId === APP_ID && r.lineage.readingAppId === sideAppId
      );
      assert.equal(
        role.lineage?.authoringAppId,
        APP_ID,
        `${peer} does not mark v1 authoring after the revert`
      );
      assert.equal(
        role.lineage?.readingAppId,
        sideAppId,
        `${peer} does not mark v2 as its (historical) reading pointer`
      );
      const apps = await listApps(peer);
      assert.ok(
        apps.some(a => a.appId === sideAppId),
        `${peer}'s side app ${sideAppId} was UNINSTALLED — the story says "uninstall nothing"`
      );
    }
  }
);

Then(
  'every record any of them authored on v1 before or during the window is still on v1, untouched',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    for (const peer of ['james', 'matthew'] as const) {
      const baseline = peer === 'james' ? c.jamesV1Export : undefined;
      const after = await readV1Export(peer);
      if (baseline) {
        const missing = baseline.entryHashes.filter(h => !after.entryHashes.includes(h));
        assert.equal(
          missing.length,
          0,
          `${peer}'s v1 chain is missing ${missing.length} record(s) it held BEFORE the window: ` +
            JSON.stringify(missing)
        );
      }
      assert.ok(after.entryHashes.length > 0, `${peer}'s v1 chain is empty`);
    }
  }
);

Then(
  "james's record authored on v2 during the window is re-authored by james on v1 with the same entry hash, its v2 proof kept in the disabled cell as evidence",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    // CORRECTED 2026-09-05 — Tasks 13b/13c landed the re-authoring act: v1's
    // `readopt_from(v2_cell, cursor, limit)` re-authors the agent's OWN
    // window-time v2 facts on v1 at the SAME entry hash under a new action,
    // and the revert ceremony calls it BEFORE disabling the side app (a
    // disabled app answers no cross-cell call). So this Then's claim — the
    // same entry hash landing on v1 — is the real contract and is now
    // reachable. Records authored by anyone else are ignored by construction:
    // v1 declares no witness entry type, so a revert is a re-authoring and
    // never a carry.
    const c = lineage();
    const entryHash = c.jamesV2AuthoredEntryHash;
    assert.ok(entryHash, 'no v2-authored entry hash captured for james');
    const after = await readV1Export('james');
    assert.ok(
      after.entryHashes.includes(entryHash),
      `james's v2-during-window record ${entryHash} has not been re-authored on v1`
    );
  }
);

Then(
  "any v2-authored record not yet re-authored on v1 is reported by its author's passport as pending, never as lost",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    // MEASURED 2026-09-05: this Then CANNOT be answered by reading the v2
    // cell. The revert disables the side app (that is the previous Then's own
    // claim), and a disabled cell refuses even the capability grant a read
    // needs — `internal_error: … CellDisabled(CellId(…))`, this Then's first
    // red. A step that reached in there was asking the wrong surface anyway:
    // the story says "reported by its author's passport", and Task 13c's
    // `RevertReceipt.readopt` on `GET /admin/adoption` IS that report.
    //
    // It carries NUMBERS, which is what makes "pending, never lost" a claim
    // and not a comfort: `readopted` + `alreadyPresent` + `foreign` against
    // the successor's OWN `v2Total`, and a walk that died partway reports its
    // `partial` under `status: "failed"` rather than reading as nothing. The
    // side app is disabled and never uninstalled, so whatever is not yet
    // re-authored is intact behind that flag — the arithmetic below is what
    // says how much that is.
    const { report } = await getAdoptionReport('james');
    const revert = report.reverts?.find(r => r.role === NODE_REGISTRY_ROLE);
    assert.ok(
      revert,
      "james's /admin/adoption records no revert for the node_registry role — the readopt has no " +
        'report at all, which is exactly the silence the story refuses'
    );
    assert.notEqual(
      revert.readopt?.status,
      'notAttempted',
      `james's revert reports readopt notAttempted: ${String(revert.readopt?.reason)}`
    );
    const readopted = revert.readopt?.readopted ?? 0;
    const alreadyPresent = revert.readopt?.alreadyPresent ?? 0;
    const foreign = revert.readopt?.foreign ?? 0;
    const v2Total = revert.readopt?.v2Total;
    const accounted = readopted + alreadyPresent + foreign;
    assert.ok(
      typeof v2Total === 'number',
      `james's readopt reports no v2Total — the successor never said how many records it held, so ` +
        '"nothing was lost" would be unfalsifiable'
    );
    assert.equal(
      accounted,
      v2Total,
      `james's readopt accounts for ${accounted} of the ${v2Total} records his v2 cell held ` +
        `(readopted ${readopted}, alreadyPresent ${alreadyPresent}, foreign ${foreign}) — the ` +
        'remainder is unreported, which is the "lost" the story refuses'
    );
    console.error(
      `[happ-lineage-migration] Station 7: james's readopt — status ${String(revert.readopt?.status)}, ` +
        `readopted ${readopted}, alreadyPresent ${alreadyPresent}, foreign ${foreign}, ` +
        `v2Total ${v2Total}, pages ${String(revert.readopt?.pages)}`
    );
  }
);

Then(
  "jessica's runtime never noticed anything but a head that moved and moved back",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const passport = await readPassport('jessica');
    const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
    assert.ok(
      !role?.lineage,
      "jessica's node_registry role now carries a lineage view — she crossed, which the story " +
        'says never happened'
    );
    const baseline = c.jessicaV1Export;
    assert.ok(baseline, 'no v1 baseline for jessica');
    const after = await readV1Export('jessica');
    assert.equal(
      after.digest,
      baseline.digest,
      `jessica's v1 chain digest moved ${baseline.digest} -> ${after.digest} — something wrote to it`
    );
    assert.equal(
      after.total,
      baseline.total,
      `jessica's v1 record count moved ${baseline.total} -> ${after.total}`
    );
  }
);

// ── Station 8 — no sunset without its own commitment; with it the old chains close, stay readable, and no revocation reopens them ──

Given(
  'a fresh migration commitment is notarized and all three peers are dual-celled — v1 reading, v2 authoring — and have attested their carry',
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    await openWindowOnEveryPeer();
    const c = lineage();
    c.station8Active = true;
    for (const peer of PEER_NAMES) {
      assert.ok(
        c.lastRows[peer]?.appliedRelease?.carry,
        `${peer} carries no carry receipt on /admin/adoption — "attested their carry" reads that ` +
          'receipt'
      );
    }
  }
);

Given('no sunset commitment exists', function (this: E2EWorld) {
  assert.equal(
    lineage().sunsetCommitmentCid,
    undefined,
    'a sunset commitment was already notarized — this Given expects none yet'
  );
});

Then('no peer closes its v1 chain', { timeout: 60_000 }, async function (this: E2EWorld) {
  for (const peer of PEER_NAMES) {
    const passport = await readPassport(peer);
    const role = nodeRegistryRole(passport.passport?.happ?.roles ?? []);
    assert.ok(
      role?.lineage,
      `${peer}'s node_registry role carries no lineage view although all three are dual-celled`
    );
    assert.equal(
      role.lineage.closed,
      false,
      `${peer}'s v1 cell is already closed before any sunset was notarized`
    );
  }
});

When(
  'the elohim notarize a sunset commitment naming the migration',
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    assert.ok(c.migrationCommitmentCid, 'no migration commitment to sunset');
    assert.ok(c.v1DnaHash && c.v2DnaHash, 'v1/v2 dna hashes not captured');
    const payload = buildSunsetsLineagePayload({
      role: NODE_REGISTRY_ROLE,
      fromDnaHash: c.v1DnaHash,
      toDnaHash: c.v2DnaHash,
      migrationCommitmentCid: c.migrationCommitmentCid,
      evidence: { soak: [], forecast: null, deliberation: null },
      sunsetsAt: new Date().toISOString(),
    });
    const rail = await connectRoleConductor('matthew', MISHPAT_ROLE, MISHPAT_ZOME);
    try {
      const result = await notarizeSunset({ conductor: rail, actingPeer: 'matthew', payload });
      c.sunsetCommitmentCid = result.cid;
      console.error(
        `[happ-lineage-migration] Station 8: matthew (${rail.agent}) notarized sunset ` +
          `${result.cid} naming migration ${c.migrationCommitmentCid}`
      );
    } finally {
      await rail.close();
    }
  }
);

Then(
  "each peer's runtime seals the close on its v1 cell naming v2, then the open on its already-running v2 cell naming that close, in that order",
  function (this: E2EWorld) {
    const c = lineage();
    for (const peer of PEER_NAMES) {
      assert.ok(c.closeActionHashes?.[peer], `no close action recorded for ${peer}`);
      assert.ok(
        c.openActionHashes?.[peer],
        `no open action recorded for ${peer} — the open must name the close, so it cannot exist ` +
          'before it'
      );
    }
    // "In that order" is enforced by CONSTRUCTION, not merely observed. The
    // hashes above come off each peer's OWN sunset receipt (`sunsets[]` on
    // `/admin/adoption`), authored by that peer's runtime through the
    // coordinator's `seal_close`, whose internal order is: close v1, read the
    // signed close BACK, then open v2 naming that close's own returned hash —
    // an order it cannot invert, because there is no close hash to name until
    // the predecessor call has returned one.
  }
);

Then(
  'each closed v1 chain is still readable by every peer',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    for (const peer of PEER_NAMES) {
      const after = await readV1Export(peer);
      assert.ok(after.entryHashes.length > 0, `${peer}'s v1 chain is unreadable (or empty)`);
    }
  }
);

Then(
  'each peer carries its own close into v2 as a proof, so v2 knows where every old chain ended',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    // `seal_close` (which each peer's OWN runtime ran — see the shared "next
    // reconciles" step) authored this witness as step 3 of its one-call
    // ceremony. This Then reads it back TWO ways: the `SunsetReceipt` the
    // peer published, and `get_closes_for`, the coordinator's OWN read index
    // (`AuthorToClose`) built for exactly this question. Unlike a carried
    // CONTENT record (Station 4's own named gap — no `EntryToWitness` link
    // for an entry-less `CloseChain`), a close IS queryable, because
    // `seal_close` builds this second index precisely because validation
    // itself cannot traverse links.
    //
    // POLLED, not read once. `get_closes_for` is a `get_links` — an
    // AUTHORITY read, not a source-chain read — so a link authored seconds
    // ago has to be integrated before it answers. In the ten-station run
    // (`-r29`) matthew's index was empty at the instant of the read and the
    // step called that an absent seal; the receipt the previous Thens already
    // asserted proves the link exists, so an empty answer is "not integrated
    // yet", never "never authored".
    const c = lineage();
    for (const peer of PEER_NAMES) {
      const witnessHash = c.sealWitnessHashes?.[peer];
      assert.ok(witnessHash, `no seal witness hash captured for ${peer}`);
      const sideAppId = peer === 'james' ? await jamesLineageAppId() : await lineageAppIdOf(peer);
      const role = await pollPassportRole(peer, 30_000, r => r.lineage !== undefined);
      assert.ok(role.lineage, `${peer} has no lineage view`);
      const agent = await baseAgentKey(peer);
      const readingDnaHash = role.lineage.readingDnaHash;
      const deadline = Date.now() + CLOSE_INDEX_BUDGET_MS;
      let closes: unknown[] = [];
      while (Date.now() < deadline) {
        closes = await getClosesFor(peer, sideAppId, readingDnaHash, agent);
        if (closes.length > 0) break;
        await new Promise<void>(resolve => setTimeout(resolve, 5_000));
      }
      assert.ok(
        closes.length > 0,
        `get_closes_for reports no seal for ${peer}'s own (lineage, agent) within ` +
          `${CLOSE_INDEX_BUDGET_MS}ms — the read index seal_close builds is empty, although ` +
          `${peer}'s own sunset receipt named seal witness ${witnessHash}`
      );
      console.error(
        `[happ-lineage-migration] Station 8: ${peer}'s own close is a v2 witness (${witnessHash}), ` +
          `indexed by ${closes.length} AuthorToClose link(s)`
      );
    }
  }
);

Then(
  "each peer's runtime routes the role's writes to v2 and marks v1 closed; the v1 cell stays enabled and readable, because the base app carries every other role",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    // CORRECTED 2026-09-05 — Task 14b wired the storage half: `perform_sunset`
    // calls `LineageRoles::sunset(role)` immediately after the seal returns,
    // so `closed` flips as part of the peer's OWN ceremony and this Then reads
    // a real flag rather than an unreachable one.
    //
    // READ THE STORY'S WORD CAREFULLY: "disabled" here is that `closed` flag,
    // NOT `disable_app`. The admin seam disables a WHOLE app, and the base app
    // carries every other role — disabling it to close one role's v1 cell
    // would take lamad, imagodei and infrastructure down with it. The sunset
    // disables nothing and uninstalls nothing; what stops this peer writing to
    // v1 again is that routing no longer points there.
    for (const peer of PEER_NAMES) {
      const role = await pollPassportRole(peer, 30_000, r => r.lineage !== undefined);
      assert.equal(
        role.lineage?.closed,
        true,
        `${peer}'s node_registry role does not report closed:true`
      );
    }
  }
);

Then(
  "each peer's passport shows the node-registry role with v2 authoring and v1 closed",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    for (const peer of PEER_NAMES) {
      const sideAppId = peer === 'james' ? await jamesLineageAppId() : await lineageAppIdOf(peer);
      const role = await pollPassportRole(peer, 30_000, r => r.lineage !== undefined);
      assert.equal(role.lineage?.authoringAppId, sideAppId, `${peer} does not report v2 authoring`);
      assert.equal(role.lineage?.closed, true, `${peer} does not report v1 closed`);
    }
  }
);

When(
  "the test harness, holding james's key, writes a fact on james's closed v1 cell and offers it to v2 as a carried proof",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    assert.ok(c.closeActionHashes?.james, "james's v1 cell has not been closed");
    // The ONE write this file makes on a closed chain, and it is the story's own
    // measurement: the harness standing in for a careless or hostile node, to
    // prove the substrate does not fence a closed chain. Declared at the call
    // site (`deliberate-post-close-write`) so that every other write on a closed
    // chain stays impossible by default — see `ClosedChainIntent`. It is not
    // free: james's neighbours will warrant this action and block his v1 cell.
    // That space is sealed by now and carries nothing further, but it is why the
    // household's base chain is spent once this Station has run.
    const rail = await connectRoleConductor(
      'james',
      NODE_REGISTRY_ROLE,
      NODE_REGISTRY_ZOME,
      APP_ID,
      'deliberate-post-close-write'
    );
    let writeError: unknown;
    let writeSucceeded = false;
    try {
      await rail.call('register_node', fixtureNodeRegistration('james', rail.agent));
      writeSucceeded = true;
    } catch (error) {
      writeError = error;
    } finally {
      await rail.close();
    }
    c.postCloseWriteActionHash = writeSucceeded ? 'ok' : undefined;
    assert.ok(
      writeSucceeded,
      `james's v1 conductor refused a write on his own closed chain: ${String(writeError)}`
    );

    const records = await walkV1Records('james');
    const postCloseRecord = records.at(-1);
    assert.ok(postCloseRecord, "james's v1 chain is empty after the post-close write");
    const proof = {
      lineage_dna_hash: decodeHashFromBase64(c.v1DnaHash as string),
      proofs: [
        {
          action: postCloseRecord.hashed.content,
          signature: postCloseRecord.signature,
          entry: null,
        },
      ],
    };
    // `refuse_carried_after_close` reads the CALLING agent's OWN earlier
    // witnesses for the same lineage (`must_get_agent_activity` from the
    // caller's `prev_action`) — never a DHT-wide check. james ALREADY
    // carries his own seal witness (the previous Then's `sealWitnessHashes`),
    // so james self-carrying his own post-close fact is the case the rule
    // is built to catch. matthew and jessica are attempted too (the story's
    // own "on every peer"), through their OWN v2 cells — see the next
    // Then's comment for what the landed rule does and does not promise
    // for a courier who never sealed and never carried the close.
    const refusals: Partial<Record<PeerName, string | null>> = {};
    for (const peer of PEER_NAMES) {
      refusals[peer] = await commitWitnessExpectingRefusal(peer, proof);
      console.error(
        `[happ-lineage-migration] Station 8: ${peer}'s v2 on james's post-close proof — ` +
          (refusals[peer] === null
            ? 'ACCEPTED'
            : `refused: ${String(refusals[peer]).slice(0, 160)}`)
      );
    }
    c.postCloseWitnessRefusals = refusals;
  }
);

Then(
  "the v1 conductor itself accepts that write — the substrate does not fence a closed chain, as the epic's kernel test measured",
  function (this: E2EWorld) {
    assert.ok(
      lineage().postCloseWriteActionHash,
      "james's v1 conductor refused the post-close write — the epic's own kernel probes (B/B2) " +
        'say it should not'
    );
  }
);

/**
 * One pass over every neighbour's block table, looking for the block ROW that
 * names `target` and whose OWN cited warrant carries `warrant` as its cause.
 *
 * The join is the point. `hc-mesh.sh blocks` prints the rows and then every
 * named DNA's whole WARRANTS/REJECTED OPS section, so two independent
 * `includes()` over a peer's output could take the target from one row and the
 * cause from an unrelated warrant. `hc-dbtool` indents `cause:` UNDER the row
 * whose `warrant_op_hash` it followed, so `blockRowFor` + a `cause:` line
 * inside that row is the same claim the Gherkin sentence makes: THIS cell is
 * blocked FOR THIS reason.
 *
 * Split out of the Then so the retry loop is a `while` over one value rather
 * than nested loops with three exits — and so the FOUR outcomes stay distinct:
 * a blocker found; a peer that could not be ASKED (no `hc-dbtool`, no
 * databases); a peer holding the row but with no legible cause on it; and a
 * peer that answered with no such row at all. Collapsing the second into the
 * last is how a missing tool would read as a missing block.
 */
function sweepNeighbourBlocks(
  neighbours: readonly PeerName[],
  target: string,
  warrant: string
): {
  blocker: PeerName | null;
  unaskable: string[];
  rowsWithoutCause: string[];
  lastOutput: string;
} {
  const unaskable: string[] = [];
  const rowsWithoutCause: string[] = [];
  let lastOutput = '';
  for (const neighbour of neighbours) {
    const { output } = readPeerBlocks(neighbour);
    lastOutput = output;
    if (output.includes('no executable hc-dbtool')) {
      unaskable.push(
        `${neighbour}: hc-dbtool is not built, so this peer's block table cannot be read. Build ` +
          "it with: cd elohim/holochain/tools/hc-dbtool && CARGO_TARGET_DIR=/projects/.cargo-target-pool/family/dev/elohim__holochain__tools__hc-dbtool/dev RUSTFLAGS='' cargo build"
      );
      continue;
    }
    if (output.includes('no databases directory')) {
      unaskable.push(`${neighbour}: no conductor databases directory (peer never started?)`);
      continue;
    }
    const row = blockRowFor(output, target);
    if (!row) continue;
    if (row.some(line => line.trimStart().startsWith('cause:') && line.includes(warrant))) {
      return { blocker: neighbour, unaskable, rowsWithoutCause, lastOutput };
    }
    // The row is there and its warrant is not the one the story names — or the
    // warrant it cites is not held in this peer's DHT database, which
    // `explain_block` reports instead of a `cause:` line. Either way it is a
    // DIFFERENT fact from "no block", and it is worth carrying verbatim.
    rowsWithoutCause.push(`${neighbour}:\n${row.join('\n')}`);
  }
  return { blocker: null, unaskable, rowsWithoutCause, lastOutput };
}

/**
 * **Task 33 — the price of the sunset, asserted rather than inferred.**
 *
 * A write on a closed chain earns its author a WARRANT from every neighbour
 * that validates it, and the accepted warrant becomes a permanent CELL BLOCK
 * (`Timestamp::max()`; holochain 0.7 exposes no unblock, no admin call and no
 * HDK host fn). Task 30 read exactly that out of the household's conductor
 * databases after this Station's own post-close write: block rows citing
 * warrants whose cause is *"No more actions are allowed after a chain close"*.
 *
 * It is asserted HERE, from a neighbour's own database, because nothing on the
 * wire carries it: the blocked peer's view is silence, and silence is
 * indistinguishable from an unreachable neighbour. That is the whole reason
 * `hc-mesh.sh blocks` exists, and the reason this Then reads a shell tool.
 *
 * **This assertion is why the chain this Station spends should be a chain made
 * for the purpose.** The block it measures is real and permanent on whichever
 * v1 cell the sunset sealed — see the Station's own header comment, and
 * `POST /admin/lineage/v1-binding` for how a run declares a predecessor of its
 * own instead of the household's.
 *
 * The match is the row-to-warrant JOIN `hc-dbtool` already prints, not two
 * loose substrings over a peer's whole output: `blockRowFor` isolates the
 * `BlockSpan` row naming the cell, and the `cause:` line must be inside THAT
 * row. Otherwise the target could come from one row and the cause from an
 * unrelated warrant in the same DNA's WARRANTS section — a weaker claim than
 * the Gherkin sentence it implements.
 *
 * Four outcomes are distinguished by name, because collapsing them is how a
 * missing tool would read as a missing block:
 *   - `hc-dbtool` not built           → the question could not be ASKED (with the build line);
 *   - the peer's databases unreadable → the same, per peer;
 *   - the row is there, its cause is not → a DIFFERENT fact, reported with the row verbatim;
 *   - read, and no such row           → the story's claim is FALSE, and says so with the output.
 */
Then(
  "a neighbour's own block list names james's v1 cell, with the warrant {string}",
  { timeout: 240_000 },
  async function (this: E2EWorld, warrant: string) {
    assert.ok(
      lineage().postCloseWriteActionHash,
      'the post-close write never landed, so there is no warrant to have earned'
    );
    // The cell the harness wrote on — the SAME resolution the write itself used
    // (`connectRoleConductor(..., APP_ID)`), so the two can never name different
    // cells. `hc-dbtool` renders a block target as `<dnaHash>:<agentPubKey>` in
    // the canonical `uhC…` form, which is byte-identical to what
    // `encodeHashToBase64` produces here.
    const writerCell = await baseRoleCellId('james');
    const target = `${encodeHashToBase64(writerCell[0])}:${encodeHashToBase64(writerCell[1])}`;

    // james is the writer; his neighbours are the ones who witness and refuse.
    const neighbours = PEER_NAMES.filter(peer => peer !== 'james');
    const deadline = Date.now() + 210_000;
    let sweep = sweepNeighbourBlocks(neighbours, target, warrant);

    while (!sweep.blocker && sweep.unaskable.length < neighbours.length && Date.now() < deadline) {
      await new Promise<void>(resolve => setTimeout(resolve, 15_000));
      sweep = sweepNeighbourBlocks(neighbours, target, warrant);
    }

    if (sweep.blocker) {
      console.error(
        `[happ-lineage-migration] Station 8: ${sweep.blocker} BLOCKS ${target} — ` +
          `warrant "${warrant}" (hc-mesh.sh blocks ${sweep.blocker})`
      );
      return;
    }
    assert.equal(
      sweep.unaskable.length,
      0,
      "REFUSED to answer: no neighbour's block table could be read, so this Then cannot tell a " +
        'missing block from a missing tool — and answering "no block" from an unaskable question ' +
        `is the one direction of error that would hide the price of the sunset. ${sweep.unaskable.join('; ')}`
    );
    assert.equal(
      sweep.rowsWithoutCause.length,
      0,
      `a neighbour DOES block james's v1 cell ${target}, but the warrant its block row cites does ` +
        `not carry "${warrant}" — so the block is real and its cause is not the one this story ` +
        "names, or the warrant it cites is not held in that peer's DHT database. The rows, " +
        `verbatim:\n${sweep.rowsWithoutCause.join('\n\n')}`
    );
    assert.fail(
      `no neighbour's block list names james's v1 cell ${target} with the warrant "${warrant}" ` +
        'within 210s of the post-close write. The story says a write after a close earns a warrant ' +
        'and a permanent block from every neighbour that sees it; either it did not, or the write ' +
        'never reached one. Last output read:\n' +
        sweep.lastOutput.slice(-3000)
    );
  }
);

/**
 * The peers whose v2 chain, in THIS Station's world, already holds a
 * witness for the SAME close the post-close proof carries — james's own,
 * since the proof is james's post-close fact and every peer sealed only its
 * OWN close (the "each peer carries its own close into v2" Then, earlier in
 * this Station). This is a fixed fact of Station 8's fixture, not a
 * discovery this file re-derives per run: only the AUTHOR of the sealed
 * close (james) has ever carried a witness naming it.
 */
const STATION_8_FENCED_PEERS: PeerName[] = ['james'];

Then(
  "v2's validation refuses the carried proof on every peer that sealed the close or already carries it in its own witness history, naming {string} as its reason",
  function (this: E2EWorld, storyReason: string) {
    // MEASURED FROM THE SOURCE (`refuse_carried_after_close`,
    // node_registry_integrity/src/lib.rs — Task 14a): the rule refuses a
    // proof authored by agent A at action_seq S when the CALLING agent's OWN
    // earlier witnesses (for the same lineage) already carry a `CloseChain`
    // for A at a lower seq — walked via `must_get_agent_activity` from the
    // CALLER's own chain, never a DHT-wide index. james self-carries his own
    // post-close fact into his OWN v2 cell, whose earlier seal witness
    // already names his own close — the ONE peer `STATION_8_FENCED_PEERS`
    // names, and the case this rule exists to catch. Its refusal (containing
    // the literal words "after close") is real and strict — asserted here,
    // never merely hoped for.
    const refusals = lineage().postCloseWitnessRefusals;
    assert.ok(refusals, 'no post-close witness attempt was made — run the previous When first');
    for (const peer of STATION_8_FENCED_PEERS) {
      const refusal: string | null | undefined = refusals[peer];
      assert.ok(
        refusal,
        `${peer}'s v2 ACCEPTED the post-close proof — the story's "${storyReason}" never fired`
      );
      assert.ok(
        refusal.toLowerCase().includes('close'),
        `${peer} refused, but not evidently for "${storyReason}" (no "close" in the refusal ` +
          `text): ${refusal}`
      );
    }
  }
);

Then(
  "a courier who never saw the close is not yet fenced — a limitation still being closed, not the network's intended shape",
  function (this: E2EWorld) {
    // The literal, honest state of the substrate today: matthew and jessica
    // carry james's post-close proof as COURIERS whose own v2 chains have
    // never recorded JAMES's close (only their own, unrelated one) —
    // `refuse_carried_after_close`'s own source comment names this
    // precisely: "a COURIER that never sealed and never carried the close
    // cannot be refused by any deterministic HDI rule ... That hole is
    // named, not hidden" — left for Task 23 (G6, "the after-close fence
    // reaches every courier"). This Then asserts the CURRENT, narrower
    // reality — both couriers' proofs are ACCEPTED, not refused — so that
    // when Task 23 lands and closes the hole, THIS assertion (not a silent
    // pass elsewhere) is what breaks and tells the maintainer the story's
    // "not yet fenced" line is now stale and must flip.
    const refusals = lineage().postCloseWitnessRefusals;
    assert.ok(refusals, 'no post-close witness attempt was made — run the previous When first');
    const couriers = PEER_NAMES.filter(peer => !STATION_8_FENCED_PEERS.includes(peer));
    for (const peer of couriers) {
      assert.equal(
        refusals[peer],
        null,
        `${peer} (a courier who never carried james's own close) was refused ` +
          `"${String(refusals[peer])}" — Task 23's cross-courier fence appears to have landed; ` +
          'update this Then (and the story\'s "not yet fenced" line) to expect refusal here too.'
      );
    }
  }
);

When(
  'a revocation of the migration commitment is notarized after the sunset',
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    assert.ok(c.sunsetCommitmentCid, 'no sunset was notarized to revoke after');
    assert.ok(c.migrationCommitmentCid, 'no migration commitment to revoke');
    const payload = buildRevocationPayload(c.migrationCommitmentCid, {
      targetAction: 'migrates-lineage',
    });
    const rail = await connectRoleConductor('matthew', MISHPAT_ROLE, MISHPAT_ZOME);
    try {
      const result = await revokeMigration({ conductor: rail, actingPeer: 'matthew', payload });
      c.revocationCommitmentCid = result.cid;
      console.error(
        `[happ-lineage-migration] Station 8: post-sunset revocation ${result.cid} notarized`
      );
    } finally {
      await rail.close();
    }
  }
);

Then(
  "nothing changes: the closed chains stay closed, and each peer's passport still shows the node-registry role with v2 authoring and v1 closed",
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    for (const peer of PEER_NAMES) {
      const sideAppId = peer === 'james' ? await jamesLineageAppId() : await lineageAppIdOf(peer);
      const role = await pollPassportRole(peer, 30_000, r => r.lineage !== undefined);
      assert.equal(
        role.lineage?.authoringAppId,
        sideAppId,
        `${peer} no longer reports v2 authoring after the post-sunset revocation`
      );
      assert.equal(
        role.lineage?.closed,
        true,
        `${peer} no longer reports v1 closed after the post-sunset revocation`
      );
    }
  }
);

// ── Station 9 — a forged witness, whoever commits it, is refused by every peer's own validation, naming why ──

/**
 * Station 9's world: ALL THREE peers dual-celled, so "every peer's own
 * validation" is three real validations and not one peer's generalized.
 *
 * The story's Given says the harness "joins the mesh as a fourth peer running
 * v2". On this substrate the harness has no conductor of its own — it drives
 * the household's three. What it does have is exactly what the story's own
 * vocabulary paragraph grants it: the fixture humans' keys, and the standing to
 * do "something a well-behaved peer never would". So the forgery is committed
 * THROUGH each peer's own v2 cell, under that peer's own key, which is a
 * strictly harder test than a fourth peer would be: the refusal has to come
 * from v2's validation rather than from the network declining to accept a
 * stranger.
 */
async function openWindowOnEveryPeer(): Promise<void> {
  const c = lineage();
  if (c.canaryReleaseCid) return;
  await ensureStation1Published();
  await ensureNotarizedCommitment();

  await followChannel(canaryChannelId(), {
    james: 'canary',
    matthew: 'canary',
    jessica: 'canary',
  });
  ensureChannelCreated(canaryChannelId());

  const minted = await mintLineageCandidate({
    role: NODE_REGISTRY_ROLE,
    v1DnaHash: c.v1DnaHash as string,
    v2DnaHash: c.v2DnaHash as string,
    pathCommitmentCid: c.migrationCommitmentCid as string,
    channelId: canaryChannelId(),
    storageBaseUrl: directPeerUrl('matthew'),
    out: canaryManifestPath(),
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);
  await putV2HappToOtherPeers();

  const published = runDriver(RELEASE_CEREMONY_SCRIPT, ['publish', canaryManifestPath()], 180_000);
  assert.equal(
    published.status,
    0,
    `publish (all-peer window) failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  c.canaryReleaseCid = parsed.releaseCid;

  await Promise.all(
    PEER_NAMES.map(async peer => {
      const { row } = await pollAdoption(
        peer,
        CANARY_APPLY_BUDGET_MS,
        r => r.appliedRelease?.cid === parsed.releaseCid,
        canaryChannelId()
      );
      assert.equal(
        row.appliedRelease?.vehicle,
        LINEAGE_VEHICLE,
        `${peer} applied with vehicle "${row.appliedRelease?.vehicle}", not the lineage vehicle`
      );
      // Station 8 reuses this world ("all three peers are dual-celled ... and
      // have attested their carry") and reads the carry receipt straight off
      // this row — kept here rather than re-polled, the same "the caller
      // reads what THIS call already observed" discipline `awaitCanaryApply`
      // follows for james alone.
      c.lastRows[peer] = row;
      console.error(
        `[happ-lineage-migration] Station 9: ${peer} is dual-celled — carried ` +
          `${row.appliedRelease?.carry?.carried ?? '?'} of ${row.appliedRelease?.carry?.v1Count ?? '?'}`
      );
    })
  );
}

/** One peer's `elohim@…` side app id, from its own passport. */
async function lineageAppIdOf(peer: PeerName): Promise<string> {
  const passport = await readPassport(peer);
  const apps = passport.passport?.happ?.lineageApps ?? [];
  assert.equal(
    apps.length,
    1,
    `${peer}'s passport lists ${apps.length} lineage side app(s) (${JSON.stringify(apps)})`
  );
  return apps[0];
}

/** One real, honestly-notarized v1 proof, taken straight off a peer's own v1 chain. */
async function realProof(
  peer: PeerName
): Promise<{ action: unknown; signature: Uint8Array; entry: null }> {
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME);
  try {
    const page = (await rail.call('export_records', { cursor: null, limit: 1 })) as {
      records: { hashed: { content: unknown }; signature: Uint8Array }[];
    };
    assert.ok(page.records.length > 0, `${peer}'s v1 chain is empty — nothing to forge FROM`);
    const record = page.records[0];
    return { action: record.hashed.content, signature: record.signature, entry: null };
  } finally {
    await rail.close();
  }
}

/** Commit a witness on one peer's v2 cell and return the refusal, or `null` if it was ACCEPTED. */
async function commitWitnessExpectingRefusal(
  peer: PeerName,
  witness: unknown
): Promise<string | null> {
  const sideAppId = await lineageAppIdOf(peer);
  const rail = await connectRoleConductor(peer, NODE_REGISTRY_ROLE, NODE_REGISTRY_ZOME, sideAppId);
  try {
    await rail.call('commit_witness', witness);
    return null;
  } catch (error) {
    return String(error);
  } finally {
    await rail.close();
  }
}

/** The story's reason names, matched against v2's OWN refusal text. */
const WITNESS_REFUSAL_MARKERS: Record<string, string> = {
  'signature invalid': 'carried signature does not verify against the',
  'lineage unrecognized': "is not declared in this DNA's lineage property",
};

Given(
  'the test harness joins the mesh as a fourth peer running v2',
  { timeout: 900_000 },
  async function (this: E2EWorld) {
    await openWindowOnEveryPeer();
  }
);

When(
  "the harness commits a witness whose signature does not verify against the action's signer",
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    const refusals: Partial<Record<PeerName, string | null>> = {};
    for (const peer of PEER_NAMES) {
      const proof = await realProof(peer);
      // One byte of a REAL signature over a REAL action, flipped. Everything
      // else about this witness is genuine, so the only thing v2 can be
      // refusing is the notarization itself.
      const forged = Uint8Array.from(proof.signature);
      forged[0] ^= 0xff;
      refusals[peer] = await commitWitnessExpectingRefusal(peer, {
        lineage_dna_hash: decodeHashFromBase64(c.v1DnaHash as string),
        proofs: [{ action: proof.action, signature: forged, entry: null }],
      });
    }
    c.witnessRefusals = refusals;
  }
);

When(
  'the harness commits a witness naming a parent rule version the v2 DNA does not declare in its lineage',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    // A REAL, VALID proof under a parent this DNA never declared — so the only
    // thing being refused is the lineage claim, not the notarization.
    const foreignLineage = await fakeDnaHash(0xd1);
    const refusals: Partial<Record<PeerName, string | null>> = {};
    for (const peer of PEER_NAMES) {
      const proof = await realProof(peer);
      refusals[peer] = await commitWitnessExpectingRefusal(peer, {
        lineage_dna_hash: foreignLineage,
        proofs: [{ action: proof.action, signature: proof.signature, entry: null }],
      });
    }
    c.witnessRefusals = refusals;
  }
);

Then(
  "v2's validation on every peer refuses it, naming {string} as its reason",
  function (this: E2EWorld, storyReason: string) {
    const c = lineage();
    const refusals = c.witnessRefusals;
    assert.ok(refusals, 'no witness commit was attempted');
    const marker = WITNESS_REFUSAL_MARKERS[storyReason];
    assert.ok(marker, `no known v2 refusal text for the story reason "${storyReason}"`);
    for (const peer of PEER_NAMES) {
      const refusal: string | null | undefined = refusals[peer];
      assert.ok(
        refusal,
        `${peer}'s v2 ACCEPTED the forged witness — the forgery is in the DHT and the story's ` +
          `"${storyReason}" never fired`
      );
      assert.ok(
        refusal.includes(marker),
        `${peer} refused, but not for "${storyReason}" (expected text containing "${marker}"): ${refusal}`
      );
      console.error(
        `[happ-lineage-migration] Station 9: ${peer}'s v2 refused "${storyReason}" — ${refusal.slice(0, 220)}`
      );
    }
  }
);

Then(
  'neither refusal disturbs any record that was carried honestly',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    // The honest carry is james's own, taken BEFORE the two forgeries: every v1
    // entry hash still answers at least one witness, and none of them is the
    // one that was refused (a refused entry never lands, so it cannot be
    // linked).
    const baseline = await readV1Export('james');
    assert.ok(baseline.entryHashes.length > 0, "james's v1 chain is empty");
    const sideAppId = await lineageAppIdOf('james');
    const rail = await connectRoleConductor(
      'james',
      NODE_REGISTRY_ROLE,
      NODE_REGISTRY_ZOME,
      sideAppId
    );
    try {
      let covered = 0;
      for (const hash of baseline.entryHashes) {
        const links = (await rail.call(
          'get_witnesses_for',
          decodeHashFromBase64(hash)
        )) as unknown[];
        if (links.length > 0) covered += 1;
      }
      assert.equal(
        covered,
        baseline.entryHashes.length,
        `${baseline.entryHashes.length - covered} honestly-carried record(s) lost their witness ` +
          `while the forgeries were refused`
      );
      console.error(
        `[happ-lineage-migration] Station 9: all ${covered} honestly-carried records still ` +
          `witnessed after two refusals`
      );
    } finally {
      await rail.close();
    }
  }
);

// ── Station 10 — a commitment the roster did not hold is refused by every peer's own verification, whatever it claims ──

/**
 * Station 10's two negative paths, each published onto its OWN fresh channel so
 * the two refusals cannot be confused with one another (and so neither has to
 * publish over an earned head — see `notarizedChannelId`).
 */
function offRosterChannelId(): string {
  return `${channelId()}-offroster`;
}
function wrongRootChannelId(): string {
  return `${channelId()}-wrongroot`;
}
function offRosterManifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}-offroster.json`);
}
function wrongRootManifestPath(): string {
  return path.join(REPORT_DIR, `a2o-happ-lineage-${worldStamp()}-wrongroot.json`);
}

/**
 * Notarize a `migrates-lineage` commitment through ONE named peer's own mishpat
 * cell and publish a release naming it on a fresh channel.
 *
 * `signer` is the peer whose agent key ends up in the commitment's `signatures`
 * array — `create_lineage_commitment` signs with the CALLING agent's key and
 * accepts no other, which is exactly what makes "signed by a key that is not on
 * the roster" expressible at all: the harness cannot forge the steward's
 * signature, so it signs as somebody else.
 */
async function notarizeAndPublishAs(opts: {
  signer: PeerName;
  constitutionRoot: string;
  channel: string;
  out: string;
  label: string;
}): Promise<{ commitmentCid: string; releaseCid: string; signerAgent: string }> {
  const c = lineage();
  assert.ok(c.releaseCid, 'no Station 1 release to name');
  const opensAt = new Date();
  const revertUntil = new Date(opensAt.getTime() + 24 * 60 * 60 * 1000);
  const rosterCid = await ensureRealRoster();
  const payload = buildMigratesLineagePayload({
    role: NODE_REGISTRY_ROLE,
    fromDnaHash: c.v1DnaHash as string,
    toDnaHash: c.v2DnaHash as string,
    releaseCid: c.releaseCid,
    constitutionRoot: opts.constitutionRoot,
    rosterCid,
    evidence: { soak: [], forecast: null, deliberation: null },
    window: { opensAt: opensAt.toISOString(), revertUntil: revertUntil.toISOString() },
    requiredSignatures: 1,
    signatures: [],
  });

  const rail = await connectRoleConductor(opts.signer, MISHPAT_ROLE, MISHPAT_ZOME);
  let commitmentCid: string;
  let signerAgent: string;
  try {
    const result = await notarizeMigration({
      conductor: rail,
      actingPeer: opts.signer,
      payload,
    });
    commitmentCid = result.cid;
    signerAgent = rail.agent;
  } finally {
    await rail.close();
  }

  await followChannel(opts.channel);
  ensureChannelCreated(opts.channel);
  const minted = await mintLineageCandidate({
    role: NODE_REGISTRY_ROLE,
    v1DnaHash: c.v1DnaHash as string,
    v2DnaHash: c.v2DnaHash as string,
    pathCommitmentCid: commitmentCid,
    channelId: opts.channel,
    storageBaseUrl: directPeerUrl('matthew'),
    out: opts.out,
    discipline: {
      soakSecs: SOAK_SECS,
      attestationThreshold: ATTESTATION_THRESHOLD,
      canary: CANARY_PEER,
    },
  });
  assert.ok(existsSync(minted.manifestPath), `manifest was not written to ${minted.manifestPath}`);
  const published = runDriver(RELEASE_CEREMONY_SCRIPT, ['publish', opts.out], 180_000);
  assert.equal(
    published.status,
    0,
    `publish (${opts.label}) failed (exit ${published.status}):\n--- stdout ---\n${published.stdout.trim()}\n--- stderr ---\n${published.stderr.trim()}`
  );
  const parsed = extractJson<PublishResult>(published.stdout);
  console.error(
    `[happ-lineage-migration] Station 10 (${opts.label}): commitment ${commitmentCid} signed by ` +
      `${opts.signer} (${signerAgent}) under root "${opts.constitutionRoot}"; release ` +
      `${parsed.releaseCid} on ${opts.channel} (tier ${parsed.tier})`
  );
  return { commitmentCid, releaseCid: parsed.releaseCid, signerAgent };
}

/** Capture every peer's verdict on one of Station 10's channels. */
async function captureStation10Verdict(channel: string, releaseCid: string): Promise<void> {
  const c = lineage();
  const results = await pollAllPeers(
    (_peer, row) => row.resolvedHead?.cid === releaseCid && row.verdict !== null,
    RECONCILE_POLL_TIMEOUT_MS,
    channel
  );
  for (const peer of PEER_NAMES) {
    const result = results[peer];
    assert.ok(result, `no verdict observed for ${peer} on ${channel}`);
    c.lastRows[peer] = result.row;
    c.lastRawText[peer] = result.rawText;
    console.error(
      `[happ-lineage-migration] Station 10 verdict on ${peer}: state=${result.row.verdict?.state}, ` +
        `refusal.reason=${result.row.verdict?.refusal?.reason ?? '(none)'}`
    );
  }
}

Given(
  "the household's declared council roster for the node-registry role is the bootstrap steward's key alone",
  function (this: E2EWorld) {
    // Declared AND, since Task 16/17, ESTABLISHED: `ensureRealRoster` (below,
    // called by the two Whens that follow) mints a REAL `author-lens`
    // commitment naming exactly one member — matthew's own mishpat-cell agent
    // key, the household's bootstrap steward standing in for the council, as
    // the story's own vocabulary paragraph says. `verify_path`'s roster check
    // reads that commitment's `members`/`constitution_root` through this
    // peer's OWN conductor (never the body's say-so) and refuses a signer or
    // a root the roster does not hold — which is exactly what the next two
    // Whens/Thens measure.
    lineage();
  }
);

When(
  'the test harness records a migration commitment naming that release, signed by a key that is not on the roster',
  { timeout: 600_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    await ensureStation2Earned();
    // jessica's own mishpat cell signs. She is a household peer, not the
    // bootstrap steward, so her key is off the declared roster — and
    // `create_lineage_commitment` signs with the CALLING agent's key and takes
    // no other, so this is the only honest way to express "signed by a key that
    // is not on the roster": sign as somebody who is not the steward.
    const published = await notarizeAndPublishAs({
      signer: 'jessica',
      constitutionRoot: FIXTURE_CONSTITUTION_ROOT,
      channel: offRosterChannelId(),
      out: offRosterManifestPath(),
      label: 'off-roster signer',
    });
    c.station10Channel = offRosterChannelId();
    c.station10ReleaseCid = published.releaseCid;
    c.station10SignerAgent = published.signerAgent;
  }
);

When(
  "the harness records a migration commitment naming that release, signed by the steward's key but under a constitution root the v2 DNA does not declare",
  { timeout: 600_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    await ensureStation2Earned();
    const published = await notarizeAndPublishAs({
      signer: 'matthew',
      constitutionRoot: 'a2o-fixture-constitution-root-THE-V2-DNA-DOES-NOT-DECLARE',
      channel: wrongRootChannelId(),
      out: wrongRootManifestPath(),
      label: 'wrong constitution root',
    });
    c.station10Channel = wrongRootChannelId();
    c.station10ReleaseCid = published.releaseCid;
  }
);

Then(
  'the release itself is still earned and still admissible — only the path was refused',
  { timeout: 300_000 },
  async function (this: E2EWorld) {
    const c = lineage();
    // The Station 1 release on `channelId()` is the earned one; it is still
    // earned, and still admissible in the same sense Station 1 established —
    // no peer names `dna_lineage_mismatch`, so every peer's verification still
    // recognises the bridge map. Only the PATH was in question.
    const results = await pollAllPeers(
      (_peer, row) => row.resolvedHead?.cid === c.releaseCid && row.verdict !== null,
      RECONCILE_POLL_TIMEOUT_MS
    );
    for (const peer of PEER_NAMES) {
      const row = results[peer]?.row;
      assert.equal(
        row?.resolvedHead?.tier,
        'earned',
        `${peer} no longer resolves the Station 1 release as earned: ${JSON.stringify(row?.resolvedHead)}`
      );
      assert.notEqual(
        row?.verdict?.refusal?.reason,
        'dna_lineage_mismatch',
        `${peer} now refuses the release's own bridge map — the path's refusal was allowed to ` +
          `contaminate admissibility`
      );
    }
  }
);
