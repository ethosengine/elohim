/**
 * Content Service
 *
 * Domain-focused content operations using ElohimClient.
 * This service handles content retrieval and caching,
 * while ElohimClient handles the mode-aware backend routing.
 *
 * This is the NEW pattern - compare with ProjectionAPIService
 * which uses HttpClient directly.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, Injector, inject } from '@angular/core';
import { pendingUntilEvent } from '@angular/core/rxjs-interop';

// @coverage: 83.2% (2026-02-24)

import { map, catchError, shareReplay, switchMap, tap } from 'rxjs/operators';

import { Observable, from, of, throwError } from 'rxjs';

import {
  ContentNode,
  ContentType,
  ContentReach,
  contentHeldFrom,
} from '../models/content-node.model';
import { LearningPath, PathStep, parsePathView } from '../models/learning-path.model';
import { BLOB_FETCHER, type IBlobFetcher } from '@elohim/service';
import { ELOHIM_CLIENT, ElohimClient } from '@elohim/service';

import { LAMAD_STORAGE_CLIENT } from '../interfaces/storage.interface';
import { isByteCid } from '../utils/byte-cid';

import type { KnowledgeMap, KnowledgeMapType } from '../models/knowledge-map.model';
import type { PathExtension, UpstreamProposal } from '../models/path-extension.model';
import type { ContentQuery, ContentSearchQuery } from '@elohim/service';
import type { ContentSearchView } from '../../generated/content-search-view';

/**
 * Content query filters
 */
export interface ContentFilters {
  contentType?: ContentType | ContentType[];
  tags?: string[];
  reach?: ContentReach;
  search?: string;
  limit?: number;
  offset?: number;
}

/**
 * Path query filters
 */
export interface PathFilters {
  difficulty?: 'beginner' | 'intermediate' | 'advanced';
  visibility?: 'public' | 'private';
  tags?: string[];
  search?: string;
  limit?: number;
  offset?: number;
}

// =============================================================================
// Relationship/Graph Types
// =============================================================================

/**
 * Content relationship (edge in knowledge graph)
 */
export interface Relationship {
  id: string;
  sourceId: string;
  targetId: string;
  relationshipType: string; // RELATES_TO, CONTAINS, DEPENDS_ON, IMPLEMENTS, REFERENCES
  confidence: number;
  inferenceSource: string; // explicit, path, tag, semantic
  metadata?: Record<string, unknown>;
  createdAt?: string;
}

/**
 * Content graph node.
 *
 * Mirrors the generated `ContentGraphNodeView` wire shape. `inferenceSource`
 * carries the resolver's provenance (`explicit` | `path` | `tag` | `semantic` |
 * `system`) so computed (Category C) edges stay distinguishable from authored
 * (Category A) ones downstream (drives the related-concepts `discovered` bucket).
 */
export interface ContentGraphNode {
  contentId: string;
  relationshipType: string;
  confidence: number;
  inferenceSource?: string;
  depth?: number;
  children: ContentGraphNode[];
}

/**
 * Content graph from a root node
 */
export interface ContentGraph {
  rootId: string;
  related: ContentGraphNode[];
  totalNodes: number;
}

/**
 * Options for the resolver graph endpoint.
 *
 * `computed: true` asks the resolver to compose computed (Category C, e.g.
 * `inferenceSource:"tag"`) edges alongside the stored explicit/structural ones.
 * `depth` bounds the traversal; `types` filters relationship kinds.
 */
export interface GetContentGraphOptions {
  computed?: boolean;
  depth?: number;
  types?: string[];
}

// =============================================================================
// Knowledge Map Types
// =============================================================================

// Re-export canonical KnowledgeMap from lamad module
export type { KnowledgeMap } from '../models/knowledge-map.model';

/**
 * Knowledge map query filters
 */
export interface KnowledgeMapFilters {
  ownerId?: string;
  mapType?: string;
  subjectId?: string;
  visibility?: string;
  limit?: number;
  offset?: number;
}

