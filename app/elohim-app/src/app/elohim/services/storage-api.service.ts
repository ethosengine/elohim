/**
 * Storage API Service - HTTP Client for elohim-storage DB endpoints
 *
 * Provides access to the SQLite-backed storage layer endpoints:
 * - /db/relationships - Content relationships with full metadata
 * - /db/human-relationships - Human social graph relationships
 * - /db/presences - Contributor presence lifecycle
 * - /db/events - Economic events (hREA)
 * - /db/mastery - Content mastery tracking (Bloom's)
 *
 * ## Architecture
 *
 * ```
 * Angular (thin UI)
 *     │
 *     ▼
 * StorageApiService  ◄── This service
 *     │
 *     ▼
 * elohim-storage (Rust) ──► SQLite DB
 *     │
 *     ▼
 * Diesel ORM
 * ```
 *
 * ## Type Strategy
 *
 * Wire types (snake_case) come from @elohim/storage-client/generated (ts-rs from Diesel)
 * View types (camelCase) and transforms come from @app/elohim/adapters/storage-types.adapter
 * Query/input types come from domain model files (domain-specific concerns)
 */

import { HttpClient, HttpParams } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

// @coverage: 67.9% (2026-02-24)

import { catchError, map, tap, timeout } from 'rxjs/operators';

import { Observable, defer, forkJoin, of, throwError } from 'rxjs';

import {
  HumanRelationshipView,
  ContributorPresenceView,
  withFullyConsentedFlag,
  withFullyConsentedFlags,
  withEstablishingContentIds,
  withEstablishingContentIdsArray,
} from '@app/elohim/adapters/storage-types.adapter';
import { EventQuery } from '@app/elohim/models/economic-event.model';
import { handleGateError } from '@app/elohim/services/gate-error.handler';
import { GateService } from '@app/elohim/services/gate.service';
import { CORE_MASTERY_LEVELS } from '@app/generated/schema-enums';
import {
  HumanRelationshipQuery,
  CreateHumanRelationshipInput,
} from '@app/imagodei/models/human-relationship.model';
import { CreateRelationshipInput } from '@app/lamad/models/content-node.model';
import {
  AllocationQuery,
  CreateAllocationInput,
  UpdateAllocationInput,
  FileDisputeInput,
  ResolveDisputeInput,
  BulkAllocationResult,
} from '@app/lamad/models/stewardship-allocation.model';

import { extractGateFromResponse } from '@elohim/service';

import { environment } from '../../../environments/environment';
import {
  type IStorageApi,
  type IStorageWriter,
  type ContentFilters,
  type RelationshipFilters,
  type UpdateContentPatch,
  type CreatePresenceInput,
  type CreateMasteryInput,
  type CreateEventInput,
} from '../interfaces';
import { type ReadAllOptions, readList, readWholeList } from '../utils/list-answer';
import { requirePersonId } from '../utils/person-id';
import { RequestFailure, failureStatus, isSettledAnswer } from '../utils/request-failure';
import { resolveDoorwayUrl } from '../utils/runtime-doorway';

import { LoggerService } from './logger.service';

import type {
  RelationshipView,
  RelationshipWithContentView,
  HumanRelationshipView as HumanRelationshipViewBase,
  ContributorPresenceView as ContributorPresenceViewBase,
  EconomicEventView,
  ContentMasteryView,
  ContentWithTagsView,
  CreateContentInputView,
  StewardshipAllocationView,
  ContentStewardshipView,
} from '@elohim/storage-client/generated';

/**
 * Query parameters for presences
 */
export interface PresenceQuery {
  presenceState?: string;
  stewardId?: string;
  claimedAgentId?: string;
  minRecognitionScore?: number;
  limit?: number;
  offset?: number;
}

/**
 * Query parameters for mastery
 */
export interface MasteryQuery {
  humanId?: string;
  contentId?: string;
  minLevel?: string;
  needsRefresh?: boolean;
  limit?: number;
  offset?: number;
}

/** How one list is read, and which of its rows the caller asked for. */
interface ListOptions<T> extends ReadAllOptions {
  limit?: number;
  /**
   * The rows the caller asked for. The node ignores a query parameter it does not
   * know and answers with every row, so a list about one thing is checked here too.
   */
  keep?: (row: T) => boolean;
  /**
   * `keep` asks for something the node cannot. The whole list is read before
   * `limit` and `offset` cut it, or rows beyond the first page would be missed.
   */
  narrowedHere?: boolean;
}

@Injectable({
  providedIn: 'root',
})
export class StorageApiService implements IStorageApi, IStorageWriter {
  /** Base URL for elohim-storage API */
  private readonly baseUrl: string;

  /** App ID for multi-tenant scoping */
  private readonly hAppId = 'lamad';

  /** Default request timeout in milliseconds */
  private readonly defaultTimeoutMs = 30000;

