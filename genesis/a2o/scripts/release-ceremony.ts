/**
 * Release-channel ceremony driver (2026-09-01) — task-release-channel-ceremony-driver.
 *
 * Proves the spec's whole thesis (genesis/docs/superpowers/specs/
 * 2026-09-01-runtime-artifacts-elected-content-design.md §3-§5): "which
 * release is canonical" is the SAME ceremony as content-head election. This
 * script drives it for runtime release CHANNELS — author a channel, publish
 * releases as versions, stage → promote → revert-by-re-election — exactly as
 * `device-ceremony.ts` already drives it for epr-content (manifesto), and
 * exactly as `carried-election-mesh-proof.ts` proves the cross-peer carry.
 *
 * ## Rails composed, never re-derived
 *
 * The admin/app WS connect + cell resolution + zome-call-signing rail below
 * (`conductor()`) is copied in SHAPE from the frozen oracle
 * `carried-election-mesh-proof.ts` (2026-08-31, habit dataplane-convergence):
 * `AdminWebsocket.connect` → `listApps` → walk `cell_info` for the
 * `provisioned` `lamad` role cell → `authorizeSigningCredentials` →
 * `AppWebsocket.connect` with an issued app-auth token → `callZome`. That
 * file is FROZEN (never edited, never imported — it has no exports; it is a
 * standalone `main()`). This script re-implements the identical rail,
 * parameterized over multiple named peers, and drives DIFFERENT zome
 * functions on it (content authoring + the canonical/earned head-declare
 * pair + the election-only resolver) per the atom's hard rail #4.
 *
 * ## Zome functions driven (payload/output shapes read from source, not
 * guessed — elohim/holochain/dna/elohim/zomes/content_store/src/lib.rs)
 *
 *   - `create_content` (~2366)         — channel root authoring
 *   - `update_content` (~2471)         — each `publish` is a new Update
 *     version on the channel's OWN content id (patches `metadata_json` only
 *     — `UpdateContentInput` has no `content` field; the release manifest
 *     rides the `metadata_json` discriminator valve, exactly as spec §5
 *     specifies for the MVP: `kind: "release-manifest"`).
 *   - `declare_canonical_content_head` (~5386) — STAGING cross-root head
 *   - `declare_earned_canonical_head` (~5431)  — EARNED head (three-arm
 *     authority: root author / delegated device / bootstrap steward)
 *   - `resolve_canonical_election` (~5604)     — election-only read (tier +
 *     winner cid, GetStrategy::Local — never a network await, so a peer that
 *     cannot be REACHED at all is honestly distinct from a peer that answers
 *     "no election yet")
 *
 * ## Adopt-before-author (atom scope item 2)
 *
 * `publish` pre-flights `resolve_canonical_election` on the acting peer
 * before authoring. If the channel's current head is already EARNED, the
 * script must not crown its own commit over an authority declaration it has
 * not adopted — but a channel is LONG-LIVED (the story's own vocabulary):
 * the steward publishes on the same channel for as long as the household
 * keeps it, so refusing every publish over an earned head forces a fresh
 * channel per release, which is the seam Station 9 exists to close.
 *
 * The pre-flight therefore has an ADMITTED arm and a refusing arm, and both
 * conditions must hold for admission:
 *
 *   (a) ADOPTED — the peer named by `--adoption-url` reports, on
 *       `GET /admin/adoption`, a row for this channel whose
 *       `appliedRelease.cid` IS the earned head's action hash. "A steward
 *       cannot push what they have not themselves adopted."
 *   (b) LINEAGE — the manifest being published declares
 *       `envelope.lineageParentCid` === that same earned head. "The
 *       candidate names that head as the release it builds on."
 *
 * Both hold → publish authors the version and declares STAGING exactly as
 * on a fresh channel (the earned head stays the head; only the promotion
 * ceremony moves it). Only one holds → a typed, one-sentence refusal naming
 * which: `not_adopted` or `lineage_parent_mismatch`. Neither holds → the
 * original refusal text, with both codes appended.
 *
 * This is the practical subset of the four-arm `services/head_adoption.rs`
 * pre-flight relevant to a single-conductor ceremony driver (LOCAL-DHT arm
 * plus the local controller's own adoption receipt); the full
 * sweep-controller semantics (PEER-HINT / AUTHOR-THEN-ADOPT /
 * CONTEST-THEN-OBEY) belong to `task-release-adoption-controller-observe`,
 * not this driver. `revert <channelId> <manifest.json>` is the one caller
 * that bypasses this pre-flight entirely: it re-elects a NEW version bound
 * to OLD bytes (a revert target can never be an existing version's action
 * hash — a release manifest's `appliesTo.coordinatorWasmHashes` names what
 * it SUPERSEDES, and the adoption controller refuses a peer not running
 * them). Revert is exempt because it is not a staging candidate contending
 * for the head at all — it declares EARNED directly, so the thing the
 * pre-flight guards against (crowning an un-adopted commit over an
 * authority declaration) does not apply; the declaring peer IS the
 * authority moving the earned head.
 *
 * NOTE ON THE ZOME FLOOR: the driver's admission is a PRE-flight, not the
 * authority. `content_store::declare_canonical_content_head` carries its own
 * earned-head guard, so a staging declaration beneath an earned head is
 * admitted only once that zome-side guard also admits it (the DNA half of
 * Station 9). Until it does, an admitted publish still surfaces the zome's
 * "earned head is protected" Guest error — a floor refusing, not this
 * driver's pre-flight.
 *
 * ## Usage
 *
 *   cd genesis/a2o && pnpm exec tsx scripts/release-ceremony.ts <verb> ...
 *
 *   channel create <channelId> [--reach <tier>] [--discipline <json|path>]
 *   channel bind <slug> <channelId>
 *   channel unbind <slug>
 *   channel create|bind|unbind ... --transport doorway --doorway <url>   (CI: over the doorway)
 *   publish <manifest.json> [--adoption-url <storage base url>]
 *   publish <manifest.json> --transport doorway --doorway <url>
 *   promote <channelId> <releaseCid> [--delegation <file>]
 *   revert <channelId> <priorReleaseCid | manifest.json> [--delegation <file>]
 *   status <channelId>
 *   attestations <releaseCid> [--builder <peerName|agentKey>]
 *
 * Common flags:
 *   --as <peerName>        act as this configured peer (default: first, "matthew")
 *   --conductors <csv>     name=admin:app,... (default: local household mesh)
 *   --timeout <ms>         per-peer connect timeout (default 5000)
 *   --adoption-url <url>   storage base url whose GET /admin/adoption proves the
 *                          acting peer has ADOPTED the channel's earned head
 *                          (publish only; default: the acting peer's own storage
 *                          URL — see `resolveAdoptionUrl`)
 *
 * Environment:
 *   PEER_CONDUCTOR_PORTS   conductor CSV used when --conductors is absent
 *                          (same convention as version-matrix.ts)
 *   RELEASE_ADOPTION_URL   default for --adoption-url
 *   E2E_STORAGE_<PEER>     per-peer storage base url (the a2o mesh convention);
 *                          consulted for the acting peer before the port
 *                          derivation below
 *
 * `status` ALWAYS emits one JSON object to stdout (rail #5): a
 * `{ channelId, checkedAt, peers: [...] }` row per configured peer, with
 * `reachable: false` (connect/call failure) distinct from `reachable: true,
 * tier: "none"` (conductor answered, no election exists yet) — unreachable
 * is never read as absent.
 */
import { readFileSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import {
  AdminWebsocket,
  AppWebsocket,
  encodeHashToBase64,
  decodeHashFromBase64,
  getSigningCredentials,
  setSigningCredentials,
  type CellId,
  type SigningCredentials,
} from '@holochain/client';

import {
  householdDeviceBinding,
  mintMandatedCredentials,
  missingDeviceBindingMessage,
  retryOnSourceChainHeadMoved,
  type MandateScope,
} from '../src/framework/dataplane/carried-election.js';

import {
  delegationWire,
  type HeadDelegationDocument,
  type HeadDelegationWire,
} from './lib/steward-delegation.js';

const APP_ID = 'elohim';
const ROLE = 'lamad'; // the role name carrying the content_store cell — same as the oracle
const ZOME = 'content_store';
const DEFAULT_TIMEOUT_MS = 5_000;
const VERB_CHANNEL_CREATE = 'channel create';
const VERB_CHANNEL_BIND = 'channel bind';
const VERB_CHANNEL_UNBIND = 'channel unbind';

// Local household mesh port scheme (app/elohim-app/scripts/hc-mesh.sh):
// admin_port(i) = 4444 + 10i, app_port(i) = 4445 + 10i. i=0 matthew, 1 jessica, 2 james.
// Same convention version-matrix.ts uses for its --conductors CSV.
const DEFAULT_CONDUCTORS = 'matthew=4444:4445,jessica=4454:4455,james=4464:4465';

/**
 * Storage HTTP port for peer index i on the local household mesh
 * (app/elohim-app/scripts/hc-mesh.sh: `storage http 8090+i`, the same
 * derivation `scripts/release-attestation-probe.ts`'s PEER_A/B/C defaults
 * carry). Used only as the LAST fallback for `--adoption-url`, after the
 * flag itself, `RELEASE_ADOPTION_URL`, and `E2E_STORAGE_<PEER>`.
 */
const DEFAULT_STORAGE_HTTP_BASE_PORT = 8090;

export const ADOPTION_PATH = '/admin/adoption';

const REACH_LEVELS = [
  'private',
  'self',
  'intimate',
  'trusted',
  'familiar',
  'community',
  'public',
  'commons',
];

const USAGE = `Usage: release-ceremony.ts <verb> ... [options]

Verbs:
  channel create <channelId> [--reach <tier>] [--discipline <json|path>]
  channel bind <slug> <channelId>
                        elect an app slug by its release channel instead of its own head:
                        a merged-metadata update_content ({releaseChannel}), no blob change,
                        declared the slug's head (earned where this peer holds the authority,
                        else staging)
  channel unbind <slug> the same act removing the binding — the slug is its own head again
  channel create|bind|unbind ... --transport doorway --doorway <url>
                        the CI transport for the one-time steward acts: create POSTs the
                        channel root to /db/content/bulk and notarizes it with a reach PATCH;
                        bind PATCHes {reach, metadata.releaseChannel} (idempotent) and declares
                        it staging. X-API-Key from STORAGE_API_KEY_ADMIN. Any other verb
                        refuses --transport doorway (exit 2) — never a silent admin-port fallback
  publish <manifest.json> [--adoption-url <storage base url>]
  publish <manifest.json> --transport doorway --doorway <url>
                        the CI transport: PATCH /db/content/<channelId> (the manifest rides
                        metadata; reach rides along so the storage peer re-notarizes through its
                        conductor) then POST /db/content/<channelId>/canonical-head (staging).
                        X-API-Key from STORAGE_API_KEY_ADMIN. The household default stays admin-WS
  promote <channelId> <releaseCid> [--delegation <file>]
  revert <channelId> <priorReleaseCid | manifest.json> [--delegation <file>]
  status <channelId>
  attestations <releaseCid> [--builder <peerName|agentKey>]

Options:
  --as <peerName>       act as this configured peer (default: first configured, "matthew")
  --conductors <csv>    name=admin:app,... (default: ${DEFAULT_CONDUCTORS})
  --timeout <ms>        per-peer connect timeout in ms (default: ${DEFAULT_TIMEOUT_MS})
  --adoption-url <url>  publish only: storage base url whose GET ${ADOPTION_PATH} proves the
                        acting peer has ADOPTED the channel's earned head
                        (default: RELEASE_ADOPTION_URL, else E2E_STORAGE_<PEER>, else
                        http://127.0.0.1:<${DEFAULT_STORAGE_HTTP_BASE_PORT}+peer index>)

Environment:
  PEER_CONDUCTOR_PORTS  conductor CSV used when --conductors is absent
  RELEASE_ADOPTION_URL  default for --adoption-url
  E2E_STORAGE_<PEER>    per-peer storage base url (a2o mesh convention)`;

export interface PeerConfig {
  name: string;
  admin: number;
  app: number;
}

export type Flags = Record<string, string>;

function parseFlags(argv: string[]): { positionals: string[]; flags: Flags } {
  const positionals: string[] = [];
  const flags: Flags = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const key = a.slice(2);
      const next = argv[i + 1];
      // Real runtime guard: argv[i+1] can be out-of-bounds undefined at runtime even
      // though TS types it as `string` here (no noUncheckedIndexedAccess) — not a
      // type-shaped bug.
      // eslint-disable-next-line sonarjs/different-types-comparison
      if (next !== undefined && !next.startsWith('--')) {
        flags[key] = next;
        i++;
      } else {
        flags[key] = 'true';
      }
    } else {
      positionals.push(a);
    }
  }
  return { positionals, flags };
}

