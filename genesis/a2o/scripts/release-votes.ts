/**
 * Counts the soak attestations that qualify a release, from one conductor read.
 *
 * This is the wire mirror of `judge` and `classify` in
 * `elohim-storage/src/services/release_attestation.rs` and of `newest` in
 * `release_attestation/revocation.rs`. Both sides run the cases of
 * `release_attestation/vote_cases.json`. `release-ceremony.ts` and
 * `release-attestation-probe.ts` both use this file, so that they cannot disagree.
 *
 * The read is `content_store::get_proven_attestations_for_subject`. It returns
 * the content of each attestation whose named issuer created and then linked it. Nothing
 * is read back by content id: `get_content_by_id` answers with the newest link by any
 * agent, so a forged pass that names an issuer would stand in for the issuer's
 * own report.
 *
 * The newest report of an issuer is its vote. A vote that cannot be told is pending:
 * neither an approval nor a failure. It is counted as unresolved.
 *
 * The count is what one conductor holds at this moment. A later failing report or
 * a revocation lowers it only after it has arrived there. One read follows a limited
 * number of links, and other agents' links use up the same room: an entry left out is
 * counted as unresolved. When the lookup of the links fails or runs out of time, the call
 * fails and there is no count at all. A slow peer can cause that, and so can many links on
 * the release, which any agent can add.
 */

/** The generated attestation kind that release soak evidence rides. */
export const RIDDEN_ATTESTATION_KIND = 'attestation:device-health';
/** The `metadata_json.proof_evidence.kind` of a release soak report. */
export const SOAK_DISCRIMINATOR = 'release-soak';
/** How an older coordinator titled a revocation that it stored without its block. */
const OLD_REVOCATION_TITLE = 'Revocation: ';
/** How it began the description of such a revocation. */
const OLD_REVOCATION_DESCRIPTION = 'Revoked: ';
/** What it never wrote into the metadata of a revocation. */
const OTHER_TERMS = ['expires_at', 'parent_governance_action_cid', 'vote_value'];

/** `content_store::attestation::ProvenAttestation`. */
export interface ProvenAttestation {
  cid: string;
  content_id: string;
  attestation_kind: string;
  issuer_cid: string;
  title: string;
  description: string;
  metadata_json: string;
  /** The place on the issuer's own chain. It orders one issuer's attestations only. */
  issued_seq: number;
  /** The issuer deleted it. It is sent because an older one must not count instead. */
  withdrawn: boolean;
  /** The issuer's own acts leave open that it reported something later. */
  newer_unread: boolean;
}

/** `content_store::attestation::ProvenAttestations`. */
export interface ProvenAttestations {
  attestations: ProvenAttestation[];
  /** The other linked entries, each once: not proven here as reported by their issuer. */
  unproven: number;
}

export type Verdict =
  | { v: 'qualifies'; agent: string; archetype: string }
  | { v: 'excluded'; agent: string }
  | { v: 'failed'; agent: string }
  | { v: 'provenance-mismatch'; agent: string }
  | { v: 'unresolved'; why: string }
  | { v: 'not-release-evidence' };

export interface ReleaseVotes {
  /** Entries linked to the release, proven or not. */
  linkedCount: number;
  qualifying: number;
  /** Two units: one for each issuer with a verdict, and one for each unproven entry. */
  total: number;
  builderExcluded: number;
  failed: number;
  provenanceMismatched: number;
  /** Two units, as in `total`: issuers whose vote is pending, and unproven entries. */
  unresolved: number;
  byArchetype: Record<string, number>;
}

/**
 * A count with nobody excluded. It has no `qualifying`, so nothing that decides on a
 * count can take it for one.
 */
export interface UnfilteredCount {
  diagnosticOnly: true;
  linkedCount: number;
  /** Issuers whose newest report passed, the builder of the release included. */
  passingWithBuilder: number;
  failed: number;
  provenanceMismatched: number;
  unresolved: number;
  /** Why votes are missing, each reason once. */
  whyUnresolved: string[];
  byArchetype: Record<string, number>;
}

/** Calls one `content_store` function on one conductor. */
export type ZomeCall = (fnName: string, payload: unknown) => Promise<unknown>;

/** The coordinator's deterministic content id (content_store/src/attestation.rs). */
export function attestationContentId(kind: string, issuer: string, subject: string): string {
  return `attest-${kind}-${issuer}-${subject}`;
}

/**
 * What an entry that revokes, or may revoke, says about it. `cid` is what its block names,
 * or `null` when the block is malformed. `ambiguous` has no block and the shape that an
 * older coordinator gave a revocation: an ordinary report can have that shape too.
 */