// =============================================================================
// Path Extension Types
// =============================================================================

// Re-export canonical types from lamad module
export type { PathExtension } from '../models/path-extension.model';
export type {
  PathStepInsertion,
  PathStepAnnotation,
  PathStepReorder,
  PathStepExclusion,
} from '../models/path-extension.model';

/**
 * Path extension query filters
 */
export interface PathExtensionFilters {
  basePathId?: string;
  extendedBy?: string;
  visibility?: string;
  limit?: number;
  offset?: number;
}

// =============================================================================
// Raw API Response Types (for type-safe transforms)
// =============================================================================

/** Raw content data from storage/API before transformation */
interface RawContentData {
  id: string;
  docId?: string;
  contentType?: string;
  title?: string;
  description?: string;
  contentBody?: string;
  content?: string;
  contentFormat?: string;
  tags?: string[];
  relatedNodeIds?: string[];
  metadata?: Record<string, unknown>;
  authorId?: string;
  /** Alias for authorId — projection cache may use 'author' instead */
  author?: string;
  reach?: string;
  /**
   * REQ-F10 trust legibility label served by `/db/content`:
   * 'notarized' | 'published' | 'unconfirmed'. The wire carries no numeric trust;
   * `transformContent` maps this label to `trustScore`.
   */
  trust?: string;
  trustScore?: number;
  estimatedMinutes?: number;
  thumbnailUrl?: string | null;
  blobCid?: string;
  createdAt?: string;
  updatedAt?: string;
  /**
   * Distribution telemetry surfaced by the substrate on EPR head responses (T34/T49).
   * Optional — pre-distribution content lacks a blob_hash and therefore lacks a summary.
   */
  distribution?: import('../models/content-node.model').DistributionSummary;
}

/**
 * Map the REQ-F10 trust label to the client's numeric trust score. The server
 * never invents a number; an absent or unknown label leaves the score unknown.
 */
const TRUST_LABEL_SCORE: ReadonlyMap<string, number> = new Map([
  ['notarized', 1],
  ['published', 0.5],
  ['unconfirmed', 0],
]);

function trustScoreFromLabel(label: string | undefined): number | undefined {
  return label === undefined ? undefined : TRUST_LABEL_SCORE.get(label);
}

/** Raw path step from storage/API */
interface RawStepData {
  id?: string;
  pathId?: string;
  chapterId?: string;
  title?: string;
  description?: string;
  stepType?: string;
  resourceId?: string;
  resourceType?: string;
  orderIndex?: number;
  estimatedDuration?: string;
  metadata?: Record<string, unknown>;
}

/** Raw chapter from storage/API */
interface RawChapterData {
  id?: string;
  title?: string;
  description?: string;
  orderIndex?: number;
  estimatedDuration?: string;
  steps?: RawStepData[];
}

/** Raw path data from storage/API before transformation */
interface RawPathData {
  id: string;
  docId?: string;
  version?: string;
  title?: string;
  description?: string;
  purpose?: string;
  difficulty?: string;
  estimatedDuration?: string;
  visibility?: string;
  pathType?: string;
  thumbnailUrl?: string | null;
  thumbnailAlt?: string;
  tags?: string[];
  createdBy?: string;
  contributors?: string[];
  steps?: RawStepData[];
  chapters?: RawChapterData[];
  stepCount?: number;
  chapterCount?: number;
  createdAt?: string;
  updatedAt?: string;
  metadata?: Record<string, unknown>;
  path?: RawPathData;
  ungroupedSteps?: RawStepData[];
}

/** Raw relationship from storage/API */
interface RawRelationshipData {
  id?: string;
  sourceId?: string;
  targetId?: string;
  relationshipType?: string;
  confidence?: number;
  inferenceSource?: string;
  metadata?: Record<string, unknown>;
  createdAt?: string;
}

/** Raw content graph node */
interface RawContentGraphNodeData {
  contentId?: string;
  relationshipType?: string;
  confidence?: number;
  inferenceSource?: string;
  depth?: number;
  children?: RawContentGraphNodeData[];
}

