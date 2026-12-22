/**
 * Counts the soak attestations that qualify a release, from one conductor read.
 *
 * This is the wire mirror of `judge`, `standing_entry` and `classify` in
 * `elohim-storage/src/services/release_attestation.rs`. `release-ceremony.ts`
 * and `release-attestation-probe.ts` both use it, so that they cannot disagree.
 *
 * The read is `content_store::get_proven_attestations_for_subject`. It returns
 * the content of each attestation whose named issuer created and linked it. Nothing
 * is read back by content id: `get_content_by_id` answers with the newest link by any
 * agent, so a forged pass that names an issuer would stand in for the issuer's
 * own report.
 *
 * The count is what one conductor holds at this moment. A later failing report or
 * a revocation lowers it only after it has arrived there.
 */

/** The generated attestation kind that release soak evidence rides. */
export const RIDDEN_ATTESTATION_KIND = 'attestation:device-health';
/** The `metadata_json.proof_evidence.kind` of a release soak report. */
export const SOAK_DISCRIMINATOR = 'release-soak';
/** How an older coordinator titled a revocation that it stored without its block. */
const OLD_REVOCATION_TITLE = 'Revocation: ';

/** `content_store::attestation::ProvenAttestation`. */
export interface ProvenAttestation {
  cid: string;
  content_id: string;
  attestation_kind: string;
  issuer_cid: string;
  title: string;
  metadata_json: string;
  /** The place on the issuer's own chain. It orders one issuer's attestations only. */
  issued_seq: number;
  /** The issuer's own link leads to something later that was not read. */
  newer_unread: boolean;
}

/** `content_store::attestation::ProvenAttestations`. */
export interface ProvenAttestations {
  attestations: ProvenAttestation[];
  /** Linked entries not proven here as created and linked by the issuer they name. */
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
  total: number;
  builderExcluded: number;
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

function readRevocation(block: unknown, title: string): Revocation | null {
  if (block !== undefined && block !== null) return { cid: text(block, 'supersedes_cid') };
  if (title.startsWith(OLD_REVOCATION_TITLE))
    return { title: title.slice(OLD_REVOCATION_TITLE.length) };
  return null;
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
    revocation: readRevocation(field(metadata, 'revocation'), row.title),
  };
}

/**
 * Whether `revoking` cancels `entry`; both are by one issuer. An old revocation
 * lost which report it meant, so it cancels every earlier one with its title.
 */
function cancels(revoking: Entry, entry: Entry): boolean {
  const { revocation } = revoking;
  if (revocation === null) return false;
  if ('cid' in revocation) return revocation.cid === entry.row.cid;
  return revocation.title === entry.row.title && entry.row.issued_seq < revoking.row.issued_seq;
}

/** The entry that speaks for one issuer: its newest soak report that stands. */
function standingEntry(entries: Entry[], releaseCid: string): Entry | undefined {
  const newest = (candidates: Entry[]) =>
    [...candidates].sort((a, b) => b.row.issued_seq - a.row.issued_seq).at(0);
  const own = entries.filter(entry => entry.ownId);
  // A re-authored copy speaks only when the issuer has nothing under its own id.
  if (own.length === 0) return newest(entries);
  const standing = own.filter(
    entry => entry.revocation === null && !own.some(revoking => cancels(revoking, entry))
  );
  const reports = standing.filter(
    entry => entry.discriminator === SOAK_DISCRIMINATOR && entry.releaseCid === releaseCid
  );
  return newest(reports) ?? newest(standing);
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

/** One verdict per issuer, and one for each linked entry that is not proven. */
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
  for (const entries of byIssuer.values()) {
    const entry = standingEntry(entries, releaseCid);
    if (entry) verdicts.push(classify(entry, releaseCid, builderAgent));
  }
  for (let i = 0; i < read.unproven; i++)
    verdicts.push({
      v: 'unresolved',
      why: 'its named issuer is not proven to have created and linked it on this conductor',
    });
  return verdicts;
}

/** Adds the verdicts up. One issuer has one verdict, so it is one voice. */
export function countVotes(read: ProvenAttestations, verdicts: Verdict[]): ReleaseVotes {
  const count = (kind: Verdict['v']) => verdicts.filter(verdict => verdict.v === kind).length;
  const byArchetype: Record<string, number> = {};
  for (const verdict of verdicts) {
    if (verdict.v !== 'qualifies') continue;
    byArchetype[verdict.archetype] = (byArchetype[verdict.archetype] ?? 0) + 1;
  }
  return {
    linkedCount: read.attestations.length + read.unproven,
    qualifying: count('qualifies'),
    total: verdicts.length - count('not-release-evidence'),
    builderExcluded: count('excluded'),
    failed: count('failed'),
    provenanceMismatched: count('provenance-mismatch'),
    unresolved: count('unresolved'),
    byArchetype,
  };
}

/**
 * Reads and counts through one conductor. The builder's own report never counts
 * (C1); with `builderAgent` null nobody is excluded.
 *
 * A conductor on an older coordinator lacks the function. The call then fails and
 * so does this: a count from the older, unproven read would be no evidence.
 */
export async function countQualifying(
  call: ZomeCall,
  releaseCid: string,
  builderAgent: string | null
): Promise<{ votes: ReleaseVotes; verdicts: Verdict[] }> {
  const read = (await call(
    'get_proven_attestations_for_subject',
    releaseCid
  )) as ProvenAttestations;
  const verdicts = judge(read, releaseCid, builderAgent);
  return { votes: countVotes(read, verdicts), verdicts };
}