type Revocation = { cid: string | null } | { ambiguous: true };

interface Entry {
  row: ProvenAttestation;
  ownId: boolean;
  subjectCid: string | null;
  releaseCid: string | null;
  discriminator: string | null;
  outcome: string | null;
  archetype: string | null;
  /** Whole seconds of the reported window. `null` when an end is missing or is no time. */
  windowSecs: number | null;
  revocation: Revocation | null;
}

function field(value: unknown, key: string): unknown {
  return typeof value === 'object' && value !== null
    ? (value as Record<string, unknown>)[key]
    : undefined;
}

function text(value: unknown, key: string): string | null {
  const found = field(value, key);
  return typeof found === 'string' ? found : null;
}

function readRevocation(metadata: unknown, row: ProvenAttestation): Revocation | null {
  const block = field(metadata, 'revocation');
  // A null block is a malformed one, not a missing one.
  if (block !== undefined) return { cid: text(block, 'supersedes_cid') };
  const hasOldShape =
    row.title.startsWith(OLD_REVOCATION_TITLE) &&
    row.description.startsWith(OLD_REVOCATION_DESCRIPTION) &&
    OTHER_TERMS.every(term => (field(metadata, term) ?? null) === null);
  return hasOldShape ? { ambiguous: true } : null;
}

/**
 * The longest that a peer watches a release before it reports: a day. The same number as
 * `MAX_SOAK_WAIT_SECS` of elohim-storage.
 */
export const MAX_WAIT_SECS = 24 * 60 * 60;

/**
 * The Unix second of a time written as `2026-09-01T10:00:00Z`, which is how the observer
 * writes it. Any other form is `null`: see `whole_second` of the storage reader.
 */
function wholeSecond(written: string | null): number | null {
  if (written?.length !== '2026-09-01T10:00:00Z'.length) return null;
  const millis = Date.parse(written);
  if (Number.isNaN(millis)) return null;
  return new Date(millis).toISOString().replace('.000Z', 'Z') === written ? millis / 1000 : null;
}

function readWindow(window: unknown): number | null {
  const start = wholeSecond(text(window, 'start'));
  const end = wholeSecond(text(window, 'end'));
  return start === null || end === null ? null : end - start;
}

function readEntry(row: ProvenAttestation, releaseCid: string): Entry {
  let metadata: unknown = null;
  try {
    metadata = JSON.parse(row.metadata_json);
  } catch {
    // It names no subject and no release, so it is reported as unresolved.
  }
  const proof = field(metadata, 'proof_evidence');
  return {
    row,
    ownId:
      row.content_id === attestationContentId(RIDDEN_ATTESTATION_KIND, row.issuer_cid, releaseCid),
    subjectCid: text(metadata, 'subject_cid'),
    releaseCid: text(proof, 'releaseCid'),
    discriminator: text(proof, 'kind'),
    outcome: text(proof, 'outcome'),
    archetype: text(proof, 'deviceArchetype'),
    windowSecs: readWindow(field(proof, 'soakWindow')),
    revocation: readRevocation(metadata, row),
  };
}

type Newest = { entry: Entry } | { withdrawn: true } | { pending: string };

/**
 * What the newest of one issuer's candidates is worth. When the issuer withdrew it, an
 * earlier one never takes its place.
 *
 * A revocation applies to what the issuer made at or before it. What it made later, the
 * same entry included, is a new report. A withdrawn revocation still revokes.
 */
function newestOf(own: Entry[], isCandidate: (entry: Entry) => boolean): Newest | undefined {
  const candidates = own.filter(entry => {
    if (entry.revocation === null) return isCandidate(entry);
    // It may be a report, so an earlier one never speaks in its place.
    return 'ambiguous' in entry.revocation;
  });
  const newest = newestPlace(candidates);
  if (newest === undefined) return undefined;
  const { issued_seq: place, cid, newer_unread, withdrawn } = newest.row;
  if (candidates.some(({ row }) => row.issued_seq === place && row.cid !== cid))
    return { pending: 'two entries are at one place on its chain' };
  if (newest.revocation !== null)
    return { pending: 'its newest entry may be a report or an old revocation' };
  if (newer_unread) return { pending: 'it may have a later attestation that was not read' };
  const revoked = own
    .filter(entry => entry.row.issued_seq >= place)
    .flatMap(({ revocation }) =>
      revocation !== null && 'cid' in revocation ? [revocation.cid] : []
    );
  if (withdrawn || revoked.includes(cid)) return { withdrawn: true };
  const known = new Set<string | null>(own.map(entry => entry.row.cid));
  if (revoked.some(target => !known.has(target)))
    return { pending: 'it later revoked something that is not known here' };
  return { entry: newest };
}