/** Raw content graph from storage/API */
interface RawContentGraphData {
  rootId?: string;
  related?: RawContentGraphNodeData[];
  totalNodes?: number;
}

/** Raw knowledge map from storage/API */
interface RawKnowledgeMapData {
  id: string;
  mapType?: string;
  ownerId?: string;
  title?: string;
  description?: string;
  subjectType?: string;
  subjectId?: string;
  subjectName?: string;
  visibility?: string;
  sharedWith?: string[];
  nodes?: KnowledgeMap['nodes'];
  pathIds?: string[];
  overallAffinity?: number;
  metadata?: Record<string, unknown>;
  createdAt?: string;
  updatedAt?: string;
}

/** Raw path extension from storage/API */
interface RawPathExtensionData {
  id: string;
  basePathId?: string;
  basePathVersion?: string;
  extendedBy?: string;
  title?: string;
  description?: string;
  insertions?: PathExtension['insertions'];
  annotations?: PathExtension['annotations'];
  reorderings?: PathExtension['reorderings'];
  exclusions?: PathExtension['exclusions'];
  visibility?: string;
  sharedWith?: string[];
  forkedFrom?: string;
  forks?: string[];
  upstreamProposal?: UpstreamProposal;
  stats?: PathExtension['stats'];
  createdAt?: string;
  updatedAt?: string;
}

@Injectable({ providedIn: 'root' })
export class ContentBackendService {
  // ElohimClient uses raw promises outside Angular HttpClient. Register finite
  // reads with zoneless SSR stability so HTML waits for data, including errors
  // and cancellation, instead of serializing the initial loading placeholder.
  private readonly injector = inject(Injector);
  private readonly client: ElohimClient = inject(ELOHIM_CLIENT);
  private readonly storageClient = inject(LAMAD_STORAGE_CLIENT);
  private readonly blobFetcher: IBlobFetcher = inject(BLOB_FETCHER);
  private readonly http = inject(HttpClient);

  // In-memory cache for hot paths
  private readonly contentCache = new Map<string, Observable<ContentNode | null>>();
  private readonly pathCache = new Map<string, Observable<LearningPath | null>>();
  private readonly blobCache = new Map<string, Observable<string>>();

  // =========================================================================
  // Content Operations
  // =========================================================================

  /**
   * Get a single content node by ID
   * Automatically fetches blob content when contentBody is null but blobCid exists
   */
  getContent(id: string): Observable<ContentNode | null> {
    // Check cache first
    const cached = this.contentCache.get(id);
    if (cached) return cached;

    const obs = from(this.client.get<RawContentData>('content', id)).pipe(
      pendingUntilEvent(this.injector),
      switchMap(data =>
        data ? this.hydrateRawContent(data as unknown as Record<string, unknown>) : of(null)
      ),
      catchError(err => {
        // A reach hold is an answer, not an absence: surface it so the reader is told the truth.
        const held = contentHeldFrom(id, err);
        return held ? throwError(() => held) : of(null);
      }),
      // Only a record is kept. After any other answer, asking again asks the peer again.
      tap({
        next: node => {
          if (!node) this.contentCache.delete(id);
        },
        error: () => this.contentCache.delete(id),
      }),
      shareReplay(1)
    );

    this.contentCache.set(id, obs);
    return obs;
  }

  /**
   * Fetch blob content by CID from storage.
   *
   * Resolution order:
   * 1. Helia verified-fetch (CID blobs only, 5s timeout)
   * 2. Doorway HTTP (`/blob/{cid}`)
   */
  private fetchBlobContent(blobCid: string): Observable<string> {
    // A byte CID is the only blob address; there is nothing to normalize.
    const normalizedCid = blobCid;

    // Check cache first
    const cached = this.blobCache.get(normalizedCid);
    if (cached) return cached;

    // Use blob fetcher (Helia verified-fetch with HTTP fallback, handles CID gating internally)
    const obs = from(this.blobFetcher.fetchVerified(normalizedCid)).pipe(
      pendingUntilEvent(this.injector),
      map(bytes => new TextDecoder().decode(bytes)),
      shareReplay(1)
    );

    this.blobCache.set(normalizedCid, obs);
    return obs;
  }

