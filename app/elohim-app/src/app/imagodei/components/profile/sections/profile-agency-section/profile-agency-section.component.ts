import 'elohim-core/register';

import { Component, computed, inject, input, output, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { FormsModule } from '@angular/forms';

import {
  type AgencyStageInfo,
  type AgencyState,
  type ConnectionStatus,
  AGENCY_STAGES,
} from '../../../../models/agency.model';
import { DoorwayRegistryService } from '../../../../services/doorway-registry.service';

// @coverage: 4.3% (2026-02-24)

@Component({
  selector: 'app-profile-agency-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [FormsModule],
  templateUrl: './profile-agency-section.component.html',
  styleUrl: '../../../identity-page.css',
  styles: `
    :host {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-lg);
    }

    h4 {
      margin: 0;
      font-size: 1rem;
      font-weight: 600;
    }

    .ways {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr));
      gap: var(--el-space-sm);
      margin: 0;
      padding: 0;
      list-style: none;
    }

    .ways li {
      display: flex;
      align-items: flex-start;
      gap: var(--el-space-xs);
      padding: var(--el-space-sm);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
    }

    .ways li > span,
    .ways .quiet {
      display: block;
    }

    .ways .here {
      border-color: var(--el-action);
      background: var(--el-action-soft);
      color: var(--el-text-strong);
    }

    .ways .here .quiet {
      color: var(--el-text);
    }
  `,
})
export class ProfileAgencySectionComponent {
  readonly agencyInfo = input.required<AgencyStageInfo>();
  readonly agencyState = input.required<AgencyState>();
  readonly connectionStatus = input.required<ConnectionStatus>();
  readonly canUpgrade = input(false);
  readonly nextStageInfo = input<AgencyStageInfo | null>(null);

  readonly isTauriApp = input(false);
  readonly graduationStatus = input<string>('idle');
  readonly graduationError = input<string>('');
  readonly isGraduationEligible = input(false);

  readonly confirmGraduation = output<string>();

  private readonly doorwayRegistry = inject(DoorwayRegistryService);
  readonly moveToNodeUrl = computed(() => {
    const doorway = this.doorwayRegistry.selectedUrl();
    return doorway ? new URL('/threshold/account#move-to-node', doorway).href : '';
  });

  graduationPassword = '';

  /** All stages in order for the progression stepper */
  readonly stages: AgencyStageInfo[] = [
    AGENCY_STAGES['visitor'],
    AGENCY_STAGES['hosted'],
    AGENCY_STAGES['app-steward'],
    AGENCY_STAGES['node-steward'],
  ];

  readonly canMoveToNode = computed(
    () => this.agencyState().currentStage === 'hosted' && !this.isTauriApp()
  );

  readonly connectionWords = computed(() => {
    switch (this.connectionStatus().state) {
      case 'connected':
      case 'syncing':
        return 'Connected';
      case 'connecting':
        return 'Connecting';
      default:
        return 'Not connected right now';
    }
  });

  onConfirmGraduation(): void {
    if (this.graduationPassword.trim()) {
      this.confirmGraduation.emit(this.graduationPassword);
      this.graduationPassword = '';
    }
  }
}