function newestPlace(entries: Entry[]): Entry | undefined {
  return [...entries].sort((a, b) => b.row.issued_seq - a.row.issued_seq).at(0);
}

/** The verdict on one issuer: its newest soak report decides. A revocation counts under any id. */
function judgeIssuer(
  agent: string,
  entries: Entry[],
  releaseCid: string,
  builderAgent: string | null,
  soakSecs: number
): Verdict | undefined {
  if (!entries.some(entry => entry.ownId)) {
    // A re-authored copy speaks only when the issuer has nothing under its own id.
    const copy = newestPlace(entries.filter(entry => !entry.row.withdrawn));
    return copy && classify(copy, releaseCid, builderAgent, soakSecs);
  }
  // One that names no release, or another, still decides: classify calls it unresolved.
  const isReport = (entry: Entry) => entry.ownId && entry.discriminator === SOAK_DISCRIMINATOR;
  const newest = newestOf(entries, isReport) ?? newestOf(entries, entry => entry.ownId);
  if (newest === undefined || 'withdrawn' in newest) return undefined;
  if ('entry' in newest) return classify(newest.entry, releaseCid, builderAgent, soakSecs);
  if (agent === builderAgent) return { v: 'excluded', agent };
  return { v: 'unresolved', why: `the vote of ${agent} is pending: ${newest.pending}` };
}

function classify(
  entry: Entry,
  releaseCid: string,
  builderAgent: string | null,
  soakSecs: number
): Verdict {
  const agent = entry.row.issuer_cid;
  if (!entry.ownId) return { v: 'provenance-mismatch', agent };
  if (entry.subjectCid !== releaseCid || entry.releaseCid !== releaseCid)
    return { v: 'unresolved', why: `${entry.row.cid} is not about this release` };
  if (entry.discriminator !== SOAK_DISCRIMINATOR || entry.revocation !== null)
    return { v: 'not-release-evidence' };
  if (agent === builderAgent) return { v: 'excluded', agent };
  if (entry.outcome === 'fail') return { v: 'failed', agent };
  if (entry.outcome !== 'pass')
    return { v: 'unresolved', why: `${entry.row.cid} has no known outcome` };
  // The issuer wrote both times: this finds a report made too early, not a false one.
  const asked = Math.min(soakSecs, MAX_WAIT_SECS);
  if (asked > 0 && (entry.windowSecs === null || entry.windowSecs < asked))
    return {
      v: 'unresolved',
      why: `the report of ${agent} does not show ${asked} s of waiting`,
    };
  return { v: 'qualifies', agent, archetype: entry.archetype ?? 'unknown' };
}

/** At most one verdict per issuer, and one for each linked entry that is not proven. */
export function judge(
  read: ProvenAttestations,
  releaseCid: string,
  builderAgent: string | null,
  soakSecs: number
): Verdict[] {
  const byIssuer = new Map<string, Entry[]>();
  for (const row of read.attestations) {
    if (row.attestation_kind !== RIDDEN_ATTESTATION_KIND) continue;
    const entries = byIssuer.get(row.issuer_cid) ?? [];
    entries.push(readEntry(row, releaseCid));
    byIssuer.set(row.issuer_cid, entries);
  }
  const verdicts: Verdict[] = [];
  for (const [agent, entries] of byIssuer) {
    const verdict = judgeIssuer(agent, entries, releaseCid, builderAgent, soakSecs);
    if (verdict) verdicts.push(verdict);
  }
  for (let i = 0; i < read.unproven; i++)
    verdicts.push({
      v: 'unresolved',
      why: 'its named issuer is not proven to have reported it on this conductor',
    });
  return verdicts;
}

/** Adds the verdicts up. One issuer has one verdict, so it is one voice. */
export function countVotes(read: ProvenAttestations, verdicts: Verdict[]): ReleaseVotes {
  const count = (kind: Verdict['v']) => verdicts.filter(verdict => verdict.v === kind).length;
  // A Map, because an archetype may have the name of an object's own members.
  const byArchetype = new Map<string, number>();
  for (const verdict of verdicts) {
    if (verdict.v !== 'qualifies') continue;
    byArchetype.set(verdict.archetype, (byArchetype.get(verdict.archetype) ?? 0) + 1);
  }
  return {
    linkedCount: read.attestations.length + read.unproven,
    qualifying: count('qualifies'),
    total: verdicts.length - count('not-release-evidence'),
    builderExcluded: count('excluded'),
    failed: count('failed'),
    provenanceMismatched: count('provenance-mismatch'),
    unresolved: count('unresolved'),
    byArchetype: Object.fromEntries(byArchetype),
  };
}