function parseConductors(csv: string): PeerConfig[] {
  return csv
    .split(',')
    .map(s => s.trim())
    .filter(Boolean)
    .map(entry => {
      const [name, ports] = entry.split('=');
      const [adminStr, appStr] = (ports ?? '').split(':');
      const admin = Number(adminStr);
      const app = Number(appStr);
      if (!name || !Number.isInteger(admin) || !Number.isInteger(app)) {
        throw new Error(`conductor entry must be name=admin:app, got: ${entry}`);
      }
      return { name, admin, app };
    });
}

function resolveActingPeer(flags: Flags, peers: PeerConfig[]): PeerConfig {
  const name = flags.as ?? peers[0]?.name;
  const peer = peers.find(p => p.name === name);
  if (!peer) {
    throw new Error(
      `--as ${name}: no such configured peer (have: ${peers.map(p => p.name).join(', ')})`
    );
  }
  return peer;
}

async function withTimeout<T>(p: Promise<T>, ms: number, label: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const t = setTimeout(() => reject(new Error(`timeout after ${ms}ms: ${label}`)), ms);
    p.then(
      v => {
        clearTimeout(t);
        resolve(v);
      },
      e => {
        clearTimeout(t);
        reject(e);
      }
    );
  });
}

/**
 * The composed rail (see module doc): admin connect → resolve the
 * provisioned `lamad` cell → authorize signing credentials → app connect →
 * a bound `call(fn_name, payload)` helper. Shape copied from
 * `carried-election-mesh-proof.ts`'s `conductor()`, parameterized by peer
 * name/ports and wrapped with a connect timeout for multi-peer honesty.
 */
async function conductor(name: string, adminPort: number, appPort: number, timeoutMs: number) {
  const wsOpts: any = { origin: APP_ID };
  const admin = await withTimeout(
    AdminWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${adminPort}`),
      wsClientOptions: wsOpts,
    }),
    timeoutMs,
    `admin connect ${name}:${adminPort}`
  );
  const apps = await admin.listApps({});
  const app = apps.find((a: any) => a.installed_app_id === APP_ID) ?? apps[0];
  if (!app) {
    throw new Error(
      `${name}: no installed app on adminPort=${adminPort} (saw: ${apps.map((a: any) => a.installed_app_id).join(',')})`
    );
  }
  const cells = new Map<string, any>();
  for (const [role, infos] of Object.entries(app.cell_info)) {
    for (const info of infos as any[]) {
      if (info.type === 'provisioned' && info.value?.cell_id) cells.set(role, info.value.cell_id);
    }
  }
  const lamad = cells.get(ROLE);
  if (!lamad) {
    throw new Error(
      `${name}: no '${ROLE}' cell provisioned (roles: ${[...cells.keys()].join(',')})`
    );
  }
  await admin.authorizeSigningCredentials(lamad);
  const token = await admin.issueAppAuthenticationToken({ installed_app_id: app.installed_app_id });
  const appWs = await withTimeout(
    AppWebsocket.connect({
      url: new URL(`ws://127.0.0.1:${appPort}`),
      token: token.token,
      wsClientOptions: wsOpts,
    }),
    timeoutMs,
    `app connect ${name}:${appPort}`
  );
  const call = async (fn_name: string, payload: any) =>
    appWs.callZome({ cell_id: lamad, zome_name: ZOME, fn_name, payload });
  const callMandated = async (fn_name: string, payload: any, scope: MandateScope) => {
    const mandated = await mintMandatedCredentials(admin, lamad, scope);
    return withSigningCredentials(lamad, mandated, () =>
      appWs.callZome({ cell_id: lamad, zome_name: ZOME, fn_name, payload })
    );
  };
  return { name, admin, appWs, call, callMandated, agent: encodeHashToBase64(lamad[1]) };
}

/**
 * Issue one call under `credentials`, then put the cell's own credential back. The client
 * (0.21.0) reads the credential before its first await and signs with that copy later, so
 * restoring as soon as the call is issued cannot change what it signs, and no other call can
 * run in between.
 */
export function withSigningCredentials<T>(
  cell: CellId,
  credentials: SigningCredentials,
  issue: () => Promise<T>
): Promise<T> {
  const own = getSigningCredentials(cell);
  if (!own) throw new Error('this cell has no signing credential of its own to put back');
  setSigningCredentials(cell, credentials);
  try {
    return issue();
  } finally {
    setSigningCredentials(cell, own);
  }
}

/** Run what follows a write, so that any failure still names the version that now exists. */
export async function afterWriting<T>(cid: string, act: () => Promise<T>): Promise<T> {
  try {
    return await act();
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    throw new Error(`${message} [version ${cid} is written: inspect it before writing another]`);
  }
}

/** The two ways of calling the cell that a declaration needs. */
export interface DeclaringConnection {
  call(fn_name: string, payload: any): Promise<any>;
  callMandated(fn_name: string, payload: any, scope: MandateScope): Promise<any>;
}

/**
 * Where `cid` stands in an election answer. A declaration that the zome accepts is not yet a won
 * election: the answer describes the winner, which can be another version.
 */
export function standingOf(
  answer: { winner?: unknown; earned?: unknown; candidate?: unknown },
  cid: string
): 'earned' | 'staging' | null {
  if (answer.winner && toB64(answer.winner) === cid) {
    return answer.earned === true ? 'earned' : 'staging';
  }
  return answer.candidate && toB64(answer.candidate) === cid ? 'staging' : null;
}

/** Refuse to report success for a version the election did not put where it was asked to. */
export function requireStanding(
  verb: string,
  declared: any,
  cid: string,
  tier: 'earned' | 'staging'
): void {
  const standing = standingOf(
    {
      winner: declared?.head_action_hash,
      earned: declared?.canonical_earned,
      candidate: declared?.staging_candidate,
    },
    cid
  );
  if (standing === tier || (tier === 'staging' && standing === 'earned')) return;
  const winner = declared?.head_action_hash ? toB64(declared.head_action_hash) : 'nothing';
  throw new Error(
    `${verb}: ${cid} was declared but is not the ${tier} version — the election stands on ` +
      `${winner}${declared?.canonical_earned ? ' (earned)' : ''}`
  );
}

function requireDeviceBinding(): string {
  const binding = householdDeviceBinding();
  if (!binding) throw new Error(missingDeviceBindingMessage());
  let bytes = 0;
  try {
    bytes = decodeHashFromBase64(binding).length;
  } catch {
    /* reported below, with the value */
  }
  if (bytes !== 39)
    throw new Error(`the household device binding is not an action hash: ${binding}`);
  return binding;
}

/**
 * Declare the earned head. The zome admits this act only under a grant that lists the function
 * and names the exact content root and a notarized device binding, so each declaration mints
 * its own. A device without a binding cannot make one, and is told so before anything is asked.
 */
export async function callDeclareEarned(
  conn: DeclaringConnection,
  payload: { id: string; head_action_hash: string; [key: string]: unknown }
): Promise<any> {
  const operation = 'declare_earned_canonical_head';
  const binding = requireDeviceBinding();
  const lineage = (await conn.call('get_content_lineage', {
    action_hash: decodeHashFromBase64(payload.head_action_hash),
    local: false,
  })) as { root_action_hash: Uint8Array };
  const root = encodeHashToBase64(new Uint8Array(lineage.root_action_hash));
  return retryOnSourceChainHeadMoved(operation, () =>
    conn.callMandated(operation, payload, {
      operation,
      subjects: [{ id: payload.id, root }],
      binding,
    })
  );
}

/** Declare the earned head and require that the election took this version, not another. */
export async function electEarned(
  conn: DeclaringConnection,
  verb: string,
  payload: { id: string; head_action_hash: string; [key: string]: unknown }
): Promise<any> {
  const declared = await callDeclareEarned(conn, payload);
  requireStanding(verb, declared, payload.head_action_hash, 'earned');
  return declared;
}

