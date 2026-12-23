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
 * The count is what one conductor holds at this moment. A later failing report or
 * a revocation lowers it only after it has arrived there. One read follows a limited
 * number of links, and other agents' links use up the same room: an entry left out is
 * counted as unresolved. When the lookup of the links fails or runs out of time, the call
 * fails and there is no count at all. A slow peer can cause that, and so can many links on
 * the release, which any agent can add.
 */

import { isDeepStrictEqual } from 'node:util';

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
  /** Two units, as in `total`: issuers whose vote cannot be told, and unproven entries. */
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
  byArchetype: Record<string, number>;
}

/** Calls one `content_store` function on one conductor. */
export type ZomeCall = (fnName: string, payload: unknown) => Promise<unknown>;

/** The coordinator's deterministic content id (content_store/src/attestation.rs). */
export function attestationContentId(kind: string, issuer: string, subject: string): string {
  return `attest-${kind}-${issuer}-${subject}`;
}

type Revocation = { cid: string | null } | { title: string };

interface Entry {
  row: ProvenAttestation;
  ownId: boolean;
  subjectCid: string | null;
  releaseCid: string | null;
  discriminator: string | null;
  outcome: string | null;
  archetype: string | null;
  /**
   * What an older coordinator copied into a revocation. JSON.parse reads 1 and 1.0 as one
   * number, and also some whole numbers above 2^53; the storage reader tells them apart.
   * Where only that tells two reports of one issuer apart, an old revocation can be
   * unresolved here and clear there.
   */
  evidence: unknown[];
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
  const block = field(metadata, 'revocation') ?? null;
  if (block !== null) return { cid: text(block, 'supersedes_cid') };
  const hasOldShape =
    row.title.startsWith(OLD_REVOCATION_TITLE) &&
    row.description.startsWith(OLD_REVOCATION_DESCRIPTION) &&
    OTHER_TERMS.every(term => (field(metadata, term) ?? null) === null);
  return hasOldShape ? { title: row.title.slice(OLD_REVOCATION_TITLE.length) } : null;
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
    evidence: [proof ?? null, field(field(metadata, 'evidence_json'), 'summary_metric') ?? null],
    revocation: readRevocation(metadata, row),
  };
}

interface Newest {
  entry: Entry;
  state: 'stands' | 'withdrawn' | 'unresolved';
}

/** What one revocation by the same issuer does to its newest entry. */
function effectOf(
  revoking: Entry,
  newest: Entry,
  own: Entry[]
): 'none' | 'withdrawn' | 'unresolved' {
  const { revocation } = revoking;
  if (revocation === null) return 'none';
  const isLater = revoking.row.issued_seq > newest.row.issued_seq;
  const isEarlier = revoking.row.issued_seq < newest.row.issued_seq;
  if ('cid' in revocation) {
    if (revocation.cid === null) return 'none';
    if (revocation.cid === newest.row.cid) return 'withdrawn';
    // What it revoked is not known here, and may be newer than `newest`. At one place the
    // order of the two cannot be told.
    const isKnown = own.some(entry => entry.row.cid === revocation.cid);
    return isEarlier || isKnown ? 'none' : 'unresolved';
  }
  // An old one may mean each entry with its title and the evidence it copied that is not
  // after it.
  const meant = own.filter(
    entry =>
      entry.revocation === null &&
      entry.row.issued_seq <= revoking.row.issued_seq &&
      entry.row.title === revocation.title &&
      isDeepStrictEqual(entry.evidence, revoking.evidence)
  );
  if (meant.includes(newest)) return meant.length === 1 && isLater ? 'withdrawn' : 'unresolved';
  return meant.length > 0 || isEarlier ? 'none' : 'unresolved';
}

/**
 * The newest of one issuer's candidates. When the issuer withdrew it, an earlier one
 * never takes its place. A withdrawn revocation still revokes.
 */
function newestOf(own: Entry[], isCandidate: (entry: Entry) => boolean): Newest | undefined {
  const candidates = own.filter(entry => entry.revocation === null && isCandidate(entry));
  const newest = newestPlace(candidates);
  if (newest === undefined) return undefined;
  const { issued_seq: place, cid } = newest.row;
  if (candidates.some(({ row }) => row.issued_seq === place && row.cid !== cid))
    return { entry: newest, state: 'unresolved' };
  const effects = new Set(own.map(revoking => effectOf(revoking, newest, own)));
  if (newest.row.withdrawn || effects.has('withdrawn'))
    return { entry: newest, state: 'withdrawn' };
  return { entry: newest, state: effects.has('unresolved') ? 'unresolved' : 'stands' };
}