/** Why votes are missing from the count, each reason once. */
export function whyUnresolved(verdicts: Verdict[]): string[] {
  const reasons = verdicts.flatMap(verdict => (verdict.v === 'unresolved' ? [verdict.why] : []));
  return [...new Set(reasons)];
}

const READ_FUNCTION = 'get_proven_attestations_for_subject';

const isCount = (value: unknown) =>
  Number.isInteger(value) && Number(value) >= 0 && Number(value) <= 0xffffffff;
const isText = (value: unknown) => typeof value === 'string';
const isFlag = (value: unknown) => typeof value === 'boolean';

const ROW_FIELDS: Record<keyof ProvenAttestation, (value: unknown) => boolean> = {
  cid: isText,
  content_id: isText,
  attestation_kind: isText,
  issuer_cid: isText,
  title: isText,
  description: isText,
  metadata_json: isText,
  issued_seq: isCount,
  withdrawn: isFlag,
  newer_unread: isFlag,
};

/**
 * Checks every field of an answer. An older coordinator leaves out fields that a vote
 * depends on, and a missing one must not read as "not withdrawn".
 */
function checkedAnswer(answer: unknown): ProvenAttestations {
  const refuse = (what: string): never => {
    throw new Error(
      `the answer of ${READ_FUNCTION} cannot be counted: ${what} is missing or has another type. ` +
        'The coordinator on this conductor may be of another version.'
    );
  };
  const rows = field(answer, 'attestations');
  if (!Array.isArray(rows)) return refuse('attestations');
  if (!isCount(field(answer, 'unproven'))) return refuse('unproven');
  for (const [i, row] of rows.entries())
    for (const [name, fits] of Object.entries(ROW_FIELDS))
      if (!fits(field(row, name))) return refuse(`attestations[${i}].${name}`);
  return answer as ProvenAttestations;
}

async function readProven(call: ZomeCall, releaseCid: string): Promise<ProvenAttestations> {
  return checkedAnswer(await call(READ_FUNCTION, releaseCid));
}

/**
 * Reads and counts through one conductor. The builder's own report never counts (C1),
 * so a count without the builder is refused.
 *
 * `builderAgent` is the caller's word. Nothing here checks it against the signed release,
 * so a wrong name leaves out the wrong agent. The count is no approval: only the count of
 * elohim-storage, which reads the builder from the signed release, approves.
 *
 * `soakSecs` is the caller's word too: the wait that the release asks for. A passing
 * report that does not show it is unresolved. 0 looks at no window, and more than
 * `MAX_WAIT_SECS` counts as that.
 *
 * A conductor on an older coordinator lacks the function. The call then fails and
 * so does this: a count from the older, unproven read would be no evidence.
 */
export async function countQualifying(
  call: ZomeCall,
  releaseCid: string,
  builderAgent: string,
  soakSecs: number
): Promise<{ votes: ReleaseVotes; verdicts: Verdict[] }> {
  // A caller in JavaScript can pass anything.
  const named: unknown = builderAgent;
  if (typeof named !== 'string' || named.trim() === '')
    throw new Error('this count needs the builder of the release');
  if (!Number.isSafeInteger(soakSecs) || soakSecs < 0)
    throw new Error('this count needs the wait of the release in whole seconds');
  const read = await readProven(call, releaseCid);
  const verdicts = judge(read, releaseCid, builderAgent, soakSecs);
  return { votes: countVotes(read, verdicts), verdicts };
}

/**
 * Reads through one conductor and counts with nobody excluded and no wait checked. It
 * decides nothing.
 */
export async function countUnfiltered(
  call: ZomeCall,
  releaseCid: string
): Promise<UnfilteredCount> {
  const read = await readProven(call, releaseCid);
  const verdicts = judge(read, releaseCid, null, 0);
  const votes = countVotes(read, verdicts);
  return {
    diagnosticOnly: true,
    linkedCount: votes.linkedCount,
    passingWithBuilder: votes.qualifying,
    failed: votes.failed,
    provenanceMismatched: votes.provenanceMismatched,
    unresolved: votes.unresolved,
    whyUnresolved: whyUnresolved(verdicts),
    byArchetype: votes.byArchetype,
  };
}