  /**
   * Query content with filters. A failed read answers with an empty list; a page that has to
   * tell "there is none" from "it could not be read" uses {@link listContent}.
   */
  queryContent(filters: ContentFilters): Observable<ContentNode[]> {
    return this.listContent(filters).pipe(catchError(() => of([])));
  }

  /** Query content with filters, and fail when the read fails. */
  listContent(filters: ContentFilters): Observable<ContentNode[]> {
    const query: ContentQuery = {
      contentType: filters.contentType as ContentType | undefined,
      tags: filters.tags,
      search: filters.search,
      limit: filters.limit,
      offset: filters.offset,
    };

    return from(this.client.query<RawContentData>(query)).pipe(
      pendingUntilEvent(this.injector),
      map(items => items.map(c => this.transformContent(c))),
      map(items => this.applyLocalFilters(items, filters))
    );
  }

  /**
   * Batch get multiple content nodes
   */
  batchGetContent(ids: string[]): Observable<Map<string, ContentNode>> {
    return from(this.client.getBatch<RawContentData>('content', ids)).pipe(
      pendingUntilEvent(this.injector),
      map(results => {
        const map = new Map<string, ContentNode>();
        for (const [id, content] of results) {
          map.set(id, this.transformContent(content));
        }
        return map;
      }),
      catchError(_err => {
        return of(new Map());
      })
    );
  }

  /**
   * Ask the storage peer's content search and hand back its view WHOLE
   * (plan Lane S, ruling R-S6).
   *
   * Distinct from {@link searchContent}, which lists nodes through `queryContent`'s LIKE filter.
   * This one is the ranked question: the peer ranks, facets and counts under its declared recipe,
   * and the view carries the provenance a reader is owed (recipe CID, lens, fold state, fold lag,
   * omissions). Nothing here re-scores, re-sorts or reshapes it — the backend is authoritative and
   * the client senses. A transport failure surfaces as the error; the caller decides what to say.
   */
  searchContentView(query: ContentSearchQuery): Observable<ContentSearchView> {
    return from(this.client.searchContent(query)).pipe(pendingUntilEvent(this.injector));
  }

  /**
   * Search content with full-text query
   */
  searchContent(query: string, limit = 50): Observable<ContentNode[]> {
    return this.queryContent({
      search: query,
      limit,
      reach: 'commons',
    });
  }

  // =========================================================================
  // Path Operations
  // =========================================================================

  /**
   * Get a single learning path by ID.
   * Fetches as ContentNode, then parses via parsePathView().
   */
  getPath(id: string): Observable<LearningPath | null> {
    // Check cache first
    const cached = this.pathCache.get(id);
    if (cached) return cached;

    const obs = this.getContent(id).pipe(
      map(node => (node ? parsePathView(node) : null)),
      catchError(_err => {
        return of(null);
      }),
      shareReplay(1)
    );

    this.pathCache.set(id, obs);
    return obs;
  }

  /**
   * Query paths with filters.
   * Queries content by type 'path', then parses each via parsePathView().
   */
  queryPaths(filters: PathFilters): Observable<LearningPath[]> {
    return this.queryContent({
      contentType: 'path',
      tags: filters.tags,
      search: filters.search,
      limit: filters.limit,
      offset: filters.offset,
    }).pipe(
      map(nodes => nodes.map(n => parsePathView(n))),
      map(items => this.applyPathFilters(items, filters)),
      catchError(_err => {
        return of([]);
      })
    );
  }

  /**
   * Get all public paths
   */
  getAllPaths(limit = 100): Observable<LearningPath[]> {
    return this.queryPaths({ visibility: 'public', limit });
  }

  // =========================================================================
  // Relationship/Graph Operations
  // =========================================================================

