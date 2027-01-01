/**
 * Carried-election staging rails — the household-mesh helpers that stage a
 * DIVERGENCE between two peers' declared heads for one EPR, and read back what
 * each peer serves.
 *
 * ## Why this module exists
 *
 * These four helpers (`connectConductor`, `authorDeclare`, `servedHead`, and
 * the write ledger below) were written on 2026-08-31 inside
 * `scripts/carried-election-mesh-proof.ts` — the one-shot script that first
 * PROVED carry-the-election on the 3-peer household mesh (two peers holding
 * divergent DECLARED heads for one id, an EARNED canonical on one, the
 * declaring peer's conductor serving the winning declaration LINK's signed
 * Record, the OTHER peer's conductor re-deriving it in wasm, a tampered record
 * refused, and the disagreeing peer's sweep converging its served head).
 *
 * `steps/dataplane/federation-deploy.steps.ts` binds the federation-deploy
 * feature's final scenario to that same proven path. It needs the SAME staging
 * — not a second, subtly-different one — so the helpers moved HERE and both
 * call sites import them. Copying them would have created two fixtures that
 * drift, and the a2o suite has already paid for that shape once (see the
 * "Reuse over reinvention" note in `steps/dataplane/resiliency-saga.steps.ts`).
 *
 * ## The write ledger — a STRUCTURAL organic-path witness
 *
 * The scenario's whole claim is that convergence happens ORGANICALLY: the
 * disagreeing peer's own reconcile sweep moves its row, with no declaration
 * call, no per-host upload, and no doorway credential from the fixture. A
 * fixture that merely *promises* not to write is not evidence. So every
 * mutating call in this module — and only this module's mutating calls stage
 * anything — is funnelled through {@link recordStagingWrite}, which appends to
 * an append-only ledger. The steps snapshot the ledger's length when the WHEN
 * phase opens and assert it has not grown when the THEN phase asserts
 * convergence. The receipt carries the ledger verbatim, so a reader can see
 * exactly which writes the fixture made and when it stopped making them.
 *
 * ## Port scheme
 *
 * The local household mesh (`app/elohim-app/scripts/hc-mesh.sh`) derives ports
 * from the peer index: `admin_port(i) = 4444 + 10i`, `app_port(i) = 4445 + 10i`,
 * `http_port(i) = 8090 + i`, with `i=0` matthew, `1` jessica, `2` james — the
 * same convention `scripts/release-ceremony.ts`'s `--conductors` CSV default
 * carries. {@link meshConductorPorts} is the one derivation both this module's
 * callers use, so a mesh-layout change lands in one place.
 */
import { randomBytes } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  AdminWebsocket,
  AppWebsocket,
  decodeHashFromBase64,
  encodeHashToBase64,
  generateSigningKeyPair,
  getSigningCredentials,
  setSigningCredentials,
  type CellId,
} from '@holochain/client';

import {
  scopedCapability,
  type InvocationMandate,
} from '../../../scripts/lib/steward-credential.js';

/** The app id every household-mesh conductor installs. */
export const MESH_APP_ID = 'elohim';

/** The role whose cell carries the `content_store` coordinator zome. */
export const CONTENT_STORE_ROLE = 'lamad';

/** The coordinator zome the carried-election externs live in. */
export const CONTENT_STORE_ZOME = 'content_store';

/** Household-mesh peer order — the index that drives every port derivation. */
export const MESH_PEER_ORDER = ['matthew', 'jessica', 'james'] as const;
export type MeshPeerName = (typeof MESH_PEER_ORDER)[number];

/** Re-exported so that this stays the one framework module that imports the client. */
export { encodeHashToBase64 } from '@holochain/client';

/**
 * Admin/app websocket ports for a household-mesh peer index.
 * See the module doc's "Port scheme" section for the derivation's source.
 */
export function meshConductorPorts(peerIndex: number): { adminPort: number; appPort: number } {
  return { adminPort: 4444 + 10 * peerIndex, appPort: 4445 + 10 * peerIndex };
}

/** Storage HTTP base URL for a household-mesh peer index (`http_port(i) = 8090 + i`). */
export function meshStorageUrl(peerIndex: number): string {
  return `http://localhost:${8090 + peerIndex}`;
}