/** The zome's answer to a peer that is neither the root author, a delegate nor the steward. */
export function isNotEarnedAuthority(error: unknown): boolean {
  return String(error).includes('is restricted to the root author');
}

function toB64(v: unknown): string {
  if (typeof v === 'string') return v;
  if (v instanceof Uint8Array) return encodeHashToBase64(v);
  if (v && typeof v === 'object' && 'data' in (v as any)) {
    try {
      return encodeHashToBase64(new Uint8Array((v as any).data));
    } catch {
      /* fall through */
    }
  }
  return String(v);
}

function microsToIso(ts: unknown): string | null {
  if (ts === null || ts === undefined) return null;
  if (typeof ts === 'number') return new Date(ts / 1000).toISOString();
  if (typeof ts === 'bigint') return new Date(Number(ts) / 1000).toISOString();
  return null;
}

function assertReach(reach: string) {
  if (!REACH_LEVELS.includes(reach)) {
    throw new Error(`--reach ${reach}: not a protocol reach level (${REACH_LEVELS.join(', ')})`);
  }
}

function warnUnlessChannelIdConvention(channelId: string) {
  // spec §3: runtime:<artifact-class>:<network>:<channel-name>. Soft warning
  // only — the script does not know the full artifact-class/network vocab
  // and must not block a legitimate id it can't classify.
  if (!/^runtime:[^:]+:[^:]+:[^:]+$/.test(channelId)) {
    console.error(
      `warning: channelId '${channelId}' does not match the spec §3 convention ` +
        `runtime:<artifact-class>:<network>:<channel-name>`
    );
  }
}

function parseJsonArg(value: string | undefined): Record<string, unknown> {
  if (!value) return {};
  try {
    return JSON.parse(value);
  } catch {
    /* not inline JSON — try as a file path below */
  }
  try {
    return JSON.parse(readFileSync(value, 'utf8'));
  } catch (e) {
    throw new Error(
      `--discipline: not valid inline JSON nor a readable JSON file: ${value} (${e})`
    );
  }
}

/** An accepted delegation names one existing version, so it can never cover one written now. */
function refuseDelegationForNewVersion(verb: string, flags: Flags): void {
  if (!flags.delegation) return;
  throw new Error(
    `${verb}: --delegation covers one version that already exists, and this writes a new one — ` +
      'nothing was written'
  );
}

/** Optional arm-2 authority: a device-ceremony.ts-shaped delegation file, decoded whole
 * (device binding, exercise and acceptance included) into the zome's HeadDelegation. */
function loadDelegation(path: string | undefined): HeadDelegationWire | null {
  if (!path) return null;
  return delegationWire(JSON.parse(readFileSync(path, 'utf8')) as HeadDelegationDocument);
}

/**
 * Where to read the acting peer's OWN adoption receipt from. Resolution
 * order, first hit wins:
 *
 *   1. `--adoption-url <url>`
 *   2. `RELEASE_ADOPTION_URL`
 *   3. `E2E_STORAGE_<PEERNAME>` — the a2o household-mesh convention the
 *      feature's Background already resolves peers from.
 *   4. `http://127.0.0.1:<8090 + the acting peer's index in --conductors>` —
 *      hc-mesh.sh's own port scheme. The conductor CSV is the only peer
 *      identity this script has ever known (`peers` is built from it), so
 *      the derivation stays keyed to the SAME list rather than inventing a
 *      second peer registry.
 */
function resolveAdoptionUrl(flags: Flags, peers: PeerConfig[], actingPeer: PeerConfig): string {
  const explicit = flags['adoption-url'];
  if (explicit && explicit !== 'true') return explicit.replace(/\/$/, '');
  const fromEnv =
    process.env.RELEASE_ADOPTION_URL ?? process.env[`E2E_STORAGE_${actingPeer.name.toUpperCase()}`];
  if (fromEnv) return fromEnv.replace(/\/$/, '');
  const index = Math.max(
    0,
    peers.findIndex(p => p.name === actingPeer.name)
  );
  return `http://127.0.0.1:${DEFAULT_STORAGE_HTTP_BASE_PORT + index}`;
}

/**
 * `channels[].verdict` is a hand-serialized tagged union
 * (`elohim-storage/src/services/release_adoption/state.rs` `impl Serialize
 * for Verdict`) — every state answers `ok: true|undefined` and a `state` tag;
 * only the `ok` state (and, since T4 2026-09-08, `applied`) carries the
 * by-bytes fields this ceremony reads. Typed loosely (not a full discriminated
 * union) because this script only ever reads two fields off it.
 */
export interface AdoptionVerdictLite {
  state?: string;
  releaseCid?: string;
  /** **T4 (2026-09-08).** `state: "ok"` only — this peer's installed
   * coordinator zomes already equal `releaseCid`'s target for every role it
   * touches (`already_runs_target`). An `observe`-mode peer never records
   * `appliedRelease`, so this is the ONLY signal that peer ever adopted a
   * release cut for a fleet it is not itself a member of. */
  runsTarget?: boolean;
  /** `state: "applied"` only — the apply-arm's own by-bytes flag, same
   * underlying fact as `runsTarget` above for a peer whose mode DOES apply. */
  alreadyCurrent?: boolean;
}

export interface AdoptionChannelRowLite {
  channelId: string;
  appliedRelease: { cid: string } | null;
  resolvedHead: { cid: string; tier: string } | null;
  verdict?: AdoptionVerdictLite | null;
}

export interface AdoptionReadResult {
  /** The row's `appliedRelease.cid`, or null when the peer holds no row / has applied nothing. */
  appliedCid: string | null;
  /**
   * **T4 (2026-09-08).** The release cid this peer's runsTarget/alreadyCurrent
   * bit is ABOUT — read alongside `runsTarget` and never trusted alone: a
   * caller MUST check `verdictReleaseCid === <the cid it cares about>` before
   * treating `runsTarget` as true for THAT release. A stale row (last swept
   * against an older head) would otherwise let a peer look adopted for a
   * release it was never checked against.
   */
  verdictReleaseCid: string | null;
  /**
   * True when `verdictReleaseCid`'s bytes are what this peer already runs —
   * "I have adopted" means "I run the target bytes" (D-A). Combines the two
   * wire spellings of the same underlying fact (`verdict.runsTarget` for an
   * `observe`/`canary` peer that never applies, `verdict.alreadyCurrent` for
   * an `apply` peer that already ran a fresh apply as a no-op) so a caller
   * never has to know which mode produced the row.
   */
  runsTarget: boolean;
  /** Non-null when the surface itself could not be read — never conflated with "applied nothing". */
  error: string | null;
}

/**
 * Reads ONE channel's row off a peer's `GET /admin/adoption`. An unreadable
 * surface is reported as an `error`, never as "this peer has adopted
 * nothing" — the same unreachable-≠-absent rail `status` holds for the
 * conductor read.
 */
export async function readAdoptedRelease(
  adoptionUrl: string,
  channelId: string,
  timeoutMs: number
): Promise<AdoptionReadResult> {
  let response: Response;
  try {
    response = await fetch(`${adoptionUrl}${ADOPTION_PATH}`, {
      signal: AbortSignal.timeout(Math.max(timeoutMs, 5_000)),
    });
  } catch (e) {
    return {
      appliedCid: null,
      verdictReleaseCid: null,
      runsTarget: false,
      error: `could not reach ${adoptionUrl}${ADOPTION_PATH}: ${String(e).slice(0, 200)}`,
    };
  }
  if (!response.ok) {
    return {
      appliedCid: null,
      verdictReleaseCid: null,
      runsTarget: false,
      error: `GET ${adoptionUrl}${ADOPTION_PATH} returned ${response.status}`,
    };
  }
  let body: { channels?: AdoptionChannelRowLite[] };
  try {
    body = (await response.json()) as { channels?: AdoptionChannelRowLite[] };
  } catch (e) {
    return {
      appliedCid: null,
      verdictReleaseCid: null,
      runsTarget: false,
      error: `GET ${adoptionUrl}${ADOPTION_PATH} returned unparseable JSON: ${String(e).slice(0, 200)}`,
    };
  }
  const row = (body.channels ?? []).find(r => r.channelId === channelId);
  const verdict = row?.verdict ?? null;
  return {
    appliedCid: row?.appliedRelease?.cid ?? null,
    verdictReleaseCid: verdict?.releaseCid ?? null,
    runsTarget: verdict?.runsTarget === true || verdict?.alreadyCurrent === true,
    error: null,
  };
}

async function resolveElectionOnPeer(peer: PeerConfig, channelId: string, timeoutMs: number) {
  try {
    const conn = await conductor(peer.name, peer.admin, peer.app, timeoutMs);
    try {
      const election: any = await conn.call('resolve_canonical_election', channelId);
      return {
        peer: peer.name,
        reachable: true,
        tier: election ? (election.canonical_earned ? 'earned' : 'staging') : 'none',
        headActionHash: election ? toB64(election.winner_target) : null,
        declaredAt: election ? microsToIso(election.canonical_declared_at) : null,
      };
    } finally {
      try {
        await (conn.appWs.client as unknown as { close(): unknown }).close();
      } catch {
        /* best-effort */
      }
      try {
        await conn.admin.client.close();
      } catch {
        /* best-effort */
      }
    }
  } catch (e) {
    return { peer: peer.name, reachable: false, error: String(e).slice(0, 300) };
  }
}

// =============================================================================
// Verbs
// =============================================================================

/**
 * The channel root (spec §3): ONE record shape for both transports. The admin-WS
 * transport maps it onto the zome's create_content payload; the doorway
 * transport POSTs it to /db/content/bulk (the storage view's camelCase fields).
 */
export function channelRootRecord(
  channelId: string,
  reach: string,
  discipline: Record<string, unknown>,
  createdAt: string
) {
  return {
    id: channelId,
    title: `Release channel: ${channelId}`,
    description: `Runtime release channel (${channelId}) — spec §3 channel root.`,
    contentType: 'concept',
    contentFormat: 'markdown',
    contentBody: `# ${channelId}\n\nRelease channel root. See metadata for reach and adoption discipline.`,
    tags: ['release-channel'],
    reach,
    metadata: { kind: 'release-channel', channelId, reach, discipline, createdAt },
  };
}

