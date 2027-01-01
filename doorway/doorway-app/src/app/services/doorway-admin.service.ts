import { HttpClient } from '@angular/common/http';
import { Injectable, computed, inject } from '@angular/core';

import { Observable, firstValueFrom, map, retry, tap, throwError, timeout, timer } from 'rxjs';

import { environment } from '../../environments/environment';
import { CircuitBreaker } from '../core/http/circuit-breaker';
import { DEFAULT_HTTP_CONFIG } from '../core/http/http-config';
import {
  Read,
  answeredStatus,
  refusalStatus,
  settle,
  type ReadOptions,
  type ReadResult,
} from '../core/read/read';
import { settleWrite, type WriteResult } from '../core/read/write';
import type { AuthResponse } from '../generated/auth-response';
import type { SessionTokenResponse } from '../generated/session-token-response';
import type {
  AccountResponse,
  CapabilitiesResponse,
  CloseAccountResponse,
  DoorwayHealth,
  DoorwayStatus,
  FederatedDoorway,
  FederationPeerConfig,
  GraduationCompletedResponse,
  GraduationPendingResponse,
  ListUsersParams,
  NodesResponse,
  P2PStatusView,
  PipelineResponse,
  PortalHostResponse,
  ResourceSummary,
  RouteRegistryResponse,
  StabilityStatusView,
  UserDetails,
  UserPermissionLevel,
  UsersResponse,
} from '../models/doorway.model';
import {
  graduatedName,
  isGraduated,
  toFederatedDoorways,
  toFederationPeers,
  toGraduationCompleted,
  toGraduationPending,
  toNodes,
  toResources,
  toStatus,
  toUserDetails,
  toUsers,
  usersQuery,
  type FederationDoorwaysWire,
  type FederationPeersWire,
  type GraduatedWire,
  type GraduationCompletedWire,
  type GraduationPendingWire,
  type NodesWire,
  type ResourcesWire,
  type StatusWire,
  type UserDetailsWire,
  type UsersWire,
} from './doorway-wire';

const REQUEST_TIMEOUT_MS = DEFAULT_HTTP_CONFIG.timeout.defaultMs;
const RETRY_AFTER_MS = 500;

/** Statuses a second try can cure. A refusal, a 404 or a disabled feature (503) is not one. */
const WORTH_RETRYING = new Set([500, 502, 504]);

/** How the doorway answers a change to an account or to its peers. */
interface ChangeAnswer {
  success?: boolean;
  message?: string;
}

const succeeded = (answer: ChangeAnswer): boolean => answer.success === true;
const user = (id: string): string => `/admin/users/${encodeURIComponent(id)}`;

/**
 * The doorway's own API, for the operator dashboard and the account page.
 *
 * Every `get…` and `list…` read says how it ended (ReadResult) and every change says whether
 * the doorway confirmed it (WriteResult); neither rejects and neither hides a failure. Hold a
 * read on a page with `new Read(options => service.getNodes(options))`. The account calls near
 * the end reject instead, because their callers read the refusal's own code.
 */
@Injectable({ providedIn: 'root' })
export class DoorwayAdminService {
  private readonly http = inject(HttpClient);

  // Base URL - defaults to same origin if not configured
  private readonly baseUrl = environment.doorwayUrl ?? '';

  /** Spares a struggling orchestrator the page's own re-reads, never a person's request. */
  private readonly orchestratorCircuit = new CircuitBreaker(
    'orchestrator',
    DEFAULT_HTTP_CONFIG.circuitBreaker,
    error => refusalStatus(error) === null
  );

  // ============================================================================
  // What this doorway offers
  // ============================================================================

  /** Which optional parts this doorway runs, shared by the dashboard's tabs. */
  readonly capabilities = new Read<CapabilitiesResponse>(() =>
    this.read<CapabilitiesResponse>('/admin/capabilities')
  );

  /**
   * The doorway said it runs no orchestrator. False while nobody knows, so a slow or failed
   * capability read is never reported as a missing feature.
   */
  readonly orchestratorOff = computed(() => this.capabilities.value()?.orchestrator === false);

  private capabilitiesAsked: Promise<unknown> | null = null;

  /** Wait for the first capability answer. Await it before asking the orchestrator anything. */
  whenCapabilitiesKnown(): Promise<unknown> {
    this.capabilitiesAsked ??= this.capabilities.load();
    return this.capabilitiesAsked;
  }

  // ============================================================================
  // How this doorway is doing
  // ============================================================================

  getStatus(): Promise<ReadResult<DoorwayStatus>> {
    return this.read('/status.json', (wire: StatusWire) => toStatus(wire));
  }