// ---------------------------------------------------------------------------
// The staging write ledger
// ---------------------------------------------------------------------------

/** One mutating call the fixture made while staging. */
export interface StagingWrite {
  /** HTTP method, or `zome` for a conductor call that authors/declares. */
  method: string;
  /** The URL or `<zome>.<fn>` target. */
  target: string;
  /** Wall-clock ISO stamp, so a receipt reader can order writes against the WHEN phase. */
  at: string;
}

const stagingWriteLedger: StagingWrite[] = [];

/**
 * Append one mutating call to the append-only staging ledger.
 * Every write helper in this module calls this; nothing else may.
 */
export function recordStagingWrite(method: string, target: string): void {
  stagingWriteLedger.push({ method, target, at: new Date().toISOString() });
}

/** The ledger so far, as a copy — callers must never mutate the real one. */
export function stagingWrites(): readonly StagingWrite[] {
  return [...stagingWriteLedger];
}

/** How many mutating calls the fixture has made. The organic-path watermark. */
export function stagingWriteCount(): number {
  return stagingWriteLedger.length;
}

/** Drop the ledger — used between scenarios so one world's writes are not another's. */
export function resetStagingWrites(): void {
  stagingWriteLedger.length = 0;
}

// ---------------------------------------------------------------------------
// Conductor rail
// ---------------------------------------------------------------------------

/**
 * A connected conductor: the `content_store` call rail plus the agent key the
 * cell is provisioned for. Shape-compatible with
 * `steps/delivery/lineage-commitments.ts`'s `ConductorRail`.
 */
export interface CarriedElectionRail {
  /** Call a `content_store` coordinator function on this conductor. */
  call: (fnName: string, payload: unknown) => Promise<unknown>;
  /**
   * Call a gated `content_store` mutator under a freshly minted, assigned,
   * function-listed, mandate-tagged grant (see {@link mintMandatedCredentials}).
   * Absent on rails that cannot mint (unit-test doubles); callers then fall back to `call`.
   */
  callMandated?: (fnName: string, payload: unknown, scope: MandateScope) => Promise<unknown>;
  /** This cell's agent public key, base64 — the `X-Agent-Cid` a declaration presents. */
  agent: string;
  /** Close both websockets. Always call it; an open AppWebsocket keeps node alive. */
  close: () => Promise<void>;
}

/** What a mandated call is authorized for: one operation on exact content roots. */
export interface MandateScope {
  operation: string;
  subjects: { id: string; root: string }[];
  /** Notarized device-binding action hash (base64) whose device is the cell agent. */
  binding: string;
}

/**
 * The household device binding the earned-declaration gate needs. `A2O_DEVICE_BINDING` names a
 * binding.json; absent that, the household ceremony's persisted default is used when present.
 */
/** The one-line cure naming every location tried, for a mandated call with no binding. */
export function missingDeviceBindingMessage(): string {
  const explicit = process.env.A2O_DEVICE_BINDING;
  const guard = 'the content_store mandate guard will refuse the declaration';
  if (explicit) {
    return `household device binding not found (looked at A2O_DEVICE_BINDING=${resolve(explicit)}); ${guard} — fix or unset A2O_DEVICE_BINDING`;
  }
  const meshDir = process.env.MESH_DIR;
  const tried = [
    'A2O_DEVICE_BINDING (unset)',
    meshDir
      ? resolve(meshDir, 'device-ceremony/binding.json')
      : '$MESH_DIR/device-ceremony/binding.json (MESH_DIR unset)',
    resolve(process.cwd(), '../local-dev/household-dowell/device-ceremony/binding.json'),
  ];
  return `household device binding not found (looked at ${tried.join(', ')}); ${guard} — set A2O_DEVICE_BINDING or run the lane with MESH_DIR`;
}

export function householdDeviceBinding(): string | undefined {
  const explicit = process.env.A2O_DEVICE_BINDING;
  const meshDir = process.env.MESH_DIR;
  const path = explicit
    ? resolve(explicit)
    : [
        ...(meshDir ? [resolve(meshDir, 'device-ceremony/binding.json')] : []),
        resolve(process.cwd(), '../local-dev/household-dowell/device-ceremony/binding.json'),
      ].find(candidate => existsSync(candidate));
  if (!path || !existsSync(path)) return undefined;
  const state = JSON.parse(readFileSync(path, 'utf8')) as { binding?: string };
  return state.binding;
}