  /**
   * Get relationships for a content node
   */
  getRelationships(
    contentId: string,
    direction: 'outgoing' | 'incoming' | 'both' = 'both',
    relationshipType?: string
  ): Observable<Relationship[]> {
    const params = new URLSearchParams({
      contentId: contentId,
      direction,
    });
    if (relationshipType) {
      params.set('relationshipType', relationshipType);
    }

    return from(
      this.client.fetch<{ items: RawRelationshipData[] }>(`/db/relationships?${params}`)
    ).pipe(
      map(response => (response?.items ?? []).map(r => this.transformRelationship(r))),
      catchError(_err => {
        return of([]);
      })
    );
  }

  /**
   * Get content graph starting from a root node.
   *
   * Hits the RESOLVER graph endpoint `GET /db/relationships/graph/{id}`. With
   * `computed: true` the resolver composes explicit (Category A) AND computed
   * tag (Category C) edges — the only path on which `inferenceSource:"tag"`
   * edges reach the UI. Without it, the endpoint returns stored edges only.
   * The LIST endpoint (`getRelationships`) NEVER returns computed edges.
   */
  getContentGraph(
    contentId: string,
    opts: GetContentGraphOptions = {}
  ): Observable<ContentGraph | null> {
    const params = new URLSearchParams();
    if (opts.computed) {
      params.set('computed', 'true');
    }
    if (opts.depth != null) {
      params.set('depth', String(opts.depth));
    }
    if (opts.types?.length) {
      params.set('types', opts.types.join(','));
    }
    const query = params.toString();
    const url = query
      ? `/db/relationships/graph/${contentId}?${query}`
      : `/db/relationships/graph/${contentId}`;

    return from(this.client.fetch<RawContentGraphData>(url)).pipe(
      pendingUntilEvent(this.injector),
      map(data => (data ? this.transformContentGraph(data) : null)),
      catchError(_err => {
        return of(null);
      })
    );
  }

  // =========================================================================
  // Knowledge Map Operations
  // =========================================================================

  /**
   * Get a knowledge map by ID
   */
  getKnowledgeMap(id: string): Observable<KnowledgeMap | null> {
    return from(this.client.fetch<RawKnowledgeMapData>(`/db/knowledge-maps/${id}`)).pipe(
      pendingUntilEvent(this.injector),
      map(data => (data ? this.transformKnowledgeMap(data) : null)),
      catchError(_err => {
        return of(null);
      })
    );
  }

  /**
   * Query knowledge maps
   */
  queryKnowledgeMaps(filters: KnowledgeMapFilters): Observable<KnowledgeMap[]> {
    const params = new URLSearchParams();
    if (filters.ownerId) params.set('ownerId', filters.ownerId);
    if (filters.mapType) params.set('mapType', filters.mapType);
    if (filters.subjectId) params.set('subjectId', filters.subjectId);
    if (filters.visibility) params.set('visibility', filters.visibility);
    if (filters.limit) params.set('limit', String(filters.limit));
    if (filters.offset) params.set('offset', String(filters.offset));

    return from(
      this.client.fetch<{ items: RawKnowledgeMapData[] }>(`/db/knowledge-maps?${params}`)
    ).pipe(
      map(response => (response?.items ?? []).map(m => this.transformKnowledgeMap(m))),
      catchError(_err => {
        return of([]);
      })
    );
  }

  // =========================================================================
  // Path Extension Operations
  // =========================================================================

  /**
   * Get a path extension by ID
   */
  getPathExtension(id: string): Observable<PathExtension | null> {
    return from(this.client.fetch<RawPathExtensionData>(`/db/path-extensions/${id}`)).pipe(
      pendingUntilEvent(this.injector),
      map(data => (data ? this.transformPathExtension(data) : null)),
      catchError(_err => {
        return of(null);
      })
    );
  }