  getHealth(): Promise<ReadResult<DoorwayHealth>> {
    return this.read<DoorwayHealth>('/health');
  }

  getSelfHealing(): Promise<ReadResult<StabilityStatusView>> {
    return this.read<StabilityStatusView>('/admin/self-healing');
  }

  getRouteRegistry(): Promise<ReadResult<RouteRegistryResponse>> {
    return this.read<RouteRegistryResponse>('/admin/routes');
  }

  /** What this doorway's own storage node says of itself. The doorway passes it on unchanged. */
  getStorageNode(): Promise<ReadResult<P2PStatusView>> {
    return this.read<P2PStatusView>('/p2p/status');
  }

  // The orchestrator's two: 503 when it is off (see `orchestratorOff`).

  getNodes(options?: ReadOptions): Promise<ReadResult<NodesResponse>> {
    return this.readOrchestrator('/admin/nodes', (wire: NodesWire) => toNodes(wire), options);
  }

  getResources(options?: ReadOptions): Promise<ReadResult<ResourceSummary>> {
    return this.readOrchestrator(
      '/admin/resources',
      (wire: ResourcesWire) => toResources(wire),
      options
    );
  }

  // ============================================================================
  // Accounts by stage, and graduation
  // ============================================================================

  getPipeline(): Promise<ReadResult<PipelineResponse>> {
    return this.read<PipelineResponse>('/admin/pipeline');
  }

  getGraduationPending(): Promise<ReadResult<GraduationPendingResponse>> {
    return this.read('/admin/graduation/pending', (wire: GraduationPendingWire) =>
      toGraduationPending(wire)
    );
  }

  getGraduationCompleted(): Promise<ReadResult<GraduationCompletedResponse>> {
    return this.read('/admin/graduation/completed', (wire: GraduationCompletedWire) =>
      toGraduationCompleted(wire)
    );
  }

  /**
   * Record that a person runs their own node, and give back the place this doorway holds for
   * them. The route is keyed by the person's agent key, not by an account id. `recorded` is whom
   * the doorway names in its answer: compare it before saying that a person was recorded.
   */
  async recordAsGraduated(agentPubKey: string): Promise<WriteResult & { recorded: string | null }> {
    let recorded: string | null = null;
    const result = await this.write(
      this.http
        .post<GraduatedWire>(
          this.url(`/admin/graduation/force/${encodeURIComponent(agentPubKey)}`),
          {}
        )
        .pipe(tap(answer => (recorded = graduatedName(answer)))),
      isGraduated
    );
    return { ...result, recorded };
  }

  // ============================================================================
  // Other doorways
  // ============================================================================

  getFederationDoorways(): Promise<ReadResult<FederatedDoorway[]>> {
    return this.read('/api/v1/federation/doorways', (wire: FederationDoorwaysWire) =>
      toFederatedDoorways(wire)
    );
  }

  getFederationPeers(): Promise<ReadResult<FederationPeerConfig[]>> {
    return this.read('/admin/federation/peers', (wire: FederationPeersWire) =>
      toFederationPeers(wire)
    );
  }

  addFederationPeer(url: string): Promise<WriteResult> {
    return this.write(
      this.http.post<ChangeAnswer>(this.url('/admin/federation/peers'), { url }),
      succeeded
    );
  }

  removeFederationPeer(url: string): Promise<WriteResult> {
    return this.write(
      this.http.delete<ChangeAnswer>(this.url('/admin/federation/peers'), { body: { url } }),
      succeeded
    );
  }

  /** Look every configured doorway up again. `message` sums up what was found. */
  refreshFederationPeers(): Promise<WriteResult> {
    return this.write(
      this.http.post<ChangeAnswer>(this.url('/admin/federation/peers/refresh'), {}),
      succeeded
    );
  }

  // ============================================================================
  // People's accounts
  // ============================================================================

  listUsers(params: ListUsersParams = {}): Promise<ReadResult<UsersResponse>> {
    return this.read(`/admin/users${usersQuery(params)}`, (wire: UsersWire) => toUsers(wire));
  }

  getUser(userId: string): Promise<ReadResult<UserDetails>> {
    return this.read(user(userId), (wire: UserDetailsWire) => toUserDetails(wire));
  }

  updateUserStatus(userId: string, isActive: boolean): Promise<WriteResult> {
    return this.write(
      this.http.put<ChangeAnswer>(this.url(`${user(userId)}/status`), { isActive }),
      succeeded
    );
  }

  deleteUser(userId: string): Promise<WriteResult> {
    return this.write(this.http.delete<ChangeAnswer>(this.url(user(userId))), succeeded);
  }

