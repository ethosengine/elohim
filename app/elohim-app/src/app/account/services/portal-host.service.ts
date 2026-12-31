/**
 * Portal Host Service — wraps portal-host CRUD endpoints.
 *
 * GET  /api/v1/account/portal-hosts  → list()
 * POST /api/v1/account/portal-hosts  → add()
 * DELETE /api/v1/account/portal-hosts/:url_b64 → remove()
 *
 * The server does not carry out the two changes yet and answers 503. The
 * service says so in `error` and does not throw, so the UI can still render the current (read-only) host list.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal, computed } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { AuthService } from '@app/imagodei';

import { asSignedIn, changeFailureWords, readFailureWords } from './account-request';

import type { PortalHostView, AddPortalHostInputView } from '../models/portal-host.model';

@Injectable({ providedIn: 'root' })
export class PortalHostService {
  private readonly http = inject(HttpClient);
  private readonly auth = inject(AuthService);

  private readonly hostsSignal = signal<PortalHostView[]>([]);
  private readonly errorSignal = signal<string | null>(null);
  private readonly loadingSignal = signal(false);

  // ---------------------------------------------------------------------------
  // Public signals
  // ---------------------------------------------------------------------------

  readonly hosts = this.hostsSignal.asReadonly();
  readonly error = this.errorSignal.asReadonly();
  readonly loading = this.loadingSignal.asReadonly();
  readonly count = computed(() => this.hostsSignal().length);

  // ---------------------------------------------------------------------------
  // Read
  // ---------------------------------------------------------------------------

  async list(): Promise<void> {
    this.loadingSignal.set(true);
    this.errorSignal.set(null);
    try {
      const hosts = await firstValueFrom(
        this.http.get<PortalHostView[]>('/api/v1/account/portal-hosts', asSignedIn(this.auth))
      );
      this.hostsSignal.set(hosts);
    } catch (e) {
      this.errorSignal.set(readFailureWords(e, this.auth));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  // ---------------------------------------------------------------------------
  // Write
  // ---------------------------------------------------------------------------

  async add(input: AddPortalHostInputView): Promise<PortalHostView | null> {
    this.errorSignal.set(null);
    try {
      const created = await firstValueFrom(
        this.http.post<PortalHostView>('/api/v1/account/portal-hosts', input, asSignedIn(this.auth))
      );
      this.hostsSignal.update(hs => [created, ...hs]);
      return created;
    } catch (e) {
      this.errorSignal.set(changeFailureWords(e, this.auth));
      return null;
    }
  }

  async remove(hostUrl: string): Promise<void> {
    this.errorSignal.set(null);
    try {
      const b64 = btoa(hostUrl);
      await firstValueFrom(
        this.http.delete(`/api/v1/account/portal-hosts/${b64}`, asSignedIn(this.auth))
      );
      this.hostsSignal.update(hs => hs.filter(h => h.hostUrl !== hostUrl));
    } catch (e) {
      this.errorSignal.set(changeFailureWords(e, this.auth));
    }
  }
}