  /**
   * Query path extensions
   */
  queryPathExtensions(filters: PathExtensionFilters): Observable<PathExtension[]> {
    const params = new URLSearchParams();
    if (filters.basePathId) params.set('basePathId', filters.basePathId);
    if (filters.extendedBy) params.set('extendedBy', filters.extendedBy);
    if (filters.visibility) params.set('visibility', filters.visibility);
    if (filters.limit) params.set('limit', String(filters.limit));
    if (filters.offset) params.set('offset', String(filters.offset));

    return from(
      this.client.fetch<{ items: RawPathExtensionData[] }>(`/db/path-extensions?${params}`)
    ).pipe(
      map(response => (response?.items ?? []).map(e => this.transformPathExtension(e))),
      catchError(_err => {
        return of([]);
      })
    );
  }

  // =========================================================================
  // Cache Management
  // =========================================================================

  /**
   * Clear the content cache
   */
  clearCache(): void {
    this.contentCache.clear();
    this.pathCache.clear();
  }

  /**
   * Invalidate a specific content item
   */
  invalidateContent(id: string): void {
    this.contentCache.delete(id);
  }

  /**
   * Invalidate a specific path
   */
  invalidatePath(id: string): void {
    this.pathCache.delete(id);
    // Also invalidate content cache since getPath() delegates to getContent()
    this.contentCache.delete(id);
  }

  // =========================================================================
  // Client Info
  // =========================================================================

  /**
   * Check if offline mode is supported
   */
  supportsOffline(): boolean {
    return this.client.supportsOffline();
  }

  /**
   * Check current backpressure level
   */
  async backpressure(): Promise<number> {
    return this.client.backpressure();
  }

  // =========================================================================
  // Public Transform API (used by ProjectionApiService to avoid duplicate logic)
  // =========================================================================

  /**
   * Transform raw untyped data to ContentNode model.
   * Used by ProjectionApiService to route projection cache data through
   * the single typed pipeline instead of maintaining a duplicate transform.
   */
  transformRawContent(data: Record<string, unknown>): ContentNode {
    // Intentionally untyped cast: projection data has the same fields as RawContentData
    // but arrives as Record<string, unknown> from the HTTP cache layer.
    return this.transformContent(data as unknown as RawContentData);
  }

  /** Resolve a projected content record through the same blob-hydration path as direct reads. */
  hydrateRawContent(data: Record<string, unknown>): Observable<ContentNode> {
    const raw = data as unknown as RawContentData;
    const contentBody = raw.contentBody ?? '';
    const isBlobReference = isByteCid(contentBody);
    const blobCid = isBlobReference ? contentBody : (raw.blobCid ?? undefined);
    const needsBlobFetch = isBlobReference || (!contentBody && raw.blobCid);

    if (!needsBlobFetch || !blobCid) return of(this.transformContent(raw));

    return this.fetchBlobContent(blobCid).pipe(
      map(blobContent => this.transformContent({ ...raw, contentBody: blobContent })),
      catchError(() => of(this.transformContent(raw)))
    );
  }

  /**
   * Resolve a blob reference to a full URL.
   * Public so ProjectionApiService can resolve blob URLs without duplicating logic.
   */
  resolveBlobReference(value: string | null | undefined): string | undefined {
    return this.resolveBlobUrl(value);
  }

  // =========================================================================
  // Private Helpers
  // =========================================================================

  /**
   * Transform raw data to ContentNode model.
   *
   * Metadata is typed at consumption, not construction — consumers use
   * isConceptNode()/isPathNode()/isAssessmentNode() type guards to narrow
   * metadata to ConceptMetadata/PathMetadata/AssessmentMetadata.
   */
  private transformContent(data: RawContentData): ContentNode {
    const contentFormat = data.contentFormat ?? 'markdown';
    const rawContent = data.contentBody ?? data.content ?? '';
    const metadata = data.metadata ?? {};

    return {
      id: data.id ?? data.docId,
      contentType: data.contentType,
      title: data.title ?? '',
      description: data.description ?? '',
      // Parse content for structured formats (html5-app, perseus, quiz-json, etc.)
      content: this.parseContentBody(rawContent, contentFormat),
      contentFormat,
      tags: data.tags ?? [],
      relatedNodeIds: data.relatedNodeIds ?? [],
      metadata,
      authorId: data.authorId ?? data.author,
      reach: data.reach ?? 'commons',
      // A numeric trustScore on the row overrides; otherwise the served label decides.
      trustScore: data.trustScore ?? trustScoreFromLabel(data.trust),
      // Intentionally untyped: pre-narrowing access — metadata is generic Record here,
      // typed at consumption via isConceptNode()/isPathNode() type guards
      thumbnailUrl: this.resolveBlobUrl(
        data.thumbnailUrl ?? (metadata['thumbnailUrl'] as string | undefined)
      ),
      createdAt: data.createdAt,
      updatedAt: data.updatedAt,
      // T49: pass-through substrate distribution summary when present.
      distribution: data.distribution,
    } as ContentNode;
  }