async function cmdChannelCreate(
  channelId: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  warnUnlessChannelIdConvention(channelId);
  const reach = flags.reach ?? 'commons';
  assertReach(reach);
  const discipline = parseJsonArg(flags.discipline);

  const actingPeer = resolveActingPeer(flags, peers);
  const conn = await conductor(actingPeer.name, actingPeer.admin, actingPeer.app, timeoutMs);
  console.log(`${actingPeer.name} agent (channel root author): ${conn.agent}`);

  const root = channelRootRecord(channelId, reach, discipline, new Date().toISOString());
  const payload = {
    id: root.id,
    content_type: root.contentType,
    title: root.title,
    description: root.description,
    content: root.contentBody,
    content_format: root.contentFormat,
    tags: root.tags,
    related_node_ids: [],
    reach: root.reach,
    metadata_json: JSON.stringify(root.metadata),
  };

  let created: any;
  try {
    created = await conn.call('create_content', payload);
  } catch (e) {
    throw new Error(
      `channel create '${channelId}' failed on ${actingPeer.name}: ${String(e).slice(0, 400)}`
    );
  }
  const result = {
    verb: VERB_CHANNEL_CREATE,
    channelId,
    actingPeer: actingPeer.name,
    actionHash: toB64(created.action_hash),
    entryHash: toB64(created.entry_hash),
    reach,
    discipline,
  };
  console.log(JSON.stringify(result, null, 2));
  process.exit(0);
}

interface AuthoredVersion {
  conn: Awaited<ReturnType<typeof conductor>>;
  channelId: string;
  releaseCid: string;
  actingPeer: PeerConfig;
}

/**
 * The `publish`-over-an-EARNED-head decision (module doc
 * "Adopt-before-author"). Returns normally when the publish is ADMITTED —
 * the acting peer has ADOPTED the earned head AND the manifest names that
 * head as its lineage parent — and throws the typed refusal otherwise.
 *
 * A channel is long-lived: refusing every publish over an earned head is
 * what forced a fresh channel per release, so this function is the seam
 * Station 9 closes. It refuses on the SAME two facts the story names, and
 * says which one is missing rather than making the steward guess.
 */
export async function assertAdmissibleOverEarnedHead(
  channelId: string,
  earnedCid: string,
  manifest: any,
  flags: Flags,
  peers: PeerConfig[],
  actingPeer: PeerConfig,
  timeoutMs: number
): Promise<void> {
  const adoptionUrl = resolveAdoptionUrl(flags, peers, actingPeer);
  const adoption = await readAdoptedRelease(adoptionUrl, channelId, timeoutMs);
  const appliedMatches = adoption.error === null && adoption.appliedCid === earnedCid;
  // D-A / T4 (2026-09-08): "I have adopted" means "I run the target bytes" —
  // a release cut FOR the fleet binds coordinator roles to the fleet's
  // running coordinators, so THIS peer's own controller can refuse it
  // `coordinator_lineage_mismatch` (or simply never `record_applied`, since
  // `observe` mode has no vehicle) even when it already runs every byte the
  // release would install. `runsTarget` is trusted ONLY when it is reported
  // FOR this exact earned head (`verdictReleaseCid === earnedCid`) — a bit
  // computed for a different, older release says nothing about this one.
  const runsTargetMatches =
    adoption.error === null && adoption.runsTarget && adoption.verdictReleaseCid === earnedCid;
  const adopted = appliedMatches || runsTargetMatches;

  const declaredParent: unknown = manifest?.envelope?.lineageParentCid;
  const lineageOk = typeof declaredParent === 'string' && declaredParent === earnedCid;

  if (adopted && lineageOk) {
    const adoptionBasis = appliedMatches
      ? 'it applied'
      : "it already runs the release's target coordinator bytes (runsTarget)";
    console.error(
      `publish ADMITTED over earned head ${earnedCid} on channel '${channelId}': ` +
        `${actingPeer.name}'s own runtime reports ${adoptionBasis} (${adoptionUrl}${ADOPTION_PATH}) and ` +
        `the manifest declares envelope.lineageParentCid=${earnedCid} — the candidate is declared ` +
        `STAGING beneath the standing earned head, which only the promotion ceremony can move.`
    );
    return;
  }

  // Names BOTH the controller row (appliedRelease — what a vehicle recorded)
  // and runsTarget (what this peer's installed bytes already are) so a
  // reader can tell "never applied anything" apart from "applied nothing but
  // already runs different-but-equivalent bytes for a DIFFERENT release" —
  // the two ways `adopted` above can still be false.
  const notAdoptedDetail = adoption.error
    ? `${actingPeer.name}'s adoption receipt could not be read (${adoption.error})`
    : `${actingPeer.name}'s runtime reports appliedRelease=${adoption.appliedCid ?? 'none'} and ` +
      `runsTarget=${adoption.runsTarget} for verdict releaseCid=${adoption.verdictReleaseCid ?? 'none'} ` +
      `(earned head is ${earnedCid}) on ${adoptionUrl}${ADOPTION_PATH}`;

  if (!adopted && !lineageOk) {
    // Neither condition holds — the original, un-narrowed refusal, with both
    // typed codes appended so an automated caller can classify it.
    throw new Error(
      `publish refused: channel '${channelId}' already has an EARNED head ` +
        `(${earnedCid}). Publishing a fresh staging candidate over ` +
        `an earned head would crown this peer's own commit without adopting the standing ` +
        `authority declaration — promote/revert are the earned-tier verbs; adopt/resolve first ` +
        `if this peer genuinely intends to supersede it. ` +
        `[not_adopted: ${notAdoptedDetail}] ` +
        `[lineage_parent_mismatch: the manifest declares envelope.lineageParentCid=` +
        `${JSON.stringify(declaredParent ?? null)}]`
    );
  }

  if (!adopted) {
    throw new Error(
      `publish refused (not_adopted): channel '${channelId}' has EARNED head ${earnedCid}, and a ` +
        `steward cannot push what they have not themselves adopted — ${notAdoptedDetail}.`
    );
  }

  throw new Error(
    `publish refused (lineage_parent_mismatch): channel '${channelId}' has EARNED head ${earnedCid}, ` +
      `so the candidate must name that head as the release it builds on, but the manifest declares ` +
      `envelope.lineageParentCid=${JSON.stringify(declaredParent ?? null)} — repackage with ` +
      `--lineage-parent ${earnedCid}.`
  );
}

/**
 * Shared "author a version from a release manifest" path: read + duck-type
 * validate the manifest, connect as the acting peer, run the
 * adopt-before-author pre-flight, then call `update_content` with the
 * release manifest riding `metadata_json` (spec §5) — exactly the steps
 * `publish` always ran. `refuseIfEarned` is the ONLY behavioral fork:
 * `publish` (true) refuses locally when the channel already has an EARNED
 * head (see module doc "Adopt-before-author"); `revert` (false) is itself
 * the authority moving that head, so it logs the fact and proceeds instead
 * of refusing.
 */
async function authorVersionFromManifest(
  manifestPath: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number,
  refuseIfEarned: boolean,
  expectedChannel?: string
): Promise<AuthoredVersion> {
  const label = refuseIfEarned ? 'publish' : 'revert';
  const manifestRaw = readFileSync(manifestPath, 'utf8');
  const manifest = JSON.parse(manifestRaw);
  const channelId: string | undefined = manifest.channelId;
  if (!channelId || typeof channelId !== 'string') {
    throw new Error(
      `${label}: manifest at ${manifestPath} has no string 'channelId' field. ` +
        `NOTE: task-release-manifest-schema-packager (T1) had not landed a schema/packager ` +
        `as of this driver's authoring, so this manifest is read duck-typed (channelId + ` +
        `whatever else it carries), not schema-validated — see the atom's Implementation notes.`
    );
  }
  if (expectedChannel !== undefined && channelId !== expectedChannel) {
    throw new Error(
      `${label}: channelId mismatch — command line said '${expectedChannel}' but manifest ` +
        `'${manifestPath}' declares channelId '${channelId}'`
    );
  }

  const actingPeer = resolveActingPeer(flags, peers);
  const conn = await conductor(actingPeer.name, actingPeer.admin, actingPeer.app, timeoutMs);
  console.log(`${actingPeer.name} agent (publisher): ${conn.agent}`);

  // Adopt-before-author pre-flight (LOCAL-DHT arm + the acting peer's own
  // adoption receipt; see module doc "Adopt-before-author").
  const currentElection: any = await conn.call('resolve_canonical_election', channelId);
  if (currentElection?.canonical_earned) {
    const earnedCid = toB64(currentElection.winner_target);
    if (refuseIfEarned) {
      await assertAdmissibleOverEarnedHead(
        channelId,
        earnedCid,
        manifest,
        flags,
        peers,
        actingPeer,
        timeoutMs
      );
    } else {
      console.error(
        `revert: re-electing over earned head ${earnedCid} — this ` +
          `declarer is the authority moving the earned head, not a staging candidate`
      );
    }
  }

  // Bind the packager's local default to the agent signing this version.
  // Never overwrite an explicit claim from a different builder.
  const localBuilder = `${process.env['USER'] ?? 'unknown'}@${process.env['HOSTNAME'] ?? 'unknown'}`;
  if (manifest.provenance?.builderAgent === localBuilder) {
    manifest.provenance.builderAgent = conn.agent;
  }
  const releaseMetadata = {
    kind: 'release-manifest',
    publishedAt: new Date().toISOString(),
    manifest,
  };
  const updatePayload: Record<string, unknown> = {
    id: channelId,
    metadata_json: JSON.stringify(releaseMetadata),
  };
  if (typeof manifest.title === 'string') updatePayload.title = manifest.title;
  if (typeof manifest.description === 'string') updatePayload.description = manifest.description;

  let updated: any;
  try {
    updated = await conn.call('update_content', updatePayload);
  } catch (e) {
    const msg = String(e);
    if (msg.includes('no Content entry found for id')) {
      throw new Error(
        `${label}: channel '${channelId}' not found on ${actingPeer.name} — run ` +
          `'channel create ${channelId}' first. (${msg.slice(0, 200)})`
      );
    }
    throw new Error(`${label}: update_content failed on ${actingPeer.name}: ${msg.slice(0, 400)}`);
  }
  const releaseCid = toB64(updated.action_hash);
  return { conn, channelId, releaseCid, actingPeer };
}