/**
 * Mint per-call credentials presenting an assigned, function-listed grant tagged with an
 * InvocationMandate (issuer = cell agent, requester = fresh signing key, delegate = cell agent,
 * subject = exact {id, root}, 10-minute expiry), the shape `invocation::authorize_at` accepts.
 */
export async function mintMandatedCredentials(
  admin: AdminWebsocket,
  cell: CellId,
  scope: MandateScope
): Promise<Parameters<typeof setSigningCredentials>[1]> {
  const [keyPair, signingKey] = await generateSigningKeyPair();
  const issuer = encodeHashToBase64(cell[1]);
  const mandate: InvocationMandate = {
    issuer,
    requester: encodeHashToBase64(signingKey),
    dna: encodeHashToBase64(cell[0]),
    delegate: issuer,
    subjects: scope.subjects,
    operations: [scope.operation],
    valid_until: (Date.now() + 10 * 60_000) * 1000,
    binding: scope.binding,
    policy: 'a2o-household-earned-declaration-v1',
    exact_payload_json: null,
  };
  const secret = new Uint8Array(randomBytes(64));
  await admin.grantZomeCallCapability({
    cell_id: cell,
    cap_grant: scopedCapability(mandate, CONTENT_STORE_ZOME, secret),
  });
  return { capSecret: secret, keyPair, signingKey };
}

const SIGNING_AUTH_BACKOFFS_MS = [100, 200, 400] as const;

/**
 * Exact match for Holochain's optimistic-concurrency source-chain conflict —
 * "Attempted to commit a bundle to the source chain, but the source chain
 * head has moved since the bundle began" (or its short `HeadMoved` form).
 * One predicate so every author-side retry in this module recognizes the
 * IDENTICAL error class; a near-miss like `NotHeadMovedPermanent` must NOT
 * match (the unit tests pin this both here and for
 * {@link retryOnSourceChainHeadMoved}).
 */
function isSourceChainHeadMovedError(message: string): boolean {
  return (
    message.includes('source chain head has moved') ||
    /(?:^|[:(\s])HeadMoved(?:$|[:,)\s])/.test(message)
  );
}

/**
 * Mint signing credentials once for this exact, currently provisioned cell.
 * The Holochain client keys its process-global cache by the complete CellId;
 * the caller has just resolved that cell through a live admin connection.
 */
export async function authorizeSigningCredentialsWithRetry(
  cell: CellId,
  authorize: (cell: CellId) => Promise<void>,
  cached: (cell: CellId) => unknown = getSigningCredentials,
  sleep: (milliseconds: number) => Promise<void> = async milliseconds => {
    await new Promise(resolve => setTimeout(resolve, milliseconds));
  }
): Promise<void> {
  if (cached(cell)) return;
  for (const delay of SIGNING_AUTH_BACKOFFS_MS) {
    try {
      await authorize(cell);
      return;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (!isSourceChainHeadMovedError(message)) {
        throw error;
      }
      await sleep(delay);
      if (cached(cell)) return;
    }
  }
  if (cached(cell)) return;
  await authorize(cell);
}

const HEAD_ELECTION_RETRY_BACKOFFS_MS = [200, 400, 800, 1600] as const;

/**
 * Bounded retry for an author-side zome call that can lose Holochain's
 * optimistic-concurrency race against WRITES THIS FIXTURE DOES NOT MAKE —
 * Matthew's storage peer moves his source chain head concurrently via its own
 * reconciliation/adoption, so an author-side commit can legitimately lose the
 * race (documented client behaviour for this exact error is to retry). Only
 * {@link isSourceChainHeadMovedError} messages are retried; anything else
 * propagates on the first attempt. A `HeadMoved` failure means Holochain
 * rejected the bundle before appending anything to the chain, so re-issuing
 * the SAME call with the SAME arguments afterward is always safe — nothing
 * was half-committed to retry over.
 *
 * 5 attempts total (4 backoffs, ~200-2000ms each with jitter, well under 3s of
 * sleep) — callers with a tighter step timeout budget this against it.
 */
