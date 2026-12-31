/**
 * Hosting Account Service
 *
 * Fetches the hosted human's account details from the doorway's
 * GET /auth/account endpoint. Provides resource usage signals
 * for display in the profile hosting section.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

// @coverage: 3.7% (2026-02-24)

import { firstValueFrom } from 'rxjs';

import { AuthService } from './auth.service';
import { DoorwayRegistryService } from './doorway-registry.service';

import type { HostingAccount } from '../models/hosting-account.model';

const SIGNED_OUT = 'Sign in to see what your doorway keeps for you.';
const NOT_LOADED = 'We could not reach your doorway just now. Try again in a moment.';

@Injectable({ providedIn: 'root' })
export class HostingAccountService {
  // ===========================================================================
  // Dependencies
  // ===========================================================================

  private readonly http = inject(HttpClient);
  private readonly authService = inject(AuthService);
  private readonly doorwayRegistry = inject(DoorwayRegistryService);

  // ===========================================================================
  // State
  // ===========================================================================

  private readonly accountSignal = signal<HostingAccount | null>(null);
  private readonly loadingSignal = signal(false);
  private readonly errorSignal = signal<string | null>(null);

  // ===========================================================================
  // Public Signals (read-only)
  // ===========================================================================

  readonly account = this.accountSignal.asReadonly();
  readonly isLoading = this.loadingSignal.asReadonly();
  readonly error = this.errorSignal.asReadonly();

  // ===========================================================================
  // Operations
  // ===========================================================================

  /**
   * Read the account from the person's doorway. Null means it was not read, and
   * `error` says why in words for the person.
   */
  async loadAccount(): Promise<HostingAccount | null> {
    const doorwayUrl = this.doorwayRegistry.selectedUrl();
    const token = this.authService.token();

    if (!doorwayUrl || !token) {
      this.errorSignal.set(token ? NOT_LOADED : SIGNED_OUT);
      return null;
    }

    this.loadingSignal.set(true);
    this.errorSignal.set(null);

    try {
      const account = await firstValueFrom(
        this.http.get<HostingAccount>(`${doorwayUrl}/auth/account`, {
          headers: {
            Authorization: `Bearer ${token}`,
          },
        })
      );

      this.accountSignal.set(account);
      return account;
    } catch (err) {
      console.warn('[HostingAccountService] Account could not be loaded:', err);
      this.errorSignal.set(this.authService.isAuthenticated() ? NOT_LOADED : SIGNED_OUT);
      return null;
    } finally {
      this.loadingSignal.set(false);
    }
  }

  clearAccount(): void {
    this.accountSignal.set(null);
    this.errorSignal.set(null);
  }
}