// =============================================================================
// Slice 2 — an app slug elected by its release channel
// =============================================================================

/** The `metadata_json` key a slug names its release channel under
 * (`elohim-storage/src/services/head_adoption.rs` `RELEASE_CHANNEL_KEY`). */
export const RELEASE_CHANNEL_KEY = 'releaseChannel';

const CHANNEL_ID_RE = /^runtime:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*$/;

/**
 * The slug's metadata with its binding set (`channelId`) or removed (`null`).
 * Every other key is carried unchanged — a bind never moves the slug's bytes
 * or anything else it declares. Metadata that is not a JSON object is
 * refused rather than replaced: binding must never be how a slug loses the
 * rest of what it said about itself.
 */
export function mergeReleaseBinding(metadataJson: string | null, channelId: string | null): string {
  let current: Record<string, unknown> = {};
  if (metadataJson && metadataJson.trim().length > 0) {
    const parsed: unknown = JSON.parse(metadataJson);
    if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new Error('the slug metadata is not a JSON object — refusing to rewrite it');
    }
    current = parsed as Record<string, unknown>;
  }
  if (channelId === null) {
    return JSON.stringify(
      Object.fromEntries(Object.entries(current).filter(([key]) => key !== RELEASE_CHANNEL_KEY))
    );
  }
  if (!CHANNEL_ID_RE.test(channelId)) {
    throw new Error(
      `'${channelId}' is not a release channel id (runtime:<class>:<network>:<name>)`
    );
  }
  return JSON.stringify({ ...current, [RELEASE_CHANNEL_KEY]: channelId });
}

/** Declare a bound version earned, or staging when this peer lacks the authority. */
export async function declareBound(
  conn: DeclaringConnection,
  peerName: string,
  verb: string,
  slug: string,
  headActionHash: string
): Promise<{ tier: 'earned' | 'staging'; declared: any }> {
  const payload = {
    id: slug,
    head_action_hash: headActionHash,
    carried_record: null,
    adopt_before_author: false,
    delegation: null,
  };
  let tier: 'earned' | 'staging' = 'earned';
  let declared: any;
  try {
    declared = await callDeclareEarned(conn, payload);
  } catch (e) {
    // Only a peer without the authority stages instead; any other failure is the caller's to see.
    if (!isNotEarnedAuthority(e)) throw e;
    console.error(
      `${verb}: ${peerName} cannot declare '${slug}' earned (${String(e).slice(0, 200)}) — ` +
        'declaring staging; the binding reaches peers once that head is promoted'
    );
    tier = 'staging';
    declared = await conn.call('declare_canonical_content_head', payload);
  }
  requireStanding(verb, declared, headActionHash, tier);
  return { tier, declared };
}

async function cmdChannelBind(
  slug: string,
  channelId: string | null,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  const verb = channelId === null ? VERB_CHANNEL_UNBIND : VERB_CHANNEL_BIND;
  // Everything the declaration needs is checked before a version is written, so a device that
  // cannot declare leaves nothing behind that nobody declared.
  requireDeviceBinding();
  const actingPeer = resolveActingPeer(flags, peers);
  const conn = await conductor(actingPeer.name, actingPeer.admin, actingPeer.app, timeoutMs);
  const existing: any = await conn.call('get_content_by_id', { id: slug });
  if (!existing?.content) {
    throw new Error(`${verb}: no content '${slug}' on ${actingPeer.name}`);
  }
  const metadataJson = mergeReleaseBinding(existing.content.metadata_json ?? null, channelId);
  const updated: any = await conn.call('update_content', { id: slug, metadata_json: metadataJson });
  const headActionHash = toB64(updated.action_hash);

  // The bound version must BECOME the slug's head, or no peer ever projects
  // the binding (a heal preserves the head it already obeys). Earned where
  // this peer holds the authority; otherwise staging, and say so.
  const { tier, declared } = await afterWriting(headActionHash, async () =>
    declareBound(conn, actingPeer.name, verb, slug, headActionHash)
  );
  console.log(
    JSON.stringify(
      {
        verb,
        slug,
        channelId,
        actingPeer: actingPeer.name,
        headActionHash,
        tier,
        ...canonicalFields(declared, headActionHash),
      },
      null,
      2
    )
  );
  process.exit(0);
}

// =============================================================================
// publish --transport doorway — the CI transport (native-delivery Lane N5)
// =============================================================================

/** The subset of a storage content-head view (`GET /db/content/{id}/head`) the
 * doorway transport reads. */
export interface ContentHeadLite {
  headActionHash?: string;
  stagingCandidate?: string | null;
}

/**
 * The doorway transport's adopt-before-author pre-flight. The head view names
 * the channel's current head but not its tier, so this checks the half a CI
 * runner can check: a candidate that declares a lineage parent must name the
 * channel's CURRENT head (or the candidate already staged beneath it) as the
 * release it builds on. The admin-WS transport additionally asks the acting
 * peer's adoption receipt; the zome's own earned-head guard is the floor for
 * both. Returns the refusal sentence, or the empty string when admitted.
 */
export function doorwayPublishRefusal(
  head: ContentHeadLite | null,
  manifest: { envelope?: { lineageParentCid?: string | null } } | null
): string {
  const declared = manifest?.envelope?.lineageParentCid ?? null;
  const current = head?.headActionHash ?? null;
  const admitted =
    declared === null ||
    current === null ||
    declared === current ||
    declared === head?.stagingCandidate;
  const refusal =
    `lineage_parent_mismatch: the channel's head is ${current} but the manifest ` +
    `names ${declared} as the release it builds on`;
  return admitted ? '' : refusal;
}

async function doorwayRequest(
  url: string,
  init: RequestInit,
  timeoutMs: number
): Promise<{ status: number; body: any }> {
  const response = await fetch(url, {
    ...init,
    headers: {
      'content-type': 'application/json',
      'x-api-key': process.env.STORAGE_API_KEY_ADMIN ?? '',
      ...((init.headers as Record<string, string>) ?? {}),
    },
    signal: AbortSignal.timeout(Math.max(timeoutMs, 15_000)),
  });
  const text = await response.text();
  let body: any = text;
  try {
    body = text ? JSON.parse(text) : null;
  } catch {
    /* keep the text */
  }
  return { status: response.status, body };
}

/** The doorway's "ask again shortly" answer: a 503 whose JSON body says
 * `status: "catching-up"` (the upstream conductor/storage is still catching up,
 * e.g. just after a doorway restart). It is the only transient answer — every
 * other status, and a 503 without that body, is final. */
export function isCatchingUp(status: number, body: unknown): boolean {
  return (
    status === 503 &&
    body !== null &&
    typeof body === 'object' &&
    (body as { status?: unknown }).status === 'catching-up'
  );
}

const RETRY_BUDGET_DEFAULT_SECS = 120;
const RETRY_WAIT_CAP_SECS = 30;

function retryBudgetSecs(): number {
  const raw = process.env.RELEASE_CEREMONY_RETRY_SECS;
  const parsed = raw === undefined || raw === '' ? Number.NaN : Number(raw);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : RETRY_BUDGET_DEFAULT_SECS;
}

/**
 * `doorwayRequest`, retrying the doorway's catching-up 503 (see `isCatchingUp`):
 * sleep `max(retryAfter, 1)` s (capped at 30 s, and at what is left of the
 * budget) and send the same request again, for at most
 * `RELEASE_CEREMONY_RETRY_SECS` (default 120) per request. One stderr line per
 * retry. When the budget runs out it throws, naming the last body and the
 * elapsed time; any other answer is returned to the caller unchanged.
 */
export async function doorwayRequestWithRetry(
  label: string,
  url: string,
  init: RequestInit,
  timeoutMs: number,
  budgetSecs: number = retryBudgetSecs()
): Promise<{ status: number; body: any }> {
  const method = (init.method ?? 'GET').toUpperCase();
  const path = (() => {
    try {
      return new URL(url).pathname;
    } catch {
      return url;
    }
  })();
  const started = Date.now();
  let retries = 0;
  for (;;) {
    const result = await doorwayRequest(url, init, timeoutMs);
    if (!isCatchingUp(result.status, result.body)) return result;
    const elapsedSecs = (Date.now() - started) / 1000;
    const remaining = budgetSecs - elapsedSecs;
    const asked = Number(result.body?.retryAfter);
    const wait = Math.min(
      Math.max(Number.isFinite(asked) ? asked : 1, 1),
      RETRY_WAIT_CAP_SECS,
      remaining
    );
    if (wait <= 0) {
      throw new Error(
        `${label}: ${method} ${url} returned ${result.status}: ${JSON.stringify(result.body)} — ` +
          `still catching-up after ${elapsedSecs.toFixed(1)}s ` +
          `(budget ${budgetSecs}s, ${retries} ${retries === 1 ? 'retry' : 'retries'})`
      );
    }
    retries += 1;
    console.error(
      `release-ceremony: ${method} ${path} 503 catching-up — retry in ${Math.round(wait * 10) / 10}s ` +
        `(${elapsedSecs.toFixed(1)}s/${budgetSecs}s)`
    );
    await new Promise(resolve => setTimeout(resolve, wait * 1000));
  }
}

function doorwayBase(flags: Flags): string {
  const doorway = (flags.doorway ?? process.env.RELEASE_DOORWAY_URL ?? '').replace(/\/$/, '');
  if (!doorway) throw new Error('--transport doorway needs --doorway <url>');
  return doorway;
}

/**
 * `--transport doorway` is carried only by the verbs that have a doorway path;
 * every other verb REFUSES it (one line, exit 2) rather than silently falling
 * back to a localhost conductor admin port. Returns the refusal line, or ''.
 */
export function doorwayTransportRefusal(
  verb: string,
  subverb: string | undefined,
  transport: string | undefined
): string {
  if (transport === undefined) return '';
  const name = subverb ? `${verb} ${subverb}` : verb;
  if (transport !== 'doorway' && transport !== 'admin-ws') {
    return `${name} --transport expects admin-ws or doorway, got ${transport}`;
  }
  const doorwayVerbs = [VERB_CHANNEL_CREATE, VERB_CHANNEL_BIND, VERB_CHANNEL_UNBIND, 'publish'];
  if (transport === 'doorway' && !doorwayVerbs.includes(name)) {
    return `${name} has no doorway transport (only ${doorwayVerbs.join(', ')}) — refusing rather than falling back to a conductor admin port`;
  }
  return '';
}

