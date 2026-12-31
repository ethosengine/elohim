/**
 * CustodianMetricsApiService — Thin HTTP client for custodian metrics.
 *
 * Calls doorway `/api/v1/custodians/metrics/*` endpoints, implementing
 * ICustodianMetrics. Business logic lives behind the Rust API boundary.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import type {
  CustodianAlert,
  CustodianMetrics,
  CustodianRecommendation,
  ICustodianMetrics,
} from '../interfaces/custodian-metrics.interface';

/** Doorway custodian-metrics endpoint. A typo here is a silent 404. */
const METRICS_URL = '/api/v1/custodians/metrics';

@Injectable({ providedIn: 'root' })
export class CustodianMetricsApiService implements ICustodianMetrics {
  private readonly http = inject(HttpClient);

  async getMetrics(custodianId: string): Promise<CustodianMetrics | null> {
    return firstValueFrom(this.http.get<CustodianMetrics | null>(`${METRICS_URL}/${custodianId}`));
  }

  async getAllMetrics(): Promise<CustodianMetrics[]> {
    return firstValueFrom(this.http.get<CustodianMetrics[]>(METRICS_URL));
  }

  async reportMetrics(metrics: CustodianMetrics): Promise<{ success: boolean; error?: string }> {
    return firstValueFrom(
      this.http.post<{ success: boolean; error?: string }>(METRICS_URL, metrics)
    );
  }

  async getRankedByHealth(limit?: number): Promise<CustodianMetrics[]> {
    return firstValueFrom(
      this.http.get<CustodianMetrics[]>(METRICS_URL, {
        params: { rank: 'health', ...(limit == null ? {} : { limit: limit.toString() }) },
      })
    );
  }

  async getRankedBySpeed(limit?: number): Promise<CustodianMetrics[]> {
    return firstValueFrom(
      this.http.get<CustodianMetrics[]>(METRICS_URL, {
        params: { rank: 'speed', ...(limit == null ? {} : { limit: limit.toString() }) },
      })
    );
  }

  async getRankedByReputation(limit?: number): Promise<CustodianMetrics[]> {
    return firstValueFrom(
      this.http.get<CustodianMetrics[]>(METRICS_URL, {
        params: { rank: 'reputation', ...(limit == null ? {} : { limit: limit.toString() }) },
      })
    );
  }

  async getAvailableCustodians(): Promise<CustodianMetrics[]> {
    return firstValueFrom(
      this.http.get<CustodianMetrics[]>(METRICS_URL, {
        params: { available: 'true' },
      })
    );
  }

  async getAlerts(): Promise<CustodianAlert[]> {
    return firstValueFrom(this.http.get<CustodianAlert[]>(`${METRICS_URL}/alerts`));
  }

  /**
   * The node keeps recommendations for one custodian at a time and has no list
   * for everybody. Without a custodian there is nothing to ask for, so nothing
   * is sent and the answer is empty.
   */
  async getRecommendations(custodianId?: string): Promise<CustodianRecommendation[]> {
    if (!custodianId) return [];
    return firstValueFrom(
      this.http.get<CustodianRecommendation[]>(
        `${METRICS_URL}/${encodeURIComponent(custodianId)}/recommendations`
      )
    );
  }

  clearCache(): void {
    // No-op: cache management is handled server-side
  }

  stopPeriodicReporting(): void {
    // No-op: periodic reporting is handled server-side
  }
}