export async function retryOnSourceChainHeadMoved<T>(
  label: string,
  attempt: () => Promise<T>,
  sleep: (milliseconds: number) => Promise<void> = async milliseconds => {
    await new Promise(resolve => setTimeout(resolve, milliseconds));
  }
): Promise<T> {
  const maxAttempts = HEAD_ELECTION_RETRY_BACKOFFS_MS.length + 1;
  let lastMessage = '';
  for (let i = 0; i < maxAttempts; i++) {
    try {
      return await attempt();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (!isSourceChainHeadMovedError(message)) throw error;
      lastMessage = message;
      if (i === maxAttempts - 1) break;
      const base = HEAD_ELECTION_RETRY_BACKOFFS_MS[i];
      // eslint-disable-next-line sonarjs/pseudo-random -- backoff jitter, not security
      const jitter = Math.floor(base * 0.25 * Math.random());
      console.warn(`${label}: source chain head moved, retrying (attempt ${i + 2}/${maxAttempts})`);
      await sleep(base + jitter);
    }
  }
  const detail = /Bundle head:.*$/s.exec(lastMessage)?.[0] ?? lastMessage;
  throw new Error(
    `${label}: gave up after ${maxAttempts} attempts against a moving source chain head — ${detail}`
  );
}

/**
 * Connect to one household-mesh conductor and return its `content_store` rail.
 *
 * Lifted verbatim (behaviour-for-behaviour) from
 * `scripts/carried-election-mesh-proof.ts`'s local `conductor()`: connect admin,
 * find the `elohim` app (falling back to the first installed app), take the
 * `lamad` role's provisioned cell, authorize signing credentials for it, then
 * open an app websocket with an app-authentication token.
 *
 * @throws if no app is installed, or the app has no provisioned `lamad` cell —
 * both of which mean the mesh is not up in the shape this fixture needs, and
 * are far more legible as a thrown message than as a later undefined-cell TypeError.
 */
export async function connectConductor(
  adminPort: number,
  appPort: number
): Promise<CarriedElectionRail> {
  const wsClientOptions = { origin: MESH_APP_ID };
  const admin = await AdminWebsocket.connect({
    url: new URL(`ws://127.0.0.1:${adminPort}`),
    wsClientOptions,
  });
  const apps = await admin.listApps({});
  const app = apps.find(a => a.installed_app_id === MESH_APP_ID) ?? apps[0];
  if (!app) {
    throw new Error(
      `no installed app on conductor admin port ${adminPort} — is the household mesh up (just mesh start)?`
    );
  }
  const cells = new Map<string, CellId>();
  for (const [role, infos] of Object.entries(app.cell_info)) {
    for (const info of infos as { type?: string; value?: { cell_id?: CellId } }[]) {
      if (info.type === 'provisioned' && info.value?.cell_id) cells.set(role, info.value.cell_id);
    }
  }
  const cell = cells.get(CONTENT_STORE_ROLE);
  if (!cell) {
    throw new Error(
      `app "${app.installed_app_id}" on admin port ${adminPort} has no provisioned "${CONTENT_STORE_ROLE}" cell ` +
        `(roles seen: ${[...cells.keys()].join(', ') || 'none'})`
    );
  }
  await authorizeSigningCredentialsWithRetry(cell, async candidate => {
    await admin.authorizeSigningCredentials(candidate);
  });
  const appWs = await AppWebsocket.connect({
    url: new URL(`ws://127.0.0.1:${appPort}`),
    token: (await admin.issueAppAuthenticationToken({ installed_app_id: app.installed_app_id }))
      .token,
    wsClientOptions,
  });
  const broad = getSigningCredentials(cell);
  return {
    call: async (fnName: string, payload: unknown) =>
      appWs.callZome({
        cell_id: cell,
        zome_name: CONTENT_STORE_ZOME,
        fn_name: fnName,
        payload,
      }),
    callMandated: async (fnName: string, payload: unknown, scope: MandateScope) => {
      const mandated = await mintMandatedCredentials(admin, cell, scope);
      // callZome signs synchronously before its first await, so the process-global
      // credential can be restored the moment the request is issued.
      setSigningCredentials(cell, mandated);
      const pending = appWs.callZome({
        cell_id: cell,
        zome_name: CONTENT_STORE_ZOME,
        fn_name: fnName,
        payload,
      });
      if (broad) setSigningCredentials(cell, broad);
      return pending;
    },
    agent: encodeHashToBase64(cell[1]),
    close: async () => {
      await closeTransport(appWs.client);
      await closeTransport(admin.client);
    },
  };
}