function newestPlace(entries: Entry[]): Entry | undefined {
  return [...entries].sort((a, b) => b.row.issued_seq - a.row.issued_seq).at(0);
}

/** The verdict on one issuer: its newest soak report decides. */
function judgeIssuer(
  agent: string,
  entries: Entry[],
  releaseCid: string,
  builderAgent: string | null
): Verdict | undefined {
  const own = entries.filter(entry => entry.ownId);
  if (own.length === 0) {
    // A re-authored copy speaks only when the issuer has nothing under its own id.
    const copy = newestPlace(entries.filter(entry => !entry.row.withdrawn));
    return copy && classify(copy, releaseCid, builderAgent);
  }
  const isReport = (entry: Entry) =>
    entry.discriminator === SOAK_DISCRIMINATOR && entry.releaseCid === releaseCid;
  const newest = newestOf(own, isReport) ?? newestOf(own, () => true);
  if (newest === undefined || newest.state === 'withdrawn') return undefined;
  if (newest.state === 'stands') return classify(newest.entry, releaseCid, builderAgent);
  if (agent === builderAgent) return { v: 'excluded', agent };
  return { v: 'unresolved', why: `which report of ${agent} is its newest cannot be told` };
}

function classify(entry: Entry, releaseCid: string, builderAgent: string | null): Verdict {
  const agent = entry.row.issuer_cid;
  if (!entry.ownId) return { v: 'provenance-mismatch', agent };
  if (entry.subjectCid !== releaseCid || entry.releaseCid !== releaseCid)
    return { v: 'unresolved', why: `${entry.row.cid} is not about this release` };
  if (entry.discriminator !== SOAK_DISCRIMINATOR || entry.revocation !== null)
    return { v: 'not-release-evidence' };
  if (agent === builderAgent) return { v: 'excluded', agent };
  if (entry.outcome !== 'pass') return { v: 'failed', agent };
  if (entry.row.newer_unread)
    return { v: 'unresolved', why: `${agent} has a later attestation that was not read` };
  return { v: 'qualifies', agent, archetype: entry.archetype ?? 'unknown' };
}

/** At most one verdict per issuer, and one for each linked entry that is not proven. */
export function judge(
  read: ProvenAttestations,
  releaseCid: string,
  builderAgent: string | null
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
    const verdict = judgeIssuer(agent, entries, releaseCid, builderAgent);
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

async function readProven(call: ZomeCall, releaseCid: string): Promise<ProvenAttestations> {
  return (await call('get_proven_attestations_for_subject', releaseCid)) as ProvenAttestations;
}

/**
 * Reads and counts through one conductor. The builder's own report never counts (C1),
 * so a count without the builder is refused.
 *
 * A conductor on an older coordinator lacks the function. The call then fails and
 * so does this: a count from the older, unproven read would be no evidence.
 */
export async function countQualifying(
  call: ZomeCall,
  releaseCid: string,
  builderAgent: string
): Promise<{ votes: ReleaseVotes; verdicts: Verdict[] }> {
  if (builderAgent === '') throw new Error('a count that decides needs the builder of the release');
  const read = await readProven(call, releaseCid);
  const verdicts = judge(read, releaseCid, builderAgent);
  return { votes: countVotes(read, verdicts), verdicts };
}

/** Reads through one conductor and counts with nobody excluded. It decides nothing. */
export async function countUnfiltered(
  call: ZomeCall,
  releaseCid: string
): Promise<UnfilteredCount> {
  const read = await readProven(call, releaseCid);
  const votes = countVotes(read, judge(read, releaseCid, null));
  return {
    diagnosticOnly: true,
    linkedCount: votes.linkedCount,
    passingWithBuilder: votes.qualifying,
    failed: votes.failed,
    provenanceMismatched: votes.provenanceMismatched,
    unresolved: votes.unresolved,
    byArchetype: votes.byArchetype,
  };
}
