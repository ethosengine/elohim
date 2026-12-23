/* eslint-disable @typescript-eslint/consistent-indexed-object-style */
/* Generated from protocol schema: views/content-view.schema.json -- DO NOT EDIT */

/**
 * Content type vocabulary. Core types are DNA-notarized (three-leg coupled: knowledge+value+governance). Storage-only types are cross-domain entity references. Extensible types are community vocabulary.
 */
export type ContentType =
  | 'epic'
  | 'concept'
  | 'lesson'
  | 'scenario'
  | 'assessment'
  | 'reflection'
  | 'discussion'
  | 'exercise'
  | 'article'
  | 'path'
  | 'human'
  | 'role'
  | 'collective'
  | 'example'
  | 'reference'
  | 'feature'
  | 'practice'
  | 'contributor'
  | 'video'
  | 'audio'
  | 'book'
  | 'book-chapter'
  | 'documentary'
  | 'bible-verse'
  | 'activity'
  | 'narrative'
  | 'course-module'
  | 'module'
  | 'quiz'
  | 'podcast'
  | 'simulation'
  | 'node-context'
  | 'stewardship-context'
  | 'work-story'
  | 'work-project'
  | 'issue-report'
  | 'application'
  | 'gate-process-declaration'
  | 'universal-band-declaration'
  | 'gate-rules-declaration'
  | 'aggregation-spec'
  | 'escalation-target-spec'
  | 'element-registry';
/**
 * Content format for rendering. Core formats are DNA-notarized. Extended formats are storage-level rendering hints.
 */
export type ContentFormat =
  | 'markdown'
  | 'html'
  | 'video'
  | 'audio'
  | 'interactive'
  | 'external'
  | 'epr-composite'
  | 'plaintext'
  | 'text'
  | 'plain'
  | 'gherkin'
  | 'perseus'
  | 'perseus-json'
  | 'perseus-quiz-json'
  | 'video-embed'
  | 'audio-file'
  | 'html5-app'
  | 'spa-bundle'
  | 'human-json'
  | 'organization-json'
  | 'json'
  | 'sophia'
  | 'sophia-quiz-json'
  | 'element-registry-manifest';
/**
 * Content reach/visibility level. Ordered from most restrictive to most open. Source of truth: DNA-notarized CORE_REACH_LEVELS constant in content_store_integrity zome. Category A — enumeration values are part of the protocol vocabulary enforced by gateways without parsing payload.
 */
export type Reach =
  | 'private'
  | 'self'
  | 'intimate'
  | 'trusted'
  | 'familiar'
  | 'community'
  | 'public'
  | 'commons';
/**
 * Schema migration status for records. Defined in views.rs.
 */
export type ValidationStatus = 'valid' | 'migrated' | 'degraded' | 'healing';

/**
 * Content record as returned by the storage API. Source of truth: DHT (Notarized, Category A).
 */
export interface ContentView {
  id: string;
  hAppId: string;
  title: string;
  description?: string | null;
  contentType: ContentType;
  contentFormat: ContentFormat;
  serverBlobCid?: string | null;
  blobCid?: string | null;
  contentSizeBytes?: number | null;
  metadata?: unknown;
  reach: Reach;
  validationStatus: ValidationStatus;
  createdBy?: string | null;
  createdAt: string;
  updatedAt: string;
  contentBody?: string | null;
  dhtAnchorHash?: string | null;
  /**
   * REQ-F10 trust legibility label: 'notarized' (green/DHT-notarized) | 'published' (peer-attested) | 'unconfirmed' (amber/CRDT-converged-only or all-null). Never an authority/attribution source. A set dhtAnchorHash is not sufficient for 'notarized' — see dhtAnchorState: a known-dead anchor stops counting as a notarization.
   */
  trust: string;
  /**
   * The content row's tags (content_tags projection). Always present; an empty array is the honest 'no tags' answer. REQUIRED from the build that added it (plan Lane S, ruling R-S5); a peer serving an older binary omits the field entirely, so a client normalises it at the adapter (`tags ?? []`) rather than treating absence as a schema break (ruling R-S10, review m3).
   */
  tags: string[];
  /**
   * Only on the answer to PATCH /db/content/{id}, and only when that request wrote a version through the conductor: the action hash of that version. Written, not elected: dhtAnchorHash is the row a moment later and can already name another version. OPTIONAL: absent on every read, on a patch that wrote no version, and from a peer that predates the field; a caller that needs its own version MUST refuse on absence and not fall back to dhtAnchorHash.
   */
  authoredActionHash?: string;
  /**
   * Liveness of dhtAnchorHash against the serving node's CURRENT conductor incarnation: 'live' | 'dead' | 'unverified'. dhtAnchorHash answers 'was this ever authored?'; this answers 'can anybody still produce the action behind it?' — they diverge after a conductor re-key, where the hash survives in the kept projection but the chain that signed it does not. OPTIONAL: absent/null means a serving node that predates the liveness projection; consumers MUST read that as 'unverified', never as 'dead'.
   */
  dhtAnchorState?: string | null;
}