/**
 * The doorway bind's PATCH body, or null when the slug already names exactly
 * this binding (idempotent). `reach` rides along so the storage peer
 * re-notarizes through its conductor (`patch_needs_conductor`) — a
 * metadata-only PATCH is a diesel-direct write the DHT would revert. The
 * storage merges `metadata` into the existing object key by key, so only the
 * binding moves; an unbind writes the key as null.
 */
export function doorwayBindPatch(
  existing: { reach?: unknown; metadata?: unknown } | null,
  channelId: string | null
): { reach: string; metadata: Record<string, unknown> } | null {
  const metadata =
    existing?.metadata && typeof existing.metadata === 'object' && !Array.isArray(existing.metadata)
      ? (existing.metadata as Record<string, unknown>)
      : {};
  // Validates the channel id exactly as the admin-WS bind does.
  mergeReleaseBinding(JSON.stringify(metadata), channelId);
  const current = metadata[RELEASE_CHANNEL_KEY] ?? null;
  if (current === channelId) return null;
  const reach = typeof existing?.reach === 'string' ? existing.reach : 'commons';
  return { reach, metadata: { [RELEASE_CHANNEL_KEY]: channelId } };
}

async function cmdChannelCreateViaDoorway(channelId: string, flags: Flags, timeoutMs: number) {
  warnUnlessChannelIdConvention(channelId);
  const doorway = doorwayBase(flags);
  let reach = flags.reach ?? 'commons';
  assertReach(reach);
  const discipline = parseJsonArg(flags.discipline);
  const base = `${doorway}/db/content/${encodeURIComponent(channelId)}`;

  const existing = await doorwayRequestWithRetry(
    VERB_CHANNEL_CREATE,
    base,
    { method: 'GET' },
    timeoutMs
  );
  let resumed = false;
  if (existing.status < 300) {
    // A create whose notarize PATCH failed (App #1731: the doorway answered
    // catching-up) leaves the projection row with no notarized head. That
    // channel is half-created, not taken: resume it by re-sending the notarize
    // PATCH, never by refusing "already exists" forever.
    const standing = await doorwayRequestWithRetry(
      VERB_CHANNEL_CREATE,
      `${base}/head`,
      { method: 'GET' },
      timeoutMs
    );
    if (standing.status < 300 && standing.body?.headActionHash) {
      throw new Error(`channel create: '${channelId}' already exists behind ${doorway}`);
    }
    if (standing.status >= 300 && standing.status !== 404) {
      throw new Error(
        `channel create: '${channelId}' exists but GET ${base}/head returned ${standing.status} — ` +
          `cannot tell whether it is notarized`
      );
    }
    if (typeof existing.body?.reach === 'string') reach = existing.body.reach;
    assertReach(reach);
    console.error(`release-ceremony: channel ${channelId} exists un-notarized — resuming notarize`);
    resumed = true;
  } else if (existing.status === 404) {
    // The storage create is a projection row; the reach-carrying PATCH below is
    // what notarizes it (an unanchored row is published through the peer's
    // conductor — create_content), the same record the admin-WS transport writes.
    const root = channelRootRecord(channelId, reach, discipline, new Date().toISOString());
    const created = await doorwayRequestWithRetry(
      VERB_CHANNEL_CREATE,
      `${doorway}/db/content/bulk`,
      { method: 'POST', headers: { 'x-schema-version': '1' }, body: JSON.stringify([root]) },
      timeoutMs
    );
    if (created.status >= 300) {
      throw new Error(
        `channel create: POST /db/content/bulk returned ${created.status}: ${JSON.stringify(created.body)}`
      );
    }
  } else {
    throw new Error(`channel create: GET ${base} returned ${existing.status}`);
  }
  const notarized = await doorwayRequestWithRetry(
    VERB_CHANNEL_CREATE,
    base,
    { method: 'PATCH', body: JSON.stringify({ reach }) },
    timeoutMs
  );
  if (notarized.status >= 300) {
    throw new Error(
      `channel create: PATCH ${base} (notarize) returned ${notarized.status}: ${JSON.stringify(notarized.body)}`
    );
  }
  const head = await doorwayRequestWithRetry(
    VERB_CHANNEL_CREATE,
    `${base}/head`,
    { method: 'GET' },
    timeoutMs
  );
  console.log(
    JSON.stringify(
      {
        verb: VERB_CHANNEL_CREATE,
        transport: 'doorway',
        doorway,
        channelId,
        actionHash: head.body?.headActionHash ?? null,
        reach,
        discipline,
        ...(resumed ? { resumed: true } : {}),
      },
      null,
      2
    )
  );
  process.exit(0);
}

async function cmdChannelBindViaDoorway(
  slug: string,
  channelId: string | null,
  flags: Flags,
  timeoutMs: number
) {
  const verb = channelId === null ? VERB_CHANNEL_UNBIND : VERB_CHANNEL_BIND;
  const doorway = doorwayBase(flags);
  const base = `${doorway}/db/content/${encodeURIComponent(slug)}`;
  const existing = await doorwayRequestWithRetry(verb, base, { method: 'GET' }, timeoutMs);
  if (existing.status === 404) throw new Error(`${verb}: no content '${slug}' behind ${doorway}`);
  if (existing.status >= 300) throw new Error(`${verb}: GET ${base} returned ${existing.status}`);
  const patch = doorwayBindPatch(existing.body, channelId);
  if (patch === null) {
    // The row can carry a binding that a refused declaration left behind; only the election says
    // whether that version counts.
    const row = await doorwayRequestWithRetry(verb, `${base}/head`, { method: 'GET' }, timeoutMs);
    const carrying: string = row.body?.headActionHash ?? 'no version';
    if ((await readStanding(verb, base, carrying, timeoutMs)) !== 'elected') {
      throw new Error(
        `${verb}: '${slug}' already reads as asked, but no election confirms version ${carrying} — ` +
          'an earlier attempt may be incomplete; a steward has to declare or replace that version'
      );
    }
    console.log(
      JSON.stringify({ verb, transport: 'doorway', slug, channelId, alreadyBound: true }, null, 2)
    );
    process.exit(0);
  }
  const patched = await doorwayRequestWithRetry(
    verb,
    base,
    { method: 'PATCH', body: JSON.stringify(patch) },
    timeoutMs
  );
  if (patched.status >= 300) {
    throw new Error(
      `${verb}: PATCH ${base} returned ${patched.status}: ${JSON.stringify(patched.body)}`
    );
  }
  // The bound version must BECOME the slug's head (a heal preserves the head
  // it already obeys). A doorway holds no earned authority, so it declares
  // staging — the same tier publish --transport doorway declares.
  const headActionHash = authoredReleaseCid(patched.body, verb);
  const standing = await declareThroughDoorway(verb, base, headActionHash, timeoutMs);
  console.log(
    JSON.stringify(
      {
        verb,
        transport: 'doorway',
        doorway,
        slug,
        channelId,
        headActionHash,
        ...standingFields(standing),
      },
      null,
      2
    )
  );
  process.exit(0);
}

/**
 * The version this PATCH itself wrote. The rest of the answer is the row as it stood a moment
 * later: another write can have moved its `dhtAnchorHash`, and beneath an earned head its body
 * stays the earned one, so neither says which version is ours. A storage peer that does not
 * report its own write cannot be published through.
 */
export function authoredReleaseCid(patched: unknown, verb = 'publish'): string {
  const cid = (patched as { authoredActionHash?: unknown } | null)?.authoredActionHash;
  if (typeof cid !== 'string' || cid === '') {
    throw new Error(
      `${verb}: the PATCH answer names no authoredActionHash, so the version it wrote is unknown ` +
        'and nothing was declared (a storage peer older than this field answers so)'
    );
  }
  return cid;
}

const STANDING_READ_ATTEMPTS = 6;

/**
 * What a `/head?election=live` answer proves about `cid`. The head it names comes from the row,
 * which can move without an election; `electorSource: live` is given only when the peer's own
 * conductor elected that same version. `unknown` means that the conductor gave no answer.
 */
export function standingInHeadView(
  view: any,
  cid: string
): 'elected' | 'staged' | 'other' | 'unknown' {
  if (view?.headActionHash === cid && view.electorSource === 'live') return 'elected';
  if (view?.stagingCandidate === cid) return 'staged';
  return view?.earnedSource === 'live' ? 'other' : 'unknown';
}

/**
 * Ask until the election answers, for a bounded time. A live answer that names another version
 * stands until a later live answer names ours: a read that fails afterwards does not erase it.
 */
async function readStanding(
  verb: string,
  base: string,
  cid: string,
  timeoutMs: number
): Promise<'elected' | 'staged' | 'unknown'> {
  const pauseMs = Number(process.env.RELEASE_STANDING_READ_PAUSE_MS ?? '5000');
  let last: any = null;
  let elsewhere: any = null;
  for (let attempt = 1; attempt <= STANDING_READ_ATTEMPTS; attempt++) {
    if (attempt > 1) await new Promise(resolve => setTimeout(resolve, pauseMs));
    try {
      const url = `${base}/head?election=live`;
      const head = await doorwayRequestWithRetry(verb, url, { method: 'GET' }, timeoutMs);
      last = head.status < 300 ? head.body : { status: head.status };
      const standing = standingInHeadView(last, cid);
      if (standing === 'elected' || standing === 'staged') return standing;
      if (standing === 'other') elsewhere = last;
    } catch (e) {
      last = { error: String(e).slice(0, 200) };
    }
  }
  if (elsewhere === null) {
    console.error(
      `warning: ${verb}: the election behind the doorway gave no answer about ${cid} ` +
        `(${JSON.stringify(last)?.slice(0, 300)})`
    );
    return 'unknown';
  }
  throw new Error(
    `${verb}: the election does not name ${cid} ` +
      `(the row names ${elsewhere.headActionHash ?? 'none'}, staged beneath: ${elsewhere.stagingCandidate ?? 'none'})`
  );
}

/**
 * Declare the version a PATCH wrote and read back where it stands. The POST is accepted only when
 * the conductor took the declaration, so an election that then gives no answer is reported as
 * `unconfirmed` rather than failed: writing another version would not make it more certain.
 */
