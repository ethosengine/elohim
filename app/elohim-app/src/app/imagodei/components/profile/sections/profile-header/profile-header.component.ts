import 'elohim-core/register';

import { Component, input, computed, signal, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 5.9% (2026-02-24)

import {
  type HumanProfile,
  type IdentityMode,
  getInitials,
} from '../../../../models/identity.model';

const MODE_LABELS: Record<IdentityMode, string> = {
  anonymous: 'Visiting',
  session: 'Visiting',
  hosted: 'Account at a doorway',
  steward: 'Account on your own device',
  migrating: 'Account on the move',
};

@Component({
  selector: 'app-profile-header',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-header.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    .who {
      display: flex;
      flex-wrap: wrap;
      align-items: flex-start;
      gap: var(--el-space-md);
    }

    .avatar {
      display: grid;
      flex: none;
      place-items: center;
      inline-size: 4rem;
      block-size: 4rem;
      border-radius: var(--el-radius-pill);
      background: var(--el-action-soft);
      color: var(--el-action);
      font-size: 1.5rem;
      font-weight: 500;
    }

    .who .stack {
      flex: 1 1 14rem;
      gap: var(--el-space-xs);
    }

    h2 {
      overflow-wrap: anywhere;
    }

    code {
      overflow-wrap: anywhere;
    }
  `,
})
export class ProfileHeaderComponent {
  readonly displayName = input.required<string>();
  readonly mode = input.required<IdentityMode>();
  readonly profile = input<HumanProfile | null>(null);
  readonly did = input<string | null>(null);

  readonly initials = computed(() => getInitials(this.displayName()));
  readonly modeLabel = computed(() => MODE_LABELS[this.mode()]);
  readonly didCopied = signal(false);

  async copyDid(): Promise<void> {
    const did = this.did();
    if (!did) return;
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: runs from a click, inside try/catch
      await navigator.clipboard.writeText(did);
      this.didCopied.set(true);
    } catch {
      // No clipboard here: the button keeps saying "Copy", and the address stays selectable.
    }
  }

  truncateDid(did: string): string {
    if (did.length <= 32) return did;
    return `${did.substring(0, 20)}...${did.substring(did.length - 8)}`;
  }
}