  updatePermission(userId: string, permissionLevel: UserPermissionLevel): Promise<WriteResult> {
    return this.write(
      this.http.put<ChangeAnswer>(this.url(`${user(userId)}/permission`), { permissionLevel }),
      succeeded
    );
  }

  // ============================================================================
  // The signed-in person's own account. These reject; the caller reads the refusal.
  // ============================================================================

  /**
   * The signed-in person's account. An error is passed on. 401 means the sign-in has ended, and a
   * 404 with the code USER_NOT_FOUND that the account is no longer there. Anything else, another
   * 404 included, means the account could not be read, which is not being signed out.
   */
  getAccount(): Observable<AccountResponse> {
    return this.http
      .get<AccountResponse>(this.url('/auth/account'))
      .pipe(timeout(REQUEST_TIMEOUT_MS));
  }

  /**
   * Request a password-confirmed challenge for moving to the node's key.
   */
  challengeNodeKey(
    password: string
  ): Promise<{ challengeId: string; challenge: string; expiresAt: string }> {
    return firstValueFrom(
      this.http.post<{ challengeId: string; challenge: string; expiresAt: string }>(
        this.url('/auth/node-key/challenge'),
        { password }
      )
    );
  }

  bindNodeKey(binding: {
    challengeId: string;
    agentPubKey: string;
    signature: string;
  }): Promise<AuthResponse> {
    return firstValueFrom(this.http.post<AuthResponse>(this.url('/auth/node-key/bind'), binding));
  }

  /**
   * Close the current user's hosted account (self-service, irreversible).
   *
   * Thin wrapper: the doorway owns the whole decision — it checks
   * `confirmIdentifier` against the session's own identifier and answers 400
   * `CONFIRMATION_MISMATCH` when they differ, uninstalls the human's cell, and
   * withdraws the hosting promise.
   */
  closeAccount(confirmIdentifier: string): Promise<CloseAccountResponse> {
    return firstValueFrom(
      this.http.post<CloseAccountResponse>(this.url('/auth/close-account'), { confirmIdentifier })
    );
  }

  /**
   * Get the peer-native portal host for the current user, if reachable.
   * Used to surface the "Manage from your steward" redirect.
   */
  getPortalHostUrl(): Promise<PortalHostResponse> {
    return firstValueFrom(this.http.get<PortalHostResponse>(this.url('/auth/portal-host')));
  }

  /**
   * Mint a short-lived session token for cross-origin portal redirect. Whoever holds it can sign
   * in as the person `signIn` belongs to, so the caller names that sign-in: the one stored here
   * may be someone else's by now.
   */
  mintSessionToken(signIn: string): Promise<SessionTokenResponse> {
    return firstValueFrom(
      this.http.get<SessionTokenResponse>(this.url('/auth/session-token'), {
        headers: { Authorization: `Bearer ${signIn}` },
      })
    );
  }

  // ============================================================================
  // How a request is made
  // ============================================================================

  private url(path: string): string {
    return `${this.baseUrl}${path}`;
  }

  private read<T>(path: string): Promise<ReadResult<T>>;
  private read<W, T>(path: string, toModel: (wire: W) => T): Promise<ReadResult<T>>;
  private read<W, T>(path: string, toModel?: (wire: W) => T): Promise<ReadResult<T | W>> {
    return settle<T | W>(() =>
      firstValueFrom(
        this.http.get<W>(this.url(path)).pipe(
          timeout(REQUEST_TIMEOUT_MS),
          retry({
            count: 1,
            delay: (error: unknown) =>
              WORTH_RETRYING.has(answeredStatus(error) ?? 0)
                ? timer(RETRY_AFTER_MS)
                : throwError(() => error),
          }),
          map(wire => (toModel ? toModel(wire) : wire))
        )
      )
    );
  }

  private readOrchestrator<W, T>(
    path: string,
    toModel: (wire: W) => T,
    options: ReadOptions = {}
  ): Promise<ReadResult<T>> {
    if (options.asked) this.orchestratorCircuit.reset();
    return settle(() =>
      this.orchestratorCircuit.execute(() =>
        firstValueFrom(
          this.http.get<W>(this.url(path)).pipe(timeout(REQUEST_TIMEOUT_MS), map(toModel))
        )
      )
    );
  }

  private write<A>(
    request: Observable<A>,
    confirmed: (answer: A) => boolean
  ): Promise<WriteResult> {
    return settleWrite(() => firstValueFrom(request.pipe(timeout(REQUEST_TIMEOUT_MS))), confirmed);
  }
}
