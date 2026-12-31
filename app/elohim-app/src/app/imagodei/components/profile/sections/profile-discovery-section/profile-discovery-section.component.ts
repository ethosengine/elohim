import 'elohim-core/register';

import { Component, inject, input, output, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { Router } from '@angular/router';

// @coverage: 100.0% (2026-03-03)

import {
  type DiscoveryResult,
  getFrameworkDisplayName,
  getResultIcon,
} from '@app/lamad/quiz-engine/models/discovery-assessment.model';
import { DiscoveryAttestationService } from '@app/lamad/quiz-engine/services/discovery-attestation.service';

import { eprToUniversalHref } from '@elohim/service';

@Component({
  selector: 'app-profile-discovery-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-discovery-section.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    .discovery-card {
      flex-wrap: wrap;
      justify-content: flex-start;
      inline-size: 100%;
      padding: var(--el-space-sm);
      text-align: start;
    }

    .words {
      display: grid;
      flex: 1 1 10rem;
    }

    /* The colour comes with the result, so it marks the edge and never carries the words. */
    .discovery-hex-badge {
      border-inline-start: 4px solid var(--badge-color, var(--el-border-strong));
    }
  `,
})
export class ProfileDiscoverySectionComponent {
  private readonly discoveryService = inject(DiscoveryAttestationService);
  private readonly router = inject(Router);

  readonly results = input.required<DiscoveryResult[]>();

  readonly navigateToDiscovery = output<void>();

  getFrameworkName(result: DiscoveryResult): string {
    return getFrameworkDisplayName(result.framework);
  }

  getCategoryIcon(result: DiscoveryResult): string {
    return getResultIcon(result);
  }

  getBadgeColor(result: DiscoveryResult): string {
    return this.discoveryService.getBadgeDisplay(result).color;
  }

  hasLink(result: DiscoveryResult): boolean {
    return !!result.contentNodeId;
  }

  navigateToResult(result: DiscoveryResult): void {
    if (result.contentNodeId) {
      // The shell owns the universal address, so an in-bundle navigation is right.
      void this.router.navigateByUrl(
        eprToUniversalHref({ id: result.contentNodeId, tier: 'head' })
      );
    } else {
      this.navigateToDiscovery.emit();
    }
  }
}