/**
 * Best-effort transport close.
 *
 * `@holochain/client` 0.20's `AppClientTransport` (and the admin client's
 * transport) do NOT declare `close()` on their public interface, even though the
 * websocket implementations behind them have one — the original mesh proof
 * side-stepped this entirely by ending in `process.exit`. A cucumber world
 * cannot: a left-open websocket keeps the node process alive past the run. So
 * the closer is duck-typed and never throws — a transport that cannot be closed
 * is a cleanup nuisance, never a reason to fail a scenario that already passed.
 */
export async function closeTransport(transport: unknown): Promise<void> {
  const closer = (transport as { close?: () => unknown }).close;
  if (typeof closer !== 'function') return;
  try {
    await closer.call(transport);
  } catch {
    // Already closed, or a transport without a real socket. Nothing to do.
  }
}

// ---------------------------------------------------------------------------
// Staging: author a revision and declare it as this peer's head
// ---------------------------------------------------------------------------

export interface AuthorDeclareOptions {
  /** Storage base URL for the peer that authors (e.g. `http://localhost:8090`). */
  storageUrl: string;
  /** The EPR id both peers will disagree about. */
  id: string;
  /** The revision body this peer authors. */
  body: string;
  /** The authoring agent's base64 key — presented as `X-Agent-Cid` on the declaration. */
  agent: string;
  /** Human-readable title for the created row. */
  title?: string;
  /** Description for the created row. */
  description?: string;
  /**
   * Does this call OWN the page — may it plant this peer's own root for it?
   *
   * `true` (the divergence vehicle, and the 2026-08-31 proof's shape): always bulk-create,
   * because each peer must hold its OWN chain entry for the id before it can author a
   * revision of it. MEASURED 2026-09-05: skipping the create when a row is merely PRESENT
   * is wrong — once the first peer's create gossips, the second peer PROJECTS a row it has
   * no local entry for, and the zome refuses the update with "Content with id '…'".
   * Presence of a row is not possession of a root.
   *
   * `false` (default): never create, and refuse outright if the row is unanchored. This is
   * the safety posture for content the run does NOT own — see the guard below.
   */
  ensureLocalRoot?: boolean;
}

/**
 * Author a revision of `id` on one peer and DECLARE it as that peer's head.
 *
 * Three calls, in the order the proof made them:
 *   1. `POST /db/content/bulk`  — create the row, ONLY when this peer does not
 *      already hold it (see the note below).
 *   2. `PATCH /db/content/{id}` — author the revision; the answer's
 *      `dhtAnchorHash` is the new notarized action this peer's chain now holds.
 *   3. `POST /db/content/{id}/head` — declare that action as this peer's head, but ONLY for a
 *      row this call created. On a pre-existing row the conductor-routed PATCH has already
 *      declared, and the notary would (correctly) refuse this fixture as a non-author; see the
 *      branch's own comment.
 *
 * ### Why the create is conditional, and why staging is non-destructive
 *
 * The proof staged on a fresh per-run id, so its unconditional bulk create was
 * harmless. The federation-deploy scenario stages on a REAL, seeded EPR
 * (`elohim-host-landing`) — the page a visitor actually lands on — and a bulk
 * create there would overwrite the row's title, description, contentType and
 * contentFormat with this fixture's own. So the row is probed first and created
 * only when absent; both call sites keep one code path.
 *
 * What the PATCH then does to an ALREADY-ANCHORED row is exactly what this
 * fixture wants and nothing more (traced in elohim-storage 2026-09-05):
 * `reach` being present routes the update through the conductor, which calls
 * `update_entry` and therefore mints a NEW notarized action on this peer's
 * chain every time — the divergence. `content_body` is not a field of the
 * anchored-row update input at all, so the page's BYTES are unchanged;
 * `blob_cid` is rewritten to its existing value and `server_blob_cid` is
 * never touched, so neither blob pointer moves. `reach` is read back from the
 * row and re-sent unchanged rather than forced, so the row's audience is not
 * silently widened by a test fixture.
 *
 * All three calls are STAGING writes: they exist to create the disagreement the
 * scenario then asks the substrate to heal on its own. Each is recorded in the
 * write ledger (see the module doc) so the WHEN phase can prove it added none.
 *
 * @returns the declared head action hash.
 */