  /**
   * Parse content body for structured formats.
   * Formats like html5-app, perseus, quiz-json store JSON objects as strings.
   */
  // eslint-disable-next-line sonarjs/function-return-type -- Intentionally returns string or parsed object
  private parseContentBody(content: string, contentFormat: string): string | object {
    // Formats that store structured JSON content
    const structuredFormats = [
      'html5-app',
      'perseus',
      'quiz-json',
      'assessment',
      'perseus-json',
      'perseus-quiz-json',
      'sophia-quiz-json',
      'sophia',
    ];

    if (!structuredFormats.includes(contentFormat) || !content) {
      return content;
    }

    // If content is already an object (pre-parsed), return as-is
    if (typeof content === 'object') {
      return content;
    }

    // Try to parse as JSON
    try {
      const parsed: unknown = JSON.parse(content);
      // Only return parsed object if it's actually an object
      if (parsed && typeof parsed === 'object') {
        return parsed;
      }
    } catch {
      // Not valid JSON, return as-is
    }

    return content;
  }

  // NOTE: transformPath() and transformStep() removed — paths are now ContentNodes
  // parsed via parsePathView(). See learning-path.model.ts.

  /**
   * Apply local content filters (for fields not supported by backend query)
   */
  private applyLocalFilters(items: ContentNode[], filters: ContentFilters): ContentNode[] {
    let result = items;

    if (filters.contentType) {
      const types = Array.isArray(filters.contentType)
        ? filters.contentType
        : [filters.contentType];
      result = result.filter(c => types.includes(c.contentType));
    }

    if (filters.reach) {
      result = result.filter(c => c.reach === filters.reach);
    }

    return result;
  }

  /**
   * Apply local path filters
   */
  private applyPathFilters(items: LearningPath[], filters: PathFilters): LearningPath[] {
    let result = items;

    if (filters.difficulty) {
      result = result.filter(p => p.difficulty === filters.difficulty);
    }

    if (filters.visibility) {
      result = result.filter(p => p.visibility === filters.visibility);
    }

    return result;
  }

  /**
   * Resolve a blob reference to a full URL.
   *
   * Handles multiple formats:
   * - Full URL (https://...): pass through unchanged
   * - Relative asset path (/images/..., /assets/...): pass through unchanged
   * - Relative path (/blob/bafkr4i…): extract the byte CID, build URL
   * - Byte CID (bafkr4i…): build URL directly
   * - Null/undefined: return undefined
   *
   * Uses StorageClientService for strategy-aware URL construction
   * (doorway vs direct/tauri mode).
   */
  private resolveBlobUrl(value: string | null | undefined): string | undefined {
    if (!value) return undefined;

    // Already a full URL - pass through
    if (value.startsWith('http://') || value.startsWith('https://')) {
      return value;
    }

    // Relative asset paths (static assets served by Angular or CDN) - pass through
    // These are NOT blob references; they're served from public/images, public/assets, etc.
    if (value.startsWith('/images/') || value.startsWith('/assets/')) {
      return value;
    }

    // Extract blob hash from various formats
    let blobCid = value;

    // Handle /blob/{hash} format
    if (value.startsWith('/blob/')) {
      blobCid = value.slice(6);
    }
    // Handle blob/{hash} format (no leading slash)
    else if (value.startsWith('blob/')) {
      blobCid = value.slice(5);
    }

    // Only convert to blob URL if it looks like a content address
    // (a byte CID, fully decoded). Other relative paths pass through.
    if (!isByteCid(blobCid)) {
      return value;
    }

    // Build full URL using strategy-aware service
    return this.storageClient.getBlobUrl(blobCid);
  }