async function declareThroughDoorway(
  verb: string,
  base: string,
  cid: string,
  timeoutMs: number
): Promise<'elected' | 'staged' | 'unconfirmed'> {
  return afterWriting(cid, async () => {
    const declare = await doorwayRequestWithRetry(
      verb,
      `${base}/canonical-head`,
      { method: 'POST', body: JSON.stringify({ headActionHash: cid }) },
      timeoutMs
    );
    if (declare.status >= 300) {
      throw new Error(
        `${verb}: POST ${base}/canonical-head returned ${declare.status}: ${JSON.stringify(declare.body)}`
      );
    }
    const standing = await readStanding(verb, base, cid, timeoutMs);
    return standing === 'unknown' ? 'unconfirmed' : standing;
  });
}

/** A tier is named only when the election confirmed the version. */
export function standingFields(standing: 'elected' | 'staged' | 'unconfirmed') {
  return standing === 'unconfirmed' ? { standing } : { tier: 'staging', standing };
}

async function cmdPublishViaDoorway(manifestPath: string, flags: Flags, timeoutMs: number) {
  const doorway = (flags.doorway ?? process.env.RELEASE_DOORWAY_URL ?? '').replace(/\/$/, '');
  if (!doorway) throw new Error('publish --transport doorway needs --doorway <url>');
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  const channelId: string | undefined = manifest.channelId;
  if (!channelId) throw new Error(`publish: manifest at ${manifestPath} has no channelId`);
  const base = `${doorway}/db/content/${encodeURIComponent(channelId)}`;

  const channel = await doorwayRequestWithRetry('publish', base, { method: 'GET' }, timeoutMs);
  if (channel.status === 404) {
    throw new Error(
      `publish: channel '${channelId}' does not exist behind ${doorway} — a steward runs ` +
        `'channel create ${channelId}' once before CI can publish on it`
    );
  }
  if (channel.status >= 300) {
    throw new Error(`publish: GET ${base} returned ${channel.status}`);
  }
  const reach = typeof channel.body?.reach === 'string' ? channel.body.reach : 'commons';

  const head = await doorwayRequestWithRetry(
    'publish',
    `${base}/head`,
    { method: 'GET' },
    timeoutMs
  );
  const refusal = doorwayPublishRefusal(head.status < 300 ? head.body : null, manifest);
  if (refusal) throw new Error(`publish refused — ${refusal}`);

  // `reach` rides along on purpose: a metadata-only PATCH is a diesel-direct
  // write on the storage peer, and a release must be a NOTARIZED version. A
  // reach-carrying PATCH is re-authored through the peer's conductor
  // (`patch_needs_conductor`), which is what mints the release version.
  const patch = await doorwayRequestWithRetry(
    'publish',
    base,
    {
      method: 'PATCH',
      body: JSON.stringify({
        reach,
        metadata: { kind: 'release-manifest', publishedAt: new Date().toISOString(), manifest },
      }),
    },
    timeoutMs
  );
  if (patch.status >= 300) {
    throw new Error(
      `publish: PATCH ${base} returned ${patch.status}: ${JSON.stringify(patch.body)}`
    );
  }
  const releaseCid = authoredReleaseCid(patch.body);
  const standing = await declareThroughDoorway('publish', base, releaseCid, timeoutMs);
  console.log(
    JSON.stringify(
      {
        verb: 'publish',
        transport: 'doorway',
        doorway,
        channelId,
        releaseCid,
        ...standingFields(standing),
      },
      null,
      2
    )
  );
  process.exit(0);
}

/** `canonical` and its clock describe the winner; a candidate beneath it has its own clock. */
export function canonicalFields(declared: any, cid: string) {
  const wins = declared?.head_action_hash && toB64(declared.head_action_hash) === cid;
  return wins
    ? {
        canonical: declared.canonical,
        canonicalDeclaredAt: microsToIso(declared.canonical_declared_at),
      }
    : {
        canonical: false,
        stagedBeneath: declared?.head_action_hash ? toB64(declared.head_action_hash) : null,
        stagedAt: microsToIso(declared?.staging_candidate_declared_at),
      };
}

async function cmdPublish(
  manifestPath: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  const { conn, channelId, releaseCid, actingPeer } = await authorVersionFromManifest(
    manifestPath,
    flags,
    peers,
    timeoutMs,
    true
  );

  const declarePayload = {
    id: channelId,
    head_action_hash: releaseCid,
    carried_record: null,
    adopt_before_author: false,
    delegation: null,
  };
  const declared: any = await afterWriting(releaseCid, async () => {
    const answer = await conn.call('declare_canonical_content_head', declarePayload);
    requireStanding('publish', answer, releaseCid, 'staging');
    return answer;
  });

  const result = {
    verb: 'publish',
    channelId,
    actingPeer: actingPeer.name,
    releaseCid,
    tier: 'staging',
    ...canonicalFields(declared, releaseCid),
  };
  console.log(JSON.stringify(result, null, 2));
  process.exit(0);
}

async function declareEarned(
  verb: 'promote' | 'revert',
  channelId: string,
  releaseCid: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  const actingPeer = resolveActingPeer(flags, peers);
  const conn = await conductor(actingPeer.name, actingPeer.admin, actingPeer.app, timeoutMs);
  console.log(`${actingPeer.name} agent (declarer): ${conn.agent}`);

  const delegation = loadDelegation(flags.delegation);
  const declarePayload = {
    id: channelId,
    head_action_hash: releaseCid,
    carried_record: null,
    adopt_before_author: false,
    delegation,
  };

  let declared: any;
  try {
    declared = await electEarned(conn, verb, declarePayload);
  } catch (e) {
    // The DoD's negative control: an unauthorized caller (no root-author
    // match, no delegation, no bootstrap steward) is REFUSED — print the
    // refusal in full rather than swallow it.
    console.log(
      JSON.stringify(
        {
          verb,
          channelId,
          releaseCid,
          actingPeer: actingPeer.name,
          refused: true,
          error: String(e).slice(0, 500),
        },
        null,
        2
      )
    );
    process.exit(1);
  }

  const result: Record<string, unknown> = {
    verb,
    channelId,
    releaseCid,
    actingPeer: actingPeer.name,
    tier: 'earned',
    canonical: declared.canonical,
    canonicalDeclaredAt: microsToIso(declared.canonical_declared_at),
  };

  // Never assert convergence from the declaring peer alone — resolve on a
  // SECOND configured peer (mandatory for revert per atom scope; done for
  // promote too, since it's the identical honesty question at the identical
  // cost). Gossip propagation is the ~2 min class (spec §10) — the second
  // peer may legitimately still show the prior state; report what it says,
  // do not poll-until-match and call that "proof."
  const secondPeer = peers.find(p => p.name !== actingPeer.name);
  if (secondPeer) {
    const secondAnswer = await resolveElectionOnPeer(secondPeer, channelId, timeoutMs);
    result.secondPeerVerification = secondAnswer;
  } else {
    result.secondPeerVerification = null;
    console.error(
      'warning: only one peer configured — cannot verify convergence from a second peer'
    );
  }

  console.log(JSON.stringify(result, null, 2));
  process.exit(0);
}

function isManifestFile(value: string): boolean {
  try {
    return statSync(value).isFile();
  } catch {
    return false;
  }
}

/**
 * `revert <channelId> <priorReleaseCid | manifest.json>`. When the second
 * positional is a readable file, it is a release manifest for the bytes
 * being reverted TO (see module doc "Adopt-before-author"): author it as a
 * new version via `authorVersionFromManifest` (bypassing the earned-head
 * refusal — this declarer IS the authority moving the earned head), then
 * declare that new version's action hash EARNED via the existing
 * `declareEarned`, skipping the staging tier entirely. Otherwise this is the
 * original form — declare the given action hash EARNED directly.
 */
async function cmdRevert(
  channelId: string,
  priorReleaseCidOrManifest: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  if (!isManifestFile(priorReleaseCidOrManifest)) {
    await declareEarned('revert', channelId, priorReleaseCidOrManifest, flags, peers, timeoutMs);
    return;
  }

  const manifestPath = priorReleaseCidOrManifest;
  requireDeviceBinding();
  refuseDelegationForNewVersion('revert from a manifest', flags);
  const authored = await authorVersionFromManifest(
    manifestPath,
    flags,
    peers,
    timeoutMs,
    false,
    channelId
  );

  // Same fields `publish` prints for a freshly authored version (releaseCid
  // greppable); tier/canonical are omitted because revert never calls
  // declare_canonical_content_head — it goes straight to the earned tier.
  console.log(
    JSON.stringify(
      {
        verb: 'publish',
        channelId,
        actingPeer: authored.actingPeer.name,
        releaseCid: authored.releaseCid,
      },
      null,
      2
    )
  );

  await declareEarned('revert', channelId, authored.releaseCid, flags, peers, timeoutMs);
}

// =============================================================================
// attestations <releaseCid> — read-only soak evidence BY CID
//
// The `/admin/adoption` row is NOT an honest observable for a STAGED
// candidate's attestation. A row's `attestations` block is evidence for the
// release that row RESOLVED, and a row resolves the channel's WINNER — so a
// candidate staged beneath an earned head appears in no apply-mode row; and
// once the CANARY has applied it, its sweeps take the idempotence exit
// (`already_current`, zero conductor calls) and the threshold read never runs
// at all, leaving that row's `attestations` null. Measured across runs
// shift-it5/it6-20260904: james's controller DID author the attestation
// ("soak attestation authored for an applied release", ~30s after his
// hot-swap) while no row ever reported it.
//
// So evidence for a specific release is asked for BY CID, the way
// `scripts/release-attestation-probe.ts` and the storage controller's own
// `release_attestation.rs` ask: walk `get_attestations_for_subject <cid>` for
// the authenticated (cid, issuer) pairs, read each issuer's entry back for its
// context, and classify. This verb is that read and nothing else — it authors
// NOTHING (the probe, by contrast, authors attestations as part of its own
// legs and must never be invoked to merely observe).
// =============================================================================

/** The generated attestation kind release soak evidence rides (release_attestation.rs). */
const RIDDEN_ATTESTATION_KIND = 'attestation:device-health';
/** `metadata_json.proof_evidence.kind` discriminator for release-soak evidence. */
const SOAK_DISCRIMINATOR = 'release-soak';

