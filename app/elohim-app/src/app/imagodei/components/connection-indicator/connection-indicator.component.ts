import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, signal } from '@angular/core';

// @coverage: 72.2% (2026-02-24)

import 'elohim-core/register';

import { HolochainClientService } from '@app/elohim/services/holochain-client.service';

import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { IdentityService } from '../../services/identity.service';
import { TauriAuthService } from '../../services/tauri-auth.service';

export interface ConnectionNotice {
  label: string;
  detail: string;
  /** An <elohim-icon> name */
  icon: string;
}

/**
 * Says something about the connection only when a person needs to know: it is
 * lost, coming back, or moving to their own device. A connection that works,
 * or is still being made, is not news, and then there is nothing in the bar.
 */
@Component({
  selector: 'app-connection-indicator',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './connection-indicator.component.html',
  styleUrls: ['./connection-indicator.component.css'],
})
export class ConnectionIndicatorComponent {
  private readonly identityService = inject(IdentityService);
  private readonly doorwayRegistry = inject(DoorwayRegistryService);
  private readonly holochainService = inject(HolochainClientService);
  private readonly tauriAuth = inject(TauriAuthService);

  readonly expanded = signal(false);

  readonly notice = computed<ConnectionNotice | null>(() => {
    if (this.tauriAuth.graduationStatus() === 'confirming') {
      return {
        label: 'Moving to your device',
        detail: 'Your account is moving from your host to this device. Keep this window open.',
        icon: 'sync',
      };
    }

    // Someone who has not signed in keeps nothing on the network to lose.
    const mode = this.identityService.mode();
    if (mode === 'anonymous' || mode === 'session') return null;

    const state = this.holochainService.state();
    if (state === 'reconnecting') {
      return {
        label: 'Reconnecting',
        detail: 'The connection was lost and is being made again.',
        icon: 'sync',
      };
    }
    if (state === 'error') {
      const host = this.doorwayRegistry.selected()?.doorway?.name;
      const who = host ? `${host} could not connect you` : 'You could not be connected';
      return {
        label: 'Limited connection',
        detail: `${who} to the network. You can read, but some things may not save or update.`,
        icon: 'cloud_off',
      };
    }
    return null;
  });

  toggleExpanded(): void {
    this.expanded.update(open => !open);
  }
}