export async function authorDeclare(opts: AuthorDeclareOptions): Promise<string> {
  const { storageUrl, id, body, agent } = opts;

  const existing = await fetch(`${storageUrl}/db/content/${id}`);
  const existingRow = existing.ok
    ? ((await existing.json().catch(() => null)) as {
        reach?: string;
        dhtAnchorHash?: string | null;
      } | null)
    : null;

  const ensureLocalRoot = opts.ensureLocalRoot === true;

  // THE GUARD THAT MAKES THE NON-DESTRUCTIVE CLAIM TRUE (see this function's doc).
  // `ContentService::update_via_conductor` branches on `dht_anchor_hash.is_none()`
  // (elohim-storage/src/services/content_service.rs ~:384). Only the ELSE arm is the
  // bytes-preserving update this fixture relies on; the `is_none()` arm BOOTSTRAPS —
  // it publishes `content: view.content_body`, i.e. this fixture's staging text would
  // become the page's actual body. On the landing EPR that is a defacement, not a test.
  // So an existing row with no live anchor is refused by name rather than staged.
  if (!ensureLocalRoot && existingRow && !existingRow.dhtAnchorHash) {
    throw new Error(
      `refusing to stage on "${id}" at ${storageUrl}: the row exists but its dhtAnchorHash is ` +
        `${JSON.stringify(existingRow.dhtAnchorHash)}. An unanchored row takes elohim-storage's ` +
        `BOOTSTRAP arm, which publishes the fixture's contentBody as the page's real body. ` +
        `Wait for the row to anchor (or stage on an id this run owns) — never let a fixture ` +
        `overwrite a served page.`
    );
  }

  if (ensureLocalRoot || !existingRow) {
    recordStagingWrite('POST', `${storageUrl}/db/content/bulk`);
    const bulk = await fetch(`${storageUrl}/db/content/bulk`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-schema-version': '1' },
      body: JSON.stringify([
        {
          id,
          title: opts.title ?? `Carried election staging (${storageUrl})`,
          description: opts.description ?? 'carried-election divergence fixture',
          contentType: 'concept',
          contentFormat: 'markdown',
          content: body,
          reach: 'commons',
        },
      ]),
    });
    if (!bulk.ok) {
      throw new Error(`bulk create on ${storageUrl}: ${bulk.status} ${await bulk.text()}`);
    }
  }

  // `reach` must be PRESENT for the update to route through the conductor (and
  // so mint a new action); it is deliberately the row's own current value when
  // the row already existed.
  const reach = existingRow?.reach ?? 'commons';
  recordStagingWrite('PATCH', `${storageUrl}/db/content/${id}`);
  const patch = await fetch(`${storageUrl}/db/content/${id}`, {
    method: 'PATCH',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ contentBody: body, reach }),
  });
  const anchor = anchorFromPatch(await patch.text(), storageUrl, id);
  // A revision that did not move the anchor is not a revision — the divergence this
  // fixture exists to stage would be imaginary, and every assertion downstream vacuous.
  if (!ensureLocalRoot && existingRow?.dhtAnchorHash && anchor === existingRow.dhtAnchorHash) {
    throw new Error(
      `PATCH on ${storageUrl} left "${id}" at the same anchor ${anchor} — no new action was ` +
        `notarized, so there is no revision to declare and no divergence to heal`
    );
  }

  // WHO DECLARES, AND WHY THIS BRANCHES (measured 2026-09-05 on the household mesh).
  //
  // For a row this call CREATED, the explicit declaration POST is what declares: the
  // bootstrap write leaves no prior canonical head, and the authoring agent is the author,
  // so the notary accepts. That is the 2026-08-31 proof's path and it is unchanged.
  //
  // For a row that ALREADY EXISTED, the POST is both unnecessary and wrong to attempt.
  // Unnecessary: the PATCH above routes through the conductor and
  // `upsert_with_anchor(.., HeadElection::Declare)` already sets `declared_head_action_hash`
  // to the new action (the PATCH handler passes `Declare`), so the head has moved by the
  // time we get here. Wrong to attempt: `POST /db/content/{id}/head` gates on the CANONICAL
  // head's author, which for seeded content is whoever seeded it — not this peer's conductor
  // agent — so the notary correctly answers 403 "caller is not the author of this content".
  // A fixture must not need to impersonate an author to stage; it reads back instead.
  if (ensureLocalRoot || !existingRow) {
    recordStagingWrite('POST', `${storageUrl}/db/content/${id}/head`);
    const head = await fetch(`${storageUrl}/db/content/${id}/head`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'X-Agent-Cid': agent },
      body: JSON.stringify({ headActionHash: anchor }),
    });
    if (!head.ok) {
      throw new Error(`declare on ${storageUrl}: ${head.status} ${await head.text()}`);
    }
    return anchor;
  }

  const declared = await servedHead(storageUrl, id);
  if (declared !== anchor) {
    throw new Error(
      `${storageUrl} did not declare the new revision of "${id}": the PATCH minted ${anchor} but ` +
        `GET /db/content/${id}/head still answers ${declared ?? 'nothing'}. The conductor-routed ` +
        `update is supposed to declare as it anchors; without that this peer has no head to disagree with.`
    );
  }
  return anchor;
}