/** The coordinator's deterministic content id (content_store/src/attestation.rs). */
function attestationContentId(kind: string, issuer: string, subject: string): string {
  return `attest-${kind}-${issuer}-${subject}`;
}

interface QualifyingEvidence {
  linkedCount: number;
  qualifying: number;
  total: number;
  builderExcluded: number;
  failed: number;
  provenanceMismatched: number;
  unresolved: number;
  byArchetype: Record<string, number>;
}

/**
 * Wire mirror of `release_attestation::classify` + `::tally`, and of
 * `release-attestation-probe.ts`'s `countQualifying`: the link walk supplies
 * the AUTHENTICATED issuer, the entry read supplies the context, and the two
 * must agree. One qualifying voice per agent — a peer that attests twice does
 * not become two peers. The builder's own never counts (C1).
 */
async function countQualifying(
  conn: Awaited<ReturnType<typeof conductor>>,
  releaseCid: string,
  builderAgent: string | null
): Promise<QualifyingEvidence> {
  const linked: any[] = (await conn.call('get_attestations_for_subject', releaseCid)) as any[];
  const issuers = [...new Set(linked.map((l: any) => String(l.issuer_cid)))];
  const evidence: QualifyingEvidence = {
    linkedCount: linked.length,
    qualifying: 0,
    total: 0,
    builderExcluded: 0,
    failed: 0,
    provenanceMismatched: 0,
    unresolved: 0,
    byArchetype: {},
  };
  const counted = new Set<string>();

  for (const issuer of issuers) {
    const got: any = await conn.call('get_content_by_id', {
      id: attestationContentId(RIDDEN_ATTESTATION_KIND, issuer, releaseCid),
    });
    const content = got?.content;
    if (!content) {
      evidence.total += 1;
      evidence.unresolved += 1;
      continue;
    }
    if (content.author_id !== issuer) {
      // Provenance laundering: the generic replication path re-authors the id
      // under the RECEIVING peer's key. Counted, never trusted.
      evidence.total += 1;
      evidence.provenanceMismatched += 1;
      continue;
    }
    let meta: any = {};
    try {
      meta = JSON.parse(content.metadata_json ?? '{}');
    } catch {
      evidence.total += 1;
      evidence.unresolved += 1;
      continue;
    }
    const proof = meta.proof_evidence ?? {};
    if (meta.subject_cid !== releaseCid || proof.releaseCid !== releaseCid) {
      evidence.total += 1;
      evidence.unresolved += 1;
      continue;
    }
    // Not release-soak evidence at all (or revoked): not part of the denominator.
    if (proof.kind !== SOAK_DISCRIMINATOR || meta.revocation) continue;
    evidence.total += 1;
    if (builderAgent !== null && issuer === builderAgent) {
      evidence.builderExcluded += 1;
      continue;
    }
    if (proof.outcome !== 'pass') {
      evidence.failed += 1;
      continue;
    }
    if (counted.has(issuer)) continue;
    counted.add(issuer);
    evidence.qualifying += 1;
    const archetype = String(proof.deviceArchetype ?? 'unknown');
    evidence.byArchetype[archetype] = (evidence.byArchetype[archetype] ?? 0) + 1;
  }
  return evidence;
}

/**
 * `attestations <releaseCid> [--as <peer>] [--builder <peerName|agentKey>]`.
 *
 * ALWAYS emits one JSON object to stdout (rail #5) and exits 0 on a successful
 * read — "no evidence yet" is `qualifying: 0`, an answer, never an error.
 *
 * Read it from the ATTESTER's own conductor (`--as james`) when you can: an
 * issuer's own entry resolves under its own key, so `author_id === issuer`
 * holds by construction, while a foreign read can legitimately land on the
 * locally re-authored projection and classify as `provenanceMismatched` — a
 * measured substrate defect (see `release-attestation-probe.ts`'s module doc)
 * that DEFLATES a count and would read as absent evidence.
 */
async function cmdAttestations(
  releaseCid: string,
  flags: Flags,
  peers: PeerConfig[],
  timeoutMs: number
) {
  const actingPeer = resolveActingPeer(flags, peers);
  const conn = await conductor(actingPeer.name, actingPeer.admin, actingPeer.app, timeoutMs);

  let builderAgent: string | null = null;
  const builder = flags.builder;
  if (builder && builder !== 'true') {
    const builderPeer = peers.find(p => p.name === builder);
    if (builderPeer) {
      const builderConn = await conductor(
        builderPeer.name,
        builderPeer.admin,
        builderPeer.app,
        timeoutMs
      );
      builderAgent = builderConn.agent;
      try {
        await (builderConn.appWs.client as unknown as { close(): unknown }).close();
      } catch {
        /* best-effort */
      }
      try {
        await builderConn.admin.client.close();
      } catch {
        /* best-effort */
      }
    } else {
      builderAgent = builder;
    }
  }

  const evidence = await countQualifying(conn, releaseCid, builderAgent);
  console.log(
    JSON.stringify(
      {
        verb: 'attestations',
        releaseCid,
        readFrom: actingPeer.name,
        readerAgent: conn.agent,
        builderAgent,
        ...evidence,
      },
      null,
      2
    )
  );
  process.exit(0);
}

async function cmdStatus(channelId: string, _flags: Flags, peers: PeerConfig[], timeoutMs: number) {
  const rows = await Promise.all(
    peers.map(async p => resolveElectionOnPeer(p, channelId, timeoutMs))
  );
  const report = {
    channelId,
    checkedAt: new Date().toISOString(),
    peers: rows,
  };
  console.log(JSON.stringify(report, null, 2));
  const anyReachable = rows.some(r => r.reachable);
  process.exit(anyReachable ? 0 : 3);
}

// =============================================================================
// Entry point
// =============================================================================

async function main() {
  const argv = process.argv.slice(2);
  if (argv.length === 0 || argv[0] === '-h' || argv[0] === '--help') {
    console.log(USAGE);
    process.exit(argv.length === 0 ? 2 : 0);
  }

  const verb = argv[0];
  let rest = argv.slice(1);
  let subverb: string | undefined;
  if (verb === 'channel') {
    subverb = rest[0];
    rest = rest.slice(1);
  }

  const { positionals, flags } = parseFlags(rest);
  const timeoutMs = flags.timeout ? Number(flags.timeout) : DEFAULT_TIMEOUT_MS;
  const conductorCsv = flags.conductors ?? process.env.PEER_CONDUCTOR_PORTS ?? DEFAULT_CONDUCTORS;
  const peers = parseConductors(conductorCsv);

  const transportRefusal = doorwayTransportRefusal(verb, subverb, flags.transport);
  if (transportRefusal) {
    console.error(`release-ceremony: ${transportRefusal}`);
    process.exit(2);
  }
  const viaDoorway = flags.transport === 'doorway';

  if (verb === 'channel' && (subverb === 'bind' || subverb === 'unbind')) {
    refuseDelegationForNewVersion(`${verb} ${subverb}`, flags);
  }

  if (verb === 'channel' && subverb === 'create') {
    const [channelId] = positionals;
    if (!channelId)
      throw new Error(
        'usage: channel create <channelId> [--reach <tier>] [--discipline <json|path>]'
      );
    if (viaDoorway) await cmdChannelCreateViaDoorway(channelId, flags, timeoutMs);
    else await cmdChannelCreate(channelId, flags, peers, timeoutMs);
  } else if (verb === 'channel' && subverb === 'bind') {
    const [slug, channelId] = positionals;
    if (!slug || !channelId) throw new Error('usage: channel bind <slug> <channelId>');
    if (viaDoorway) await cmdChannelBindViaDoorway(slug, channelId, flags, timeoutMs);
    else await cmdChannelBind(slug, channelId, flags, peers, timeoutMs);
  } else if (verb === 'channel' && subverb === 'unbind') {
    const [slug] = positionals;
    if (!slug) throw new Error('usage: channel unbind <slug>');
    if (viaDoorway) await cmdChannelBindViaDoorway(slug, null, flags, timeoutMs);
    else await cmdChannelBind(slug, null, flags, peers, timeoutMs);
  } else if (verb === 'publish') {
    const [manifestPath] = positionals;
    if (!manifestPath) throw new Error('usage: publish <manifest.json>');
    if (viaDoorway) {
      await cmdPublishViaDoorway(manifestPath, flags, timeoutMs);
    } else {
      await cmdPublish(manifestPath, flags, peers, timeoutMs);
    }
  } else if (verb === 'promote') {
    const [channelId, releaseCid] = positionals;
    if (!channelId || !releaseCid) throw new Error('usage: promote <channelId> <releaseCid>');
    await declareEarned('promote', channelId, releaseCid, flags, peers, timeoutMs);
  } else if (verb === 'revert') {
    const [channelId, priorReleaseCidOrManifest] = positionals;
    if (!channelId || !priorReleaseCidOrManifest)
      throw new Error('usage: revert <channelId> <priorReleaseCid | manifest.json>');
    await cmdRevert(channelId, priorReleaseCidOrManifest, flags, peers, timeoutMs);
  } else if (verb === 'status') {
    const [channelId] = positionals;
    if (!channelId) throw new Error('usage: status <channelId>');
    await cmdStatus(channelId, flags, peers, timeoutMs);
  } else if (verb === 'attestations') {
    const [releaseCid] = positionals;
    if (!releaseCid)
      throw new Error('usage: attestations <releaseCid> [--as <peer>] [--builder <peer|agentKey>]');
    await cmdAttestations(releaseCid, flags, peers, timeoutMs);
  } else {
    console.error(USAGE);
    process.exit(2);
  }
}

// Guarded the same way `look.ts` guards its CLI entry point: a unit test
// imports this module for its pure helpers (`readAdoptedRelease`,
// `assertAdmissibleOverEarnedHead`) and must not trigger a live `main()` run
// (which parses `process.argv` and calls `process.exit`) as a side effect of
// that import.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch(e => {
    // The stack for a reader, then the message LAST: a caller that names the
    // refusal by the final line (app-release-stage.sh) quotes the reason, not a
    // stack frame.
    console.error(String(e?.stack ?? e).slice(0, 2000));
    console.error(`release-ceremony: ${String(e?.message ?? e).split('\n')[0]}`);
    process.exit(1);
  });
}
