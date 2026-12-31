/**
 * AccountPackageService - Import/export account packages for human worlds.
 *
 * An account package is a portable, self-contained representation of a human's world:
 * - Identity (who they are)
 * - Content assignments (what they see, at what reach)
 * - Relationships (who they know)
 * - Stewardship (what they care for)
 *
 * This service supports:
 * - Genesis seeding (initial conditions for test humans)
 * - Account recovery (restoring from backup)
 * - Migration (moving between conductors)
 *
 * Uses the /account/* endpoints on elohim-storage (proxied via doorway).
 */

import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

import { Observable, catchError, firstValueFrom, throwError } from 'rxjs';

import { environment } from '../../../environments/environment';
import { resolveDoorwayUrl } from '../../elohim/utils/runtime-doorway';

import { AuthService } from './auth.service';

import type { AccountView } from '@app/generated/account-view';
import type {
  AccountImportResultView,
  AccountPackageInputView,
  AccountPackageView,
} from '@elohim/storage-client/generated';

// Re-export generated types for consumer convenience
export type {
  AccountImportResultView,
  AccountPackageInputView,
  AccountPackageView,
  AccountIdentityView,
  ContentAssignmentView,
  RelationshipSeedView,
  StewardshipSeedView,
  PackageManifestView,
} from '@elohim/storage-client/generated';

/** What the server holds about the signed-in person, as they can take it away. */
export interface OwnRecord {
  exportedAt: string;
  signedInAs: string | null;
  /** Their profile, or null when they have not made one. */
  profile: unknown;
  /** Keys, devices, relationships and recovery, as the account page shows them. */
  account: AccountView;
}

@Injectable({
  providedIn: 'root',
})
export class AccountPackageService {
  /** Base URL for storage API (doorway proxies to elohim-storage) */
  private readonly baseUrl: string;

  private readonly http = inject(HttpClient);
  private readonly auth = inject(AuthService);

  constructor() {
    // Same rule as StorageApiService: a browser talks to its serving origin,
    // a native shell to its configured sidecar or doorway.
    this.baseUrl = resolveDoorwayUrl(
      environment.holochain?.storageUrl ??
        (environment as unknown as { client?: { doorwayUrl?: string } }).client?.doorwayUrl
    );
  }

  /**
   * The signed-in person's own record.
   *
   * It is asked for with their sign-in, so the server decides whose it is;
   * nothing is taken from a visitor session kept in this browser. It rejects
   * rather than returning part of a record, so a file is only ever offered when
   * it is whole.
   */
  async exportOwnRecord(): Promise<OwnRecord> {
    const token = this.auth.token();
    if (!token) throw new Error('Sign in to export your record.');
    const asSignedIn = { headers: { Authorization: `Bearer ${token}` } };

    const [profile, account] = await Promise.all([
      firstValueFrom(this.http.get<unknown>('/api/v1/identity/me', asSignedIn)).catch(
        (error: unknown) => {
          if (error instanceof HttpErrorResponse && error.status === 404) return null;
          throw error;
        }
      ),
      firstValueFrom(this.http.get<AccountView>('/api/v1/account', asSignedIn)),
    ]);

    return {
      exportedAt: new Date().toISOString(),
      signedInAs: this.auth.identifier(),
      profile,
      account,
    };
  }

  /**
   * Import an account package into elohim-storage.
   *
   * Orchestrates content reach updates, relationship creation,
   * and stewardship allocation creation for the given human.
   */
  importPackage(pkg: AccountPackageInputView): Observable<AccountImportResultView> {
    return this.http.post<AccountImportResultView>(`${this.baseUrl}/account/import`, pkg).pipe(
      catchError((error: unknown) => {
        console.error('[AccountPackageService] Import failed:', error);
        return throwError(() => error);
      })
    );
  }

  /**
   * Export an account package for a human, for seeding and migration tools. For
   * a person taking their own data away, use {@link exportOwnRecord}.
   *
   * Assembles the human's current world state into a portable package:
   * content assignments, relationships, stewardship allocations.
   */
  exportPackage(humanId: string): Observable<AccountPackageView> {
    return this.http
      .get<AccountPackageView>(`${this.baseUrl}/account/export/${encodeURIComponent(humanId)}`)
      .pipe(
        catchError((error: unknown) => {
          console.error('[AccountPackageService] Export failed:', error);
          return throwError(() => error);
        })
      );
  }
}
