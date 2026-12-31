import 'elohim-core/register';

import { Component, computed, input, output, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 6.2% (2026-02-24)

import {
  type KeyBackupStatus,
  type NodeOperatorHostingIncome,
} from '../../../../models/identity.model';

/** How far a person's request for their own record has got. */
export type ExportState = 'idle' | 'working' | 'done' | 'nothing' | 'failed';

@Component({
  selector: 'app-profile-data-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-data-section.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    :host {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-lg);
    }
  `,
})
export class ProfileDataSectionComponent {
  readonly isAuthenticated = input(false);
  readonly nodeOperatorIncome = input<NodeOperatorHostingIncome | null>(null);
  readonly keyBackup = input<KeyBackupStatus | null>(null);

  readonly exportState = input<ExportState>('idle');

  readonly exportData = output<void>();

  readonly exportLabel = computed(() => {
    if (this.exportState() === 'working') return 'Gathering your record';
    return this.isAuthenticated() ? 'Download my record' : "Download this visit's record";
  });

  formatBackupDate(iso: string | undefined): string | null {
    const date = new Date(iso ?? '');
    return Number.isNaN(date.getTime())
      ? null
      : date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  }

  formatBackupMethod(method: KeyBackupStatus['method']): string {
    const labels = {
      'seed-phrase': 'a list of words you wrote down',
      'encrypted-file': 'a locked file',
      'hardware-backup': 'a separate key device',
      'social-recovery': 'people you trust, together',
    };
    return method ? labels[method] : 'how it was made is not recorded';
  }

  formatStorageBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }
}
