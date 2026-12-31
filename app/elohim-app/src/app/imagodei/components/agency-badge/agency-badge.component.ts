/**
 * Agency Badge Component
 *
 * Says at a glance, in the identity menu, where a person's account lives and
 * whether it is connected, and leads to the profile page for the rest.
 */

import 'elohim-core/register';

import { Component, computed, inject, output, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { Router } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import { AgencyService } from '@app/imagodei/services/agency.service';

@Component({
  selector: 'app-agency-badge',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './agency-badge.component.html',
  styleUrl: './agency-badge.component.css',
})
export class AgencyBadgeComponent {
  private readonly agencyService = inject(AgencyService);
  private readonly holochain = inject(HolochainClientService);
  private readonly router = inject(Router);

  /** Emit when user wants to view full network details */
  readonly viewDetails = output<void>();

  /** Emit when user wants to upgrade */
  readonly upgrade = output<void>();

  readonly stageInfo = this.agencyService.stageInfo;
  readonly canUpgrade = this.agencyService.canUpgrade;

  /** The reason a connection failed is written for developers, so it is never shown here. */
  readonly connectionWords = computed(() => {
    switch (this.agencyService.connectionStatus().state) {
      case 'connected':
      case 'syncing':
        return 'Connected';
      case 'connecting':
        return 'Connecting';
      default:
        return this.holochain.notHostedHere()
          ? 'Your account is kept at another doorway'
          : 'Not connected right now';
    }
  });

  onViewDetails(): void {
    this.viewDetails.emit();
    void this.router.navigate(['/identity/profile'], { fragment: 'network' });
  }

  onUpgrade(): void {
    this.upgrade.emit();
    void this.router.navigate(['/identity/profile'], { fragment: 'upgrade' });
  }
}