  private readonly http = inject(HttpClient);
  private readonly gateService = inject(GateService);
  private readonly logger = inject(LoggerService);

  constructor() {
    // A browser-served bundle talks to the origin that served it; only a
    // native shell (Tauri) keeps the configured sidecar or doorway URL. A
    // compiled storageUrl must not send a browser past its doorway.
    this.baseUrl = resolveDoorwayUrl(
      environment.holochain?.storageUrl ?? environment.client?.doorwayUrl
    );
  }

  // ==========================================================================
  // IStorageApi — Read-oriented interface methods
  // ==========================================================================

  /** Get a single content item by ID, with tags. */
  getContent(id: string): Observable<ContentWithTagsView | null> {
    return this.http
      .get<ContentWithTagsView>(`${this.baseUrl}/db/content/${encodeURIComponent(id)}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => {
          if ((error as Record<string, unknown>)['status'] === 404) {
            return of(null);
          }
          return this.handleError('getContent', error);
        })
      );
  }

  /** List content items with optional filters. Without a `limit` it reads every page. */
  getContents(filters?: ContentFilters): Observable<ContentWithTagsView[]> {
    let params = new HttpParams().set('hAppId', this.hAppId);

    if (filters?.contentType) params = params.set('contentType', filters.contentType);
    if (filters?.tags?.length) params = params.set('tags', filters.tags.join(','));
    if (filters?.reach) params = params.set('reach', filters.reach);
    if (filters?.search) params = params.set('search', filters.search);

    return this.list<ContentWithTagsView>('getContents', '/db/content', params, {
      ...filters,
      filteredAfterPaging: true,
    });
  }

  /** Create a new content node. Returns the created item with tags. */
  createContent(input: CreateContentInputView): Observable<ContentWithTagsView> {
    return this.http.post<ContentWithTagsView>(`${this.baseUrl}/db/content`, input).pipe(
      timeout(this.defaultTimeoutMs),
      catchError(error => this.handleError('createContent', error))
    );
  }

  /** Partially update a content node (PATCH). Returns the updated item with tags. */
  updateContent(id: string, patch: UpdateContentPatch): Observable<ContentWithTagsView> {
    return this.http
      .patch<ContentWithTagsView>(`${this.baseUrl}/db/content/${encodeURIComponent(id)}`, patch)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('updateContent', error))
      );
  }

  /**
   * The relationships that lead out of a content node. The node does not join the
   * content they point at, so `source` and `target` are null: read it by `targetId`.
   */
  getRelatedContent(id: string): Observable<RelationshipWithContentView[]> {
    return this.getRelationships({ sourceId: id }).pipe(
      map(edges => edges.map(edge => ({ source: null, target: null, ...edge })))
    );
  }

  /** Get mastery state for a human on specific content. */
  getMastery(humanId: string, contentId: string): Observable<ContentMasteryView | null> {
    return this.getMasteryRecords({ humanId, contentId }).pipe(map(results => results[0] ?? null));
  }

  /** Get stewardship data for a content piece. */
  getStewardship(contentId: string): Observable<ContentStewardshipView | null> {
    return this.http
      .get<ContentStewardshipView>(`${this.baseUrl}/db/allocations/content/${contentId}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => {
          if ((error as Record<string, unknown>)['status'] === 404) {
            return of(null);
          }
          return this.handleError('getStewardship', error);
        })
      );
  }

  // ==========================================================================
  // Content Relationships
  // ==========================================================================

  /**
   * List content relationships with optional filters. Without a `limit` it reads every page.
   *
   * The node knows one content id and a direction, not `sourceId` and `targetId`,
   * so they are asked for that way. An answer never holds an edge of another item.
   * An item this person may not see fails as not permitted.
   */
  getRelationships(query: RelationshipFilters = {}): Observable<RelationshipView[]> {
    const { sourceId, targetId, bidirectionalOnly } = query;
    let params = new HttpParams().set('hAppId', this.hAppId);

    if (sourceId !== undefined) {
      params = params.set('contentId', sourceId).set('direction', 'outgoing');
    } else if (targetId !== undefined) {
      params = params.set('contentId', targetId).set('direction', 'incoming');
    }
    if (query.relationshipType) params = params.set('relationshipType', query.relationshipType);
    if (query.minConfidence) params = params.set('minConfidence', query.minConfidence.toString());
    if (query.inferenceSource) params = params.set('inferenceSource', query.inferenceSource);

    return this.list<RelationshipView>('getRelationships', '/db/relationships', params, {
      limit: query.limit,
      offset: query.offset,
      filteredAfterPaging: true,
      keep: edge =>
        (sourceId === undefined || edge.sourceId === sourceId) &&
        (targetId === undefined || edge.targetId === targetId) &&
        (!bidirectionalOnly || edge.isBidirectional),
      narrowedHere: !!bidirectionalOnly || (sourceId !== undefined && targetId !== undefined),
    });
  }

  /**
   * The relationships that lead out of a content node.
   */
  getRelationshipsForContent(contentId: string): Observable<RelationshipView[]> {
    return this.getRelationships({ sourceId: contentId });
  }

  /**
   * Create a new relationship.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  createRelationship(input: CreateRelationshipInput): Observable<RelationshipView> {
    const body = {
      sourceId: input.sourceId,
      targetId: input.targetId,
      relationshipType: input.relationshipType,
      confidence: input.confidence ?? 1,
      inferenceSource: input.inferenceSource ?? 'author',
      createInverse: input.createInverse ?? false,
      inverseType: input.inverseType,
      provenanceChain: input.provenanceChain ?? null,
      metadata: input.metadataJson
        ? (JSON.parse(input.metadataJson) as Record<string, unknown>)
        : null,
    };

    return this.http.post<RelationshipView>(`${this.baseUrl}/db/relationships`, body).pipe(
      timeout(this.defaultTimeoutMs),
      catchError(error => this.handleError('createRelationship', error))
    );
  }

  deleteRelationship(id: string): Observable<void> {
    return this.http
      .delete<void>(`${this.baseUrl}/db/relationships/${encodeURIComponent(id)}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('deleteRelationship', error))
      );
  }

  // ==========================================================================
  // Human Relationships
  // ==========================================================================

  /**
   * List human relationships with optional filters. Without a `limit` it reads every page.
   *
   * The node can only ask "is this person on either side", so `partyAId` and
   * `partyBId` are settled here. An answer that does not name both people fails.
   */
  getHumanRelationships(query: HumanRelationshipQuery = {}): Observable<HumanRelationshipView[]> {
    const { partyId, partyAId, partyBId } = query;
    const bySide = partyAId !== undefined || partyBId !== undefined;
    let params = new HttpParams().set('hAppId', 'imagodei');

    const person = partyId ?? partyAId ?? partyBId;
    if (person !== undefined) params = params.set('partyId', person);
    if (query.relationshipType) params = params.set('relationshipType', query.relationshipType);
    if (query.minIntimacyLevel) params = params.set('minIntimacyLevel', query.minIntimacyLevel);
    if (query.fullyConsentedOnly) params = params.set('mutualConsentOnly', 'true');
    if (query.custodyEnabledOnly) params = params.set('custodyEnabledOnly', 'true');

    const keep = (row: HumanRelationshipViewBase): boolean => {
      if (typeof row.partyAId !== 'string' || typeof row.partyBId !== 'string') {
        throw new Error('The answer does not name the two people in a relationship.');
      }
      return (
        (partyAId === undefined || row.partyAId === partyAId) &&
        (partyBId === undefined || row.partyBId === partyBId)
      );
    };

    return this.list<HumanRelationshipViewBase>(
      'getHumanRelationships',
      '/db/human-relationships',
      params,
      {
        limit: query.limit,
        offset: query.offset,
        ...(bySide && { keep, narrowedHere: true }),
      }
    ).pipe(map(views => withFullyConsentedFlags(views)));
  }

  /**
   * Get human relationships for a specific person.
   */
  getRelationshipsForPerson(personId: string): Observable<HumanRelationshipView[]> {
    return this.getHumanRelationships({ partyId: personId });
  }

  /**
   * Create a new human relationship.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  createHumanRelationship(input: CreateHumanRelationshipInput): Observable<HumanRelationshipView> {
    const body = {
      partyAId: input.partyAId,
      partyBId: input.partyBId,
      relationshipType: input.relationshipType,
      intimacyLevel: input.intimacyLevel ?? 'recognition',
      isBidirectional: input.isBidirectional ?? false,
      context: input.context ?? null,
    };

    return this.http
      .post<HumanRelationshipViewBase>(`${this.baseUrl}/db/human-relationships`, body)
      .pipe(
        timeout(this.defaultTimeoutMs),
        map(view => withFullyConsentedFlag(view)),
        catchError(error => this.handleError('createHumanRelationship', error))
      );
  }

  // ==========================================================================
  // Contributor Presences
  // ==========================================================================

  /**
   * List contributor presences with optional filters. Without a `limit` it reads every page.
   */
  getContributorPresences(query?: PresenceQuery): Observable<ContributorPresenceView[]> {
    let params = new HttpParams().set('hAppId', this.hAppId);

    if (query?.presenceState) params = params.set('presenceState', query.presenceState);
    if (query?.stewardId) params = params.set('stewardId', query.stewardId);
    if (query?.claimedAgentId) params = params.set('claimedAgentId', query.claimedAgentId);
    if (query?.minRecognitionScore)
      params = params.set('minRecognitionScore', query.minRecognitionScore.toString());

    return this.list<ContributorPresenceViewBase>(
      'getContributorPresences',
      '/db/presences',
      params,
      query
    ).pipe(map(views => withEstablishingContentIdsArray(views)));
  }

  /**
   * Get a specific contributor presence.
   */
  getContributorPresence(presenceId: string): Observable<ContributorPresenceView | null> {
    return this.http
      .get<ContributorPresenceViewBase | null>(`${this.baseUrl}/db/presences/${presenceId}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        map(view => (view ? withEstablishingContentIds(view) : null)),
        catchError(error => {
          if ((error as Record<string, unknown>)['status'] === 404) {
            return of(null);
          }
          return this.handleError('getContributorPresence', error);
        })
      );
  }

  /**
   * Get the contributor presences established-via a piece of content
   * ("who inspired/contributed to this").
   *
   * Server-side filtered via the reverse-edge route
   * `GET /api/v1/presence?establishingContent={id}` (Sprint 1, presences-on-EPR;
   * route landed in `cdae451c1`). This replaces the prior fetch-all-and-filter
   * client-side approach — the server now owns the filtering, keeping this a
   * thin wrapper. Same-origin absolute path (the `/api/v1` surface is proxied by
   * doorway and returns clean camelCase views), mirroring `PresenceApiService`.
   */
  getPresenceForContent(contentId: string): Observable<ContributorPresenceView[]> {
    const params = new HttpParams().set('establishingContent', contentId);
    return this.http.get<unknown>('/api/v1/presence', { params }).pipe(
      timeout(this.defaultTimeoutMs),
      map(answer => withEstablishingContentIdsArray(readList<ContributorPresenceViewBase>(answer))),
      catchError(error => this.handleError('getPresenceForContent', error))
    );
  }

  /**
   * Create a new contributor presence.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  createContributorPresence(input: CreatePresenceInput): Observable<ContributorPresenceView> {
    const body = {
      displayName: input.displayName,
      establishingContentIds: input.establishingContentIds,
      externalIdentifiers: input.externalIdentifiers ?? null,
    };

    return this.http.post<ContributorPresenceViewBase>(`${this.baseUrl}/db/presences`, body).pipe(
      timeout(this.defaultTimeoutMs),
      map(view => withEstablishingContentIds(view)),
      catchError(error => this.handleError('createContributorPresence', error))
    );
  }

  // ==========================================================================
  // Economic Events
  // ==========================================================================

  /**
   * List economic events with optional filters, newest first. Without a `limit` it
   * reads every page. An `agentId` that names nobody fails with NotSignedInError and
   * sends nothing. With no `agentRole` it answers what the person gave and received.
   *
   * `resourceTypes`, `processId` and the sort fields of EventQuery are not applied.
   */
  getEconomicEvents(query: EventQuery = {}): Observable<EconomicEventView[]> {
    const { agentId, agentRole, limit, offset = 0 } = query;

    return this.asPerson(agentId, () => {
      if (agentId === undefined) return this.eventsWhere({}, query);
      if (agentRole === 'provider' || agentRole === 'receiver') {
        return this.eventsWhere({ [agentRole]: agentId }, query);
      }

      // The node matches one side at a time, and a person can be on both sides of
      // one event. Each side is read far enough to fill the page that was asked for.
      const reach = { ...query, limit: limit ? offset + limit : undefined, offset: 0 };
      return forkJoin([
        this.eventsWhere({ provider: agentId }, reach),
        this.eventsWhere({ receiver: agentId }, reach),
      ]).pipe(
        map(([given, received]) => {
          const byId = new Map([...given, ...received].map(event => [event.id, event]));
          return [...byId.values()]
            .sort((a, b) => Date.parse(b.hasPointInTime) - Date.parse(a.hasPointInTime))
            .slice(offset, limit ? offset + limit : undefined);
        })
      );
    });
  }

  /** The events on one side of an exchange. The node matches one value for each filter. */
  private eventsWhere(
    side: { provider?: string; receiver?: string },
    query: EventQuery
  ): Observable<EconomicEventView[]> {
    const { actions = [], eventTypes = [], states = [] } = query;
    let params = new HttpParams({ fromObject: { hAppId: 'shefa', ...side } });

    if (actions.length === 1) params = params.set('action', actions[0]);
    if (eventTypes.length === 1) params = params.set('lamadEventType', eventTypes[0]);
    if (states.length === 1) params = params.set('state', states[0]);
    if (query.contentId) params = params.set('contentId', query.contentId);
    if (query.pathId) params = params.set('pathId', query.pathId);
    if (query.presenceId) params = params.set('contributorPresenceId', query.presenceId);
    if (query.from) params = params.set('after', query.from);
    if (query.to) params = params.set('before', query.to);

    const among = (wanted: readonly string[], value: string | null) =>
      wanted.length < 2 || (value !== null && wanted.includes(value));

    return this.list<EconomicEventView>('getEconomicEvents', '/db/events', params, {
      limit: query.limit,
      offset: query.offset,
      keep: event =>
        among(actions, event.action) &&
        among(eventTypes, event.lamadEventType) &&
        among(states, event.state),
      narrowedHere: [actions, eventTypes, states].some(wanted => wanted.length > 1),
    });
  }

  /**
   * Get events for a specific agent.
   */
  getEventsForAgent(
    agentId: string,
    role?: 'provider' | 'receiver' | 'either'
  ): Observable<EconomicEventView[]> {
    return this.getEconomicEvents({ agentId, agentRole: role ?? 'either' });
  }

  /**
   * Get events for a specific content.
   */
  getEventsForContent(contentId: string): Observable<EconomicEventView[]> {
    return this.getEconomicEvents({ contentId });
  }

  // ==========================================================================
  // Content Mastery
  // ==========================================================================

  /**
   * List content mastery records with optional filters. Without a `limit` it reads every page.
   * A `humanId` that names nobody fails with NotSignedInError and sends nothing.
   * A `minLevel` outside the schema's levels fails too: the node would ignore it.
   */
  getMasteryRecords(query?: MasteryQuery): Observable<ContentMasteryView[]> {
    let params = new HttpParams().set('hAppId', this.hAppId);

    if (query?.humanId) params = params.set('humanId', query.humanId);
    if (query?.contentId) params = params.set('contentId', query.contentId);
    if (query?.minLevel) {
      if (!(CORE_MASTERY_LEVELS as readonly string[]).includes(query.minLevel)) {
        return throwError(() => new Error(`"${query.minLevel}" is not a mastery level.`));
      }
      params = params.set('minMasteryLevel', query.minLevel);
    }
    if (query?.needsRefresh) params = params.set('needsRefresh', 'true');

    return this.asPerson(query?.humanId, () =>
      this.list<ContentMasteryView>('getMasteryRecords', '/db/mastery', params, query)
    );
  }

  /**
   * Get mastery for a specific human.
   */
  getMasteryForHuman(humanId: string): Observable<ContentMasteryView[]> {
    return this.asPerson(humanId, () =>
      this.page<ContentMasteryView>(
        'getMasteryForHuman',
        `/db/mastery/human/${encodeURIComponent(humanId)}`
      )
    );
  }

  /**
   * Get mastery state for specific content IDs.
   */
  getMasteryState(
    humanId: string,
    contentIds: string[]
  ): Observable<Map<string, ContentMasteryView>> {
    return this.getMasteryForHuman(humanId).pipe(
      map(masteries => {
        const masteryMap = new Map<string, ContentMasteryView>();
        for (const m of masteries) {
          if (contentIds.includes(m.contentId)) {
            masteryMap.set(m.contentId, m);
          }
        }
        return masteryMap;
      })
    );
  }

  /**
   * Create or update mastery record.
   * API accepts camelCase InputView.
   */
  upsertMastery(input: CreateMasteryInput): Observable<ContentMasteryView> {
    const body = {
      humanId: input.humanId,
      contentId: input.contentId,
      masteryLevel: input.masteryLevel ?? 'seen',
      engagementType: input.engagementType ?? 'view',
    };

    return this.asPerson(input.humanId, () =>
      this.http.post<ContentMasteryView>(`${this.baseUrl}/db/mastery`, body).pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('upsertMastery', error))
      )
    );
  }

  // ==========================================================================
  // Human Relationship Actions
  // ==========================================================================

  /**
   * Update consent on a human relationship.
   */
  updateHumanRelationshipConsent(relationshipId: string, consent: boolean): Observable<void> {
    return this.http
      .post<void>(`${this.baseUrl}/db/human-relationships/${relationshipId}/consent`, { consent })
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('updateHumanRelationshipConsent', error))
      );
  }

  /**
   * Update custody setting on a human relationship.
   * API accepts camelCase.
   */
  updateHumanRelationshipCustody(
    relationshipId: string,
    enabled: boolean,
    autoCustody = false
  ): Observable<void> {
    return this.http
      .post<void>(`${this.baseUrl}/db/human-relationships/${relationshipId}/custody`, {
        enabled,
        autoCustody,
      })
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('updateHumanRelationshipCustody', error))
      );
  }

  // ==========================================================================
  // Contributor Presence Actions
  // ==========================================================================

  /**
   * Initiate stewardship of a contributor presence.
   * API accepts camelCase.
   */
  initiatePresenceStewardship(presenceId: string, stewardId: string): Observable<void> {
    return this.http
      .post<void>(`${this.baseUrl}/db/presences/${presenceId}/stewardship`, { stewardId })
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('initiatePresenceStewardship', error))
      );
  }

  /**
   * Initiate a claim on a contributor presence.
   */
  initiatePresenceClaim(presenceId: string, agentId: string): Observable<void> {
    // API accepts camelCase InputView
    return this.http
      .post<void>(`${this.baseUrl}/db/presences/${presenceId}/claim`, { agentId })
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('initiatePresenceClaim', error))
      );
  }

  /**
   * Verify a presence claim with evidence.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  verifyPresenceClaim(
    presenceId: string,
    evidence: { method: string; data: Record<string, unknown> }
  ): Observable<void> {
    return this.http
      .post<void>(`${this.baseUrl}/db/presences/${presenceId}/verify-claim`, {
        verificationMethod: evidence.method,
        evidence: evidence.data,
      })
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('verifyPresenceClaim', error))
      );
  }

  // ==========================================================================
  // Economic Event Creation
  // ==========================================================================

  /**
   * Create a new economic event.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  createEconomicEvent(input: CreateEventInput): Observable<EconomicEventView> {
    const body = {
      action: input.action,
      provider: input.provider,
      receiver: input.receiver,
      resourceConformsTo: input.resourceConformsTo,
      resourceQuantityValue: input.resourceQuantity?.value,
      resourceQuantityUnit: input.resourceQuantity?.unit,
      lamadEventType: input.lamadEventType,
      contentId: input.contentId,
      pathId: input.pathId,
      contributorPresenceId: input.contributorPresenceId,
      note: input.note,
      metadata: input.metadata ?? null,
    };

    const create = () =>
      this.http.post<EconomicEventView>(`${this.baseUrl}/db/events`, body).pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('createEconomicEvent', error))
      );
    return this.asPerson(input.provider, () => this.asPerson(input.receiver, create));
  }

  /**
   * Emit a lamad event intent to the substrate (M-REA-1 conductor-first path).
   *
   * Calls POST /api/v1/lamad/events. The substrate (elohim-storage) composes
   * the full EconomicEvent (action, provider, receiver) server-side using
   * PROTOCOL_EVENT_MAPPINGS. No client-side REA composition required.
   *
   * This is the IEconomicEventApi.emitLamadIntent implementation that the
   * EventService from @elohim/rea-runtime delegates to.
   */
  emitLamadIntent(intent: {
    agentId: string;
    lamadEventType: string;
    contentId?: string | null;
    pathId?: string | null;
    contributorPresenceId?: string | null;
    resourceQuantityValue?: number | null;
    resourceQuantityUnit?: string | null;
    metadata?: Record<string, unknown> | null;
    note?: string | null;
  }): Observable<EconomicEventView> {
    return this.asPerson(intent.agentId, () =>
      this.http.post<EconomicEventView>(`${this.baseUrl}/api/v1/lamad/events`, intent).pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('emitLamadIntent', error))
      )
    );
  }

  // ==========================================================================
  // Stewardship Allocations
  // ==========================================================================

  /**
   * List stewardship allocations with optional filters.
   */
  getStewardshipAllocations(query?: AllocationQuery): Observable<StewardshipAllocationView[]> {
    let params = new HttpParams().set('hAppId', this.hAppId);

    if (query?.contentId) params = params.set('contentId', query.contentId);
    if (query?.stewardPresenceId) params = params.set('stewardPresenceId', query.stewardPresenceId);
    if (query?.governanceState) params = params.set('governanceState', query.governanceState);
    if (query?.activeOnly) params = params.set('activeOnly', 'true');

    return this.list<StewardshipAllocationView>(
      'getStewardshipAllocations',
      '/db/allocations',
      params,
      query
    );
  }

  /**
   * Get a specific stewardship allocation by ID.
   */
  getStewardshipAllocation(allocationId: string): Observable<StewardshipAllocationView | null> {
    return this.http
      .get<StewardshipAllocationView | null>(`${this.baseUrl}/db/allocations/${allocationId}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => {
          if ((error as Record<string, unknown>)['status'] === 404) {
            return of(null);
          }
          return this.handleError('getStewardshipAllocation', error);
        })
      );
  }

  /**
   * Get all stewardship data for a content piece (aggregate view).
   */
  getContentStewardship(contentId: string): Observable<ContentStewardshipView> {
    return this.http
      .get<ContentStewardshipView>(`${this.baseUrl}/db/allocations/content/${contentId}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        catchError(error => this.handleError('getContentStewardship', error))
      );
  }

  /**
   * Get all allocations for a steward.
   */
  getAllocationsForSteward(stewardPresenceId: string): Observable<StewardshipAllocationView[]> {
    return this.page<StewardshipAllocationView>(
      'getAllocationsForSteward',
      `/db/allocations/steward/${encodeURIComponent(stewardPresenceId)}`
    );
  }

  /**
   * Create a new stewardship allocation.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  createStewardshipAllocation(input: CreateAllocationInput): Observable<StewardshipAllocationView> {
    const body = {
      contentId: input.contentId,
      stewardPresenceId: input.stewardPresenceId,
      allocationRatio: input.allocationRatio ?? 1,
      allocationMethod: input.allocationMethod ?? 'manual',
      contributionType: input.contributionType ?? 'inherited',
      contributionEvidence: input.contributionEvidence ?? null,
      note: input.note,
      metadata: input.metadata ?? null,
    };

    return this.http.post<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations`, body).pipe(
      timeout(this.defaultTimeoutMs),
      tap(response => {
        const gate = extractGateFromResponse(response);
        if (gate) this.gateService.handleGateResponse(gate);
      }),
      map(
        response =>
          (response as { data: StewardshipAllocationView }).data ??
          (response as StewardshipAllocationView)
      ),
      catchError(error => handleGateError(error, this.gateService)),
      catchError(error => this.handleError('createStewardshipAllocation', error))
    );
  }

  /**
   * Update a stewardship allocation.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  updateStewardshipAllocation(
    allocationId: string,
    input: UpdateAllocationInput
  ): Observable<StewardshipAllocationView> {
    const body: Record<string, unknown> = {};
    if (input.allocationRatio !== undefined) body['allocationRatio'] = input.allocationRatio;
    if (input.allocationMethod) body['allocationMethod'] = input.allocationMethod;
    if (input.contributionType) body['contributionType'] = input.contributionType;
    if (input.contributionEvidence !== undefined)
      body['contributionEvidence'] = input.contributionEvidence;
    if (input.governanceState) body['governanceState'] = input.governanceState;
    if (input.disputeId) body['disputeId'] = input.disputeId;
    if (input.disputeReason) body['disputeReason'] = input.disputeReason;
    if (input.elohimRatifiedAt) body['elohimRatifiedAt'] = input.elohimRatifiedAt;
    if (input.elohimRatifierId) body['elohimRatifierId'] = input.elohimRatifierId;
    if (input.note) body['note'] = input.note;

    return this.http
      .put<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations/${allocationId}`, body)
      .pipe(
        timeout(this.defaultTimeoutMs),
        tap(response => {
          const gate = extractGateFromResponse(response);
          if (gate) this.gateService.handleGateResponse(gate);
        }),
        map(
          response =>
            (response as { data: StewardshipAllocationView }).data ??
            (response as StewardshipAllocationView)
        ),
        catchError(error => handleGateError(error, this.gateService)),
        catchError(error => this.handleError('updateStewardshipAllocation', error))
      );
  }

  /**
   * Delete a stewardship allocation.
   */
  deleteStewardshipAllocation(allocationId: string): Observable<void> {
    return this.http
      .delete<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations/${allocationId}`)
      .pipe(
        timeout(this.defaultTimeoutMs),
        tap(response => {
          const gate = extractGateFromResponse(response);
          if (gate) this.gateService.handleGateResponse(gate);
        }),
        map(() => undefined as void),
        catchError(error => handleGateError(error, this.gateService)),
        catchError(error => this.handleError('deleteStewardshipAllocation', error))
      );
  }

  /**
   * File a dispute on a stewardship allocation.
   * API accepts camelCase InputView.
   */
  fileAllocationDispute(
    allocationId: string,
    input: FileDisputeInput
  ): Observable<StewardshipAllocationView> {
    const body = {
      disputedBy: input.disputedBy,
      reason: input.reason,
    };

    return this.http
      .post<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations/${allocationId}/dispute`, body)
      .pipe(
        timeout(this.defaultTimeoutMs),
        tap(response => {
          const gate = extractGateFromResponse(response);
          if (gate) this.gateService.handleGateResponse(gate);
        }),
        map(
          response =>
            (response as { data: StewardshipAllocationView }).data ??
            (response as StewardshipAllocationView)
        ),
        catchError(error => handleGateError(error, this.gateService)),
        catchError(error => this.handleError('fileAllocationDispute', error))
      );
  }

  /**
   * Resolve a dispute on a stewardship allocation (Elohim ratification).
   * API accepts camelCase InputView.
   */
  resolveAllocationDispute(
    allocationId: string,
    input: ResolveDisputeInput
  ): Observable<StewardshipAllocationView> {
    const body = {
      ratifierId: input.ratifierId,
      newState: input.newState,
    };

    return this.http
      .post<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations/${allocationId}/resolve`, body)
      .pipe(
        timeout(this.defaultTimeoutMs),
        tap(response => {
          const gate = extractGateFromResponse(response);
          if (gate) this.gateService.handleGateResponse(gate);
        }),
        map(
          response =>
            (response as { data: StewardshipAllocationView }).data ??
            (response as StewardshipAllocationView)
        ),
        catchError(error => handleGateError(error, this.gateService)),
        catchError(error => this.handleError('resolveAllocationDispute', error))
      );
  }

  /**
   * Bulk create stewardship allocations.
   * API accepts camelCase InputView with parsed JSON objects.
   */
  bulkCreateAllocations(inputs: CreateAllocationInput[]): Observable<BulkAllocationResult> {
    const body = inputs.map(input => ({
      contentId: input.contentId,
      stewardPresenceId: input.stewardPresenceId,
      allocationRatio: input.allocationRatio ?? 1,
      allocationMethod: input.allocationMethod ?? 'manual',
      contributionType: input.contributionType ?? 'inherited',
      contributionEvidence: input.contributionEvidence ?? null,
      note: input.note,
      metadata: input.metadata ?? null,
    }));

    return this.http
      .post<unknown>(`${this.baseUrl}/api/v1/stewardship/allocations/bulk`, body)
      .pipe(
        timeout(this.defaultTimeoutMs * 2), // Double timeout for bulk operations
        tap(response => {
          const gate = extractGateFromResponse(response);
          if (gate) this.gateService.handleGateResponse(gate);
        }),
        map(
          response =>
            (response as { data: BulkAllocationResult }).data ?? (response as BulkAllocationResult)
        ),
        catchError(error => handleGateError(error, this.gateService)),
        catchError(error => this.handleError('bulkCreateAllocations', error))
      );
  }

  // ==========================================================================
  // Comments
  // ==========================================================================

  /**
   * Create a new comment on content.
   * Gated mutation — extracts gate evaluation from response envelope.
   */
  createComment(contentId: string, body: string): Observable<unknown> {
    return this.http.post<unknown>(`${this.baseUrl}/api/v1/comments`, { contentId, body }).pipe(
      timeout(this.defaultTimeoutMs),
      tap(response => {
        const gate = extractGateFromResponse(response);
        if (gate) this.gateService.handleGateResponse(gate);
      }),
      map(response => (response as { data: unknown }).data ?? response),
      catchError(error => handleGateError(error, this.gateService)),
      catchError(error => this.handleError('createComment', error))
    );
  }

  /**
   * Get comments for a content item.
   * Read-only — no gate handling needed.
   */
  getComments(contentId: string): Observable<unknown[]> {
    const params = new HttpParams().set('contentId', contentId);

    return this.page<unknown>('getComments', '/api/v1/comments', params);
  }

  // ==========================================================================
  // Reading lists
  // ==========================================================================

  /** One page of a list, in either form the node writes it. */
  private page<T>(operation: string, path: string, params?: HttpParams): Observable<T[]> {
    return this.fetch(path, params).pipe(
      map(answer => readList<T>(answer)),
      catchError(error => this.handleError(operation, error))
    );
  }

  /**
   * A list the caller either pages itself (it gave a `limit`: one page) or wants
   * whole (it gave none: every page, however many there are).
   */
  private list<T>(
    operation: string,
    path: string,
    params: HttpParams,
    options: ListOptions<T> = {}
  ): Observable<T[]> {
    const { limit, offset = 0, filteredAfterPaging, keep, narrowedHere } = options;
    const kept = (rows: T[]) => (keep ? rows.filter(keep) : rows);

    let read: Observable<T[]>;
    if (narrowedHere) {
      read = this.whole<T>(path, params, { filteredAfterPaging }).pipe(
        map(rows => kept(rows).slice(offset, limit ? offset + limit : undefined))
      );
    } else {
      const from = offset ? params.set('offset', offset) : params;
      read = limit
        ? this.fetch(path, from.set('limit', limit)).pipe(map(answer => readList<T>(answer)))
        : this.whole<T>(path, from, { offset, filteredAfterPaging });
      read = read.pipe(map(kept));
    }
    return read.pipe(catchError(error => this.handleError(operation, error)));
  }

  private whole<T>(path: string, params: HttpParams, options: ReadAllOptions): Observable<T[]> {
    return readWholeList<T>(
      next =>
        this.fetch(
          path,
          next ? params.set('limit', next.limit).set('offset', next.offset) : params
        ),
      options
    );
  }

  private fetch(path: string, params?: HttpParams): Observable<unknown> {
    return this.http
      .get<unknown>(`${this.baseUrl}${path}`, { params })
      .pipe(timeout(this.defaultTimeoutMs));
  }

  /**
   * Make a call that names a person. A placeholder or a visitor's session id is
   * refused here, before anything is sent. No id at all means the call is not
   * about one person, and it goes ahead.
   */
  private asPerson<T>(id: string | null | undefined, call: () => Observable<T>): Observable<T> {
    return defer(() => {
      if (id !== undefined && id !== null) requirePersonId(id);
      return call();
    });
  }

  // ==========================================================================
  // Error Handling
  // ==========================================================================

  /**
   * Hand the failure to the caller with its status. A settled answer (not found,
   * not permitted) is the node working as it should, so it is not an error in the log.
   */
  private handleError(operation: string, error: unknown): Observable<never> {
    const { message, url } = (error ?? {}) as { message?: string; url?: string };
    const status = failureStatus(error);
    const context = { operation, status, url };

    if (isSettledAnswer(error)) {
      this.logger.debug(`${operation} was answered ${status}`, context);
    } else {
      this.logger.error(`${operation} failed`, error instanceof Error ? error : undefined, context);
    }

    return throwError(
      () => new RequestFailure(`${operation} failed: ${message ?? String(error)}`, status, error)
    );
  }
}
