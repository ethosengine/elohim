import 'elohim-core/register';

import { Component, computed, input, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 4.2% (2026-02-24)

import {
  type HostingAccount,
  type UsageLevel,
  getUsageLevel,
} from '../../../../models/hosting-account.model';

interface Use {
  id: string;
  label: string;
  words: string;
  percent: number;
  level: UsageLevel;
  /** False when the doorway set no limit, so there is no share to draw. */
  limited: boolean;
}

@Component({
  selector: 'app-profile-hosting-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-hosting-section.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    .use {
      display: grid;
      gap: var(--el-space-2xs);
    }

    meter {
      inline-size: 100%;
      block-size: 0.75rem;
    }
  `,
})
export class ProfileHostingSectionComponent {
  readonly account = input.required<HostingAccount>();
  readonly doorwayUrl = input<string | null>(null);

  readonly uses = computed<Use[]>(() => {
    const account = this.account();
    const bytes = (value: number): string => this.formatBytes(value);
    const count = (value: number): string => value.toLocaleString();
    return [
      this.use(
        'storage',
        'Room for your things',
        account.storageBytes,
        account.storageLimit,
        bytes
      ),
      this.use(
        'reads',
        'Things looked up today',
        account.projectionQueries,
        account.dailyQueryLimit,
        count
      ),
      this.use(
        'sent',
        'Sent and received today',
        account.bandwidthBytes,
        account.dailyBandwidthLimit,
        bytes
      ),
    ];
  });

  readonly accountUrl = computed(() => {
    const url = this.doorwayUrl();
    return url ? `${url}/threshold/account` : null;
  });

  readonly keys = computed(() => {
    const { isSteward, keyExported } = this.account();
    if (isSteward) return 'On your own device';
    return keyExported ? 'At the doorway, and you have a copy' : 'At the doorway';
  });

  formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  formatDate(iso: string | null): string {
    const date = new Date(iso ?? '');
    return Number.isNaN(date.getTime())
      ? 'Not recorded'
      : date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  }

  private use(
    id: string,
    label: string,
    used: number,
    limit: number,
    show: (value: number) => string
  ): Use {
    const limited = limit > 0;
    const percent = limited ? Math.min(100, (used / limit) * 100) : 0;
    return {
      id,
      label,
      words: limited ? `${show(used)} of ${show(limit)}` : show(used),
      percent,
      level: getUsageLevel(percent),
      limited,
    };
  }
}