/**
 * The new notarized action hash out of a PATCH answer, or a legible throw.
 *
 * Split out of {@link authorDeclare} only to keep that function under the cognitive-complexity
 * bound; it is one concern — "did this peer plant a revision, and if not, why not".
 */
function anchorFromPatch(patchText: string, storageUrl: string, id: string): string {
  let patched: { dhtAnchorHash?: string } = {};
  try {
    patched = JSON.parse(patchText) as { dhtAnchorHash?: string };
  } catch {
    /* fall through to the no-anchor error, which prints the raw body */
  }
  if (patched.dhtAnchorHash) return patched.dhtAnchorHash;
  // The one failure worth naming, because it reads as a bug and is not one: the DHT has
  // already learned this id from the OTHER peer, so this peer's conductor refuses to plant
  // a second root for it. That is the gossip race the divergence is born of — lost, not broken.
  if (patchText.includes('already exists')) {
    throw new Error(
      `${storageUrl} lost the root-planting race for "${id}": its conductor refuses a second ` +
        `root because the id had already gossiped in ("already exists. Use update_content"). ` +
        `Two independently-rooted entries for one id can only be staged while neither create ` +
        `has reached the other peer — stage both peers CONCURRENTLY, or use a fresh id.`
    );
  }
  throw new Error(`no dhtAnchorHash after PATCH on ${storageUrl}: ${patchText.slice(0, 400)}`);
}

/**
 * READ what one peer currently serves as the head of `id`.
 * `null` when the surface answers non-2xx or carries no `headActionHash` — the
 * caller decides whether that is "not yet" or "broken". Never a staging write.
 */
export async function servedHead(storageUrl: string, id: string): Promise<string | null> {
  const r = await fetch(`${storageUrl}/db/content/${id}/head`);
  if (!r.ok) return null;
  const j = (await r.json().catch(() => null)) as { headActionHash?: string } | null;
  return j?.headActionHash ?? null;
}

// ---------------------------------------------------------------------------
// Carried-election evidence
// ---------------------------------------------------------------------------

/** What `get_canonical_election_evidence` answers on the declaring peer. */
export interface CanonicalElectionEvidence {
  /** The winning declaration LINK's own signed Record, as raw bytes. */
  link_record?: Uint8Array;
  election?: {
    winner_target?: string;
    canonical_earned?: boolean;
    [key: string]: unknown;
  };
  [key: string]: unknown;
}

/** What `verify_carried_election` answers on the RECEIVING peer, re-derived in wasm. */
export interface VerifiedCarriedElection {
  winner_target?: string;
  canonical_earned?: boolean;
  canonical_declared_at?: unknown;
  [key: string]: unknown;
}

