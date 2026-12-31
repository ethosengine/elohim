import 'elohim-core/register';

import { Component, computed, input, output, signal, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 7.7% (2026-02-24)

import { type EdgeNodeDisplayInfo } from '@app/elohim/models/holochain-connection.model';

import {
  type AgencyState,
  type ConnectionStatus,
  type DataLocation,
  type DataResidencyItem,
} from '../../../../models/agency.model';
import { type IdentityMode } from '../../../../models/identity.model';

const PLACES: Record<DataLocation, string> = {
  'browser-memory': 'In this browser',
  'browser-storage': 'In this browser',
  'hosted-server': 'At your doorway',
  'local-holochain': 'On your device',
  dht: 'Across the network',
  'encrypted-backup': 'In a locked copy',
};

@Component({
  selector: 'app-profile-network-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-network-section.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    :host {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-lg);
    }

    summary {
      min-block-size: 24px;
      cursor: pointer;
    }

    details[open] summary {
      margin-block-end: var(--el-space-sm);
    }

    details .actions {
      margin-block-start: var(--el-space-sm);
    }
  `,
})
export class ProfileNetworkSectionComponent {
  readonly agencyState = input.required<AgencyState>();
  readonly connectionStatus = input.required<ConnectionStatus>();
  readonly edgeNodeInfo = input.required<EdgeNodeDisplayInfo>();
  readonly mode = input<IdentityMode>('hosted');
  /** The doorway said it does not keep this account, and will say so again. */
  readonly notHostedHere = input(false);

  readonly reconnect = output<void>();
  readonly copied = signal(false);

  readonly isConnected = computed(() => this.connectionStatus().state === 'connected');

  /** A visitor never asked to be connected, so there is nothing to put right. */
  readonly showConnectionProblem = computed(() => {
    const { state } = this.connectionStatus();
    const visiting = this.mode() === 'anonymous' || this.mode() === 'session';
    return !visiting && (state === 'error' || state === 'offline');
  });

  /**
   * What the missing connection means for the person. The reason itself is written for
   * developers, so it is never shown.
   */
  readonly problem = computed(() =>
    this.notHostedHere()
      ? {
          heading: 'Your account is kept at another doorway',
          words:
            'You can read here. To change things that are yours, come in through the doorway that keeps your account.',
          canRetry: false,
        }
      : {
          heading: 'You are not connected right now',
          words: 'You can still read. New work may not be saved until the connection is back.',
          canRetry: true,
        }
  );

  place(item: DataResidencyItem): string {
    return PLACES[item.location];
  }

  truncateHash(hash: string | null): string {
    if (!hash) return '';
    if (hash.length <= 16) return hash;
    return `${hash.substring(0, 8)}...${hash.substring(hash.length - 4)}`;
  }

  async copyToClipboard(value: string): Promise<void> {
    try {
      // eslint-disable-next-line no-restricted-syntax -- runs from a click, inside try/catch, never during SSR
      await navigator.clipboard.writeText(value);
      this.copied.set(true);
    } catch {
      // No clipboard here: the button keeps saying "Copy".
    }
  }
}
