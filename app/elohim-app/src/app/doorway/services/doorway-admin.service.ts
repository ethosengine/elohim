import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject, signal, computed } from '@angular/core';

// @coverage: 86.2% (2026-02-24)

import { webSocket, WebSocketSubject } from 'rxjs/webSocket';

import { Observable, Subject, catchError, retry, throwError, timeout } from 'rxjs';

import { environment } from '../../../environments/environment';
import {
  ResourceSummary,
  DashboardMessage,
  ClientMessage,
  NodeSnapshot,
  ClusterSnapshot,
} from '../models/doorway.model';

import type { StabilityStatusView } from '../../generated/stability-status-view';

/**
 * Connection state for WebSocket
 */
export type ConnectionState = 'disconnected' | 'connecting' | 'connected' | 'error';

/**
 * Doorway Admin Service
 *
 * Provides access to the doorway /admin/* endpoints for
 * operator dashboards. Includes both REST API calls and
 * WebSocket real-time updates.
 */
@Injectable({ providedIn: 'root' })
export class DoorwayAdminService {
  private readonly http = inject(HttpClient);

  // Base URL - defaults to same origin if not configured
  private readonly baseUrl = environment.doorwayUrl ?? '';

  // WebSocket connection
  private ws$: WebSocketSubject<DashboardMessage | ClientMessage> | null = null;
  private readonly wsMessages$ = new Subject<DashboardMessage>();

  // Connection state
  private readonly _connectionState = signal<ConnectionState>('disconnected');
  readonly connectionState = this._connectionState.asReadonly();
  readonly isConnected = computed(() => this._connectionState() === 'connected');

  // Latest state from WebSocket
  private readonly _nodes = signal<NodeSnapshot[]>([]);
  private readonly _cluster = signal<ClusterSnapshot | null>(null);
  readonly nodes = this._nodes.asReadonly();
  readonly cluster = this._cluster.asReadonly();

  // Request timeout
  private readonly timeout = 30000;

  // ============================================================================
  // REST API Methods
  // ============================================================================

  /** The machine this doorway runs on, and its cache. A refused or failed read is an error. */
  getResources(): Observable<ResourceSummary> {
    return this.http
      .get<ResourceSummary>(`${this.baseUrl}/admin/resources`)
      .pipe(timeout(this.timeout), retry(2));
  }

  /**
   * Doorway self-healing read model (debug surface). Node-local, unauthenticated
   * by design — see the /debug visibility gate (UI visibility only, not access
   * control). Web context only; in tauri the StabilityLens composes from storage
   * raw status endpoints instead (this endpoint 404s on elohim-storage).
   */
  getSelfHealing(): Observable<StabilityStatusView> {
    return this.http.get<StabilityStatusView>(`${this.baseUrl}/admin/self-healing`).pipe(
      timeout(this.timeout),
      retry(1),
      catchError((error: HttpErrorResponse) => {
        if (error.status === 503) {
          console.warn('[DoorwayAdmin] getSelfHealing 503: node catching up');
        }
        return throwError(() => error);
      })
    );
  }

  // ============================================================================
  // WebSocket Methods
  // ============================================================================

  /**
   * Connect to the real-time dashboard WebSocket
   */
  connect(): void {
    if (this.ws$) {
      return; // Already connected
    }

    this._connectionState.set('connecting');

    // Determine WebSocket URL
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only operator-dashboard surface, never SSR-rendered (connect() is only called from doorway-dashboard/stability-lens ngOnInit, deep admin-console routes)
    const wsProtocol = globalThis.location.protocol === 'https:' ? 'wss:' : 'ws:';
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only operator-dashboard surface, never SSR-rendered
    const host = this.baseUrl ? new URL(this.baseUrl).host : globalThis.location.host;
    const wsUrl = `${wsProtocol}//${host}/admin/ws`;

    this.ws$ = webSocket<DashboardMessage | ClientMessage>({
      url: wsUrl,
      openObserver: {
        next: () => {
          this._connectionState.set('connected');
        },
      },
      closeObserver: {
        next: () => {
          this._connectionState.set('disconnected');
          this.ws$ = null;
        },
      },
    });

    // Subscribe to messages
    this.ws$.subscribe({
      next: msg => {
        if (this.isDashboardMessage(msg)) {
          this.handleMessage(msg);
          this.wsMessages$.next(msg);
        }
      },
      error: () => {
        this._connectionState.set('error');
        this.ws$ = null;
      },
    });
  }

  /**
   * Disconnect from WebSocket
   */
  disconnect(): void {
    if (this.ws$) {
      this.ws$.complete();
      this.ws$ = null;
    }
    this._connectionState.set('disconnected');
  }

  /**
   * Send a ping to keep connection alive
   */
  ping(): void {
    if (this.ws$ && this._connectionState() === 'connected') {
      this.ws$.next({ type: 'ping' });
    }
  }

  /**
   * Get observable of WebSocket messages
   */
  get messages$(): Observable<DashboardMessage> {
    return this.wsMessages$.asObservable();
  }

  // ============================================================================
  // Private Methods
  // ============================================================================

  /**
   * Type guard for dashboard messages
   */
  private isDashboardMessage(msg: unknown): msg is DashboardMessage {
    return typeof msg === 'object' && msg !== null && 'type' in msg;
  }

  /**
   * Handle incoming WebSocket message
   */
  private handleMessage(msg: DashboardMessage): void {
    switch (msg.type) {
      case 'initial_state':
        this._nodes.set(msg.nodes);
        this._cluster.set(msg.cluster);
        break;

      case 'node_update':
        // Update specific node in list
        this._nodes.update(nodes => {
          const idx = nodes.findIndex(n => n.nodeId === msg.nodeId);
          if (idx >= 0) {
            const updated = [...nodes];
            updated[idx] = {
              ...updated[idx],
              status: msg.status,
              combinedScore: msg.combinedScore,
            };
            return updated;
          }
          return nodes;
        });
        break;

      case 'cluster_update':
        this._cluster.set({
          onlineNodes: msg.onlineNodes,
          totalNodes: msg.totalNodes,
          healthRatio: msg.healthRatio,
          avgTrustScore: msg.avgTrustScore,
          avgImpactScore: msg.avgImpactScore,
        });
        break;

      case 'heartbeat':
        // eslint-disable-next-line no-console
        console.debug('[DoorwayAdmin] Heartbeat received');
        break;

      case 'pong':
        // Ping response received
        break;

      case 'error':
        console.error('[DoorwayAdmin] Server error:', msg.message);
        break;
    }
  }
}