  /**
   * Transform raw relationship data
   */
  private transformRelationship(data: RawRelationshipData): Relationship {
    return {
      id: data.id ?? '',
      sourceId: data.sourceId ?? '',
      targetId: data.targetId ?? '',
      relationshipType: data.relationshipType ?? '',
      confidence: data.confidence ?? 1,
      inferenceSource: data.inferenceSource ?? 'explicit',
      metadata: data.metadata,
      createdAt: data.createdAt,
    };
  }

  /**
   * Transform raw content graph data
   */
  private transformContentGraph(data: RawContentGraphData): ContentGraph {
    return {
      rootId: data.rootId ?? '',
      related: (data.related ?? []).map(node => this.transformContentGraphNode(node)),
      totalNodes: data.totalNodes ?? 0,
    };
  }

  /**
   * Transform content graph node recursively
   */
  private transformContentGraphNode(data: RawContentGraphNodeData): ContentGraphNode {
    return {
      contentId: data.contentId ?? '',
      relationshipType: data.relationshipType ?? '',
      confidence: data.confidence ?? 1,
      // Provenance pass-through from the wire — never transform/rename. Drives
      // the resolver's computed-vs-authored distinction (Category C vs A).
      inferenceSource: data.inferenceSource,
      depth: data.depth,
      children: (data.children ?? []).map(child => this.transformContentGraphNode(child)),
    };
  }

  /**
   * Transform raw knowledge map data
   */
  private transformKnowledgeMap(data: RawKnowledgeMapData): KnowledgeMap {
    return {
      id: data.id ?? '',
      mapType: (data.mapType ?? 'content-graph') as KnowledgeMapType,
      ownerId: data.ownerId ?? '',
      title: data.title ?? '',
      description: data.description,
      subject: {
        type: (data.subjectType ?? 'content-graph') as 'content-graph' | 'agent' | 'organization',
        subjectId: data.subjectId ?? '',
        subjectName: data.subjectName ?? '',
      },
      visibility: (data.visibility ?? 'private') as 'private' | 'mutual' | 'shared' | 'public',
      sharedWith: data.sharedWith,
      nodes: data.nodes ?? [],
      pathIds: data.pathIds ?? [],
      overallAffinity: data.overallAffinity ?? 0,
      metadata: data.metadata,
      createdAt: data.createdAt ?? '',
      updatedAt: data.updatedAt ?? '',
    };
  }

  /**
   * Transform raw path extension data
   */
  private transformPathExtension(data: RawPathExtensionData): PathExtension {
    return {
      id: data.id ?? '',
      basePathId: data.basePathId ?? '',
      basePathVersion: data.basePathVersion ?? '',
      extendedBy: data.extendedBy ?? '',
      title: data.title ?? '',
      description: data.description,
      // Transform loose arrays to typed arrays (canonical model requires these)
      insertions: Array.isArray(data.insertions) ? data.insertions : [],
      annotations: Array.isArray(data.annotations) ? data.annotations : [],
      reorderings: Array.isArray(data.reorderings) ? data.reorderings : [],
      exclusions: Array.isArray(data.exclusions) ? data.exclusions : [],
      visibility: (data.visibility ?? 'private') as 'private' | 'shared' | 'public',
      sharedWith: data.sharedWith,
      forkedFrom: data.forkedFrom,
      forks: data.forks,
      upstreamProposal: data.upstreamProposal,
      stats: data.stats,
      createdAt: data.createdAt ?? '',
      updatedAt: data.updatedAt ?? '',
    };
  }
}