/**
 * Declare an EARNED canonical head on this peer's own conductor.
 *
 * This AUTHORS — `declare_earned_canonical_head` writes a declaration link to the
 * peer's chain — so it belongs in the write ledger exactly as much as the HTTP
 * staging calls do. It is recorded with `method: 'zome'` and the
 * `<zome>.<fn>` target, which is what makes the ledger's "covers every mutating
 * call the fixture can make" claim true rather than approximately true.
 *
 * The call is wrapped in {@link retryOnSourceChainHeadMoved}: this peer's
 * storage-driven reconciliation/adoption can move Matthew's source chain head
 * between this function's read of the candidate and its own commit, and
 * Holochain's documented client behaviour for that exact race is to retry —
 * see `retryOnSourceChainHeadMoved`'s doc for why replaying the same call is
 * safe.
 */
export async function declareEarnedCanonicalHead(
  rail: CarriedElectionRail,
  id: string,
  headActionHash: string
): Promise<{ canonical?: boolean } | null> {
  return retryOnSourceChainHeadMoved(`declareEarnedCanonicalHead(${id})`, async () => {
    recordStagingWrite('zome', `${CONTENT_STORE_ZOME}.declare_earned_canonical_head`);
    const payload = {
      id,
      head_action_hash: headActionHash,
      carried_record: null,
      adopt_before_author: false,
      delegation: null,
    };
    const binding = householdDeviceBinding();
    if (rail.callMandated && !binding) throw new Error(missingDeviceBindingMessage());
    if (!rail.callMandated || !binding) {
      return (await rail.call('declare_earned_canonical_head', payload)) as {
        canonical?: boolean;
      } | null;
    }
    // Since 2026-10-01 (e9e0b3b63, "constrain FCT publication to witnessed device authority")
    // the zome's invocation::authorize_at refuses the unscoped all-functions grant that
    // connectConductor mints: it admits only the cell's own chain author or an Assigned,
    // function-Listed RemoteAgent grant tagged with an InvocationMandate naming this exact
    // {id, root}, the cell agent as issuer and delegate, and a notarized device binding.
    // So each declaration mints its own grant (subject = the id's canonical root, found via the
    // unscoped, ungated get_content_lineage read) and presents the household binding persisted
    // by scripts/household-device-ceremony.ts (2026-10-08). connectConductor's unscoped
    // credential keeps serving every ungated call.
    const lineage = (await rail.call('get_content_lineage', {
      action_hash: decodeHashFromBase64(headActionHash),
      local: false,
    })) as { root_action_hash: Uint8Array };
    return (await rail.callMandated('declare_earned_canonical_head', payload, {
      operation: 'declare_earned_canonical_head',
      subjects: [{ id, root: encodeHashToBase64(new Uint8Array(lineage.root_action_hash)) }],
      binding,
    })) as { canonical?: boolean } | null;
  });
}

/**
 * Ask the declaring peer's conductor for the winning declaration link's signed
 * Record. A read, not a write — nothing is authored by asking.
 */
export async function canonicalElectionEvidence(
  rail: CarriedElectionRail,
  id: string
): Promise<CanonicalElectionEvidence> {
  return (await rail.call('get_canonical_election_evidence', id)) as CanonicalElectionEvidence;
}

/**
 * Re-derive a carried election IN WASM on the receiving peer's own conductor:
 * the link's bytes must hash to the address they claim, the author's signature
 * must verify, the link must bind to this EPR's anchor, and the tier must parse.
 * Throws (from the conductor) when any of those fail — which is exactly what the
 * scenario's anti-regression line asserts.
 */
export async function verifyCarriedElection(
  rail: CarriedElectionRail,
  id: string,
  linkRecord: Uint8Array
): Promise<VerifiedCarriedElection> {
  return (await rail.call('verify_carried_election', {
    id,
    link_record: linkRecord,
  })) as VerifiedCarriedElection;
}

/**
 * Flip one byte near the end of a signed link record.
 *
 * The proof's own tamper: `tampered[len - 5] ^= 0xff`. Kept identical so the
 * anti-regression assertion in the feature exercises the SAME refusal the
 * 2026-08-31 proof measured, not a new one whose refusal path is unmeasured.
 */
export function tamperLinkRecord(linkRecord: Uint8Array): Uint8Array {
  const tampered = new Uint8Array(linkRecord);
  tampered[tampered.length - 5] ^= 0xff;
  return tampered;
}
