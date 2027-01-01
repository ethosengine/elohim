/**
 * ProfileComponent - who a person is here, where their account lives, and what is
 * kept about them, one tab each. The address may name a tab: #network, #upgrade, #data.
 */

import 'elohim-core/register';

import {
  Component,
  OnInit,
  OnDestroy,
  inject,
  signal,
  computed,
  effect,
  untracked,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterModule, ActivatedRoute } from '@angular/router';

// @coverage: 69.2% (2026-03-03)

import { takeUntil } from 'rxjs/operators';

import { Subject } from 'rxjs';

import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import {
  type UpdateProfileRequest,
  type ProfileReach,
  getReachLabel,
  getReachDescription,
} from '@app/imagodei/models/identity.model';
import {
  type DiscoveryResult,
  getResultIcon,
} from '@app/lamad/quiz-engine/models/discovery-assessment.model';
import { DiscoveryAttestationService } from '@app/lamad/quiz-engine/services/discovery-attestation.service';

import { eprToUniversalHref } from '@elohim/service';

import { AGENCY_STAGES, type AgencyStageInfo } from '../../models/agency.model';
import { AccountPackageService } from '../../services/account-package.service';
import { AgencyService } from '../../services/agency.service';
import { AuthService } from '../../services/auth.service';
import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { HostingAccountService } from '../../services/hosting-account.service';
import { IdentityService } from '../../services/identity.service';
import { SessionHumanService } from '../../services/session-human.service';
import { TauriAuthService } from '../../services/tauri-auth.service';

import { ProfileAgencySectionComponent } from './sections/profile-agency-section/profile-agency-section.component';
import { ProfileAttestationsSectionComponent } from './sections/profile-attestations-section/profile-attestations-section.component';
import {
  ProfileDataSectionComponent,
  type ExportState,
} from './sections/profile-data-section/profile-data-section.component';
import { ProfileDiscoverySectionComponent } from './sections/profile-discovery-section/profile-discovery-section.component';
import {
  ProfileDoorwaysSectionComponent,
  type DoorwayCheck,
} from './sections/profile-doorways-section/profile-doorways-section.component';
import { ProfileHeaderComponent } from './sections/profile-header/profile-header.component';
import { ProfileHostingSectionComponent } from './sections/profile-hosting-section/profile-hosting-section.component';
import { ProfileIdentitySectionComponent } from './sections/profile-identity-section/profile-identity-section.component';
import { ProfileNetworkSectionComponent } from './sections/profile-network-section/profile-network-section.component';

export type ProfileTab = 'identity' | 'network' | 'data';

const SOMEONE_ELSE =
  'Someone else has signed in on this device, so the form was closed and nothing was saved.';

const NOT_SAVED = 'Your profile was not saved. What you wrote is still here, so you can try again.';

@Component({
  selector: 'app-profile',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [
    FormsModule,
    RouterModule,
    ProfileHeaderComponent,
    ProfileIdentitySectionComponent,
    ProfileDiscoverySectionComponent,
    ProfileAttestationsSectionComponent,
    ProfileAgencySectionComponent,
    ProfileDoorwaysSectionComponent,
    ProfileHostingSectionComponent,
    ProfileNetworkSectionComponent,
    ProfileDataSectionComponent,
  ],
  templateUrl: './profile.component.html',
  styleUrl: '../identity-page.css',
  styles: `
    .parts {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-lg);
    }

    /* Stays in the page so that it is announced, and takes no room while empty. */
    .announce:empty {
      display: none;
    }

    .announce .notice {
      display: block;
    }
  `,
})
export class ProfileComponent implements OnInit, OnDestroy {
  private readonly identityService = inject(IdentityService);
  private readonly authService = inject(AuthService);
  private readonly agencyService = inject(AgencyService);
  private readonly discoveryService = inject(DiscoveryAttestationService);
  private readonly doorwayRegistry = inject(DoorwayRegistryService);
  private readonly hostingAccountService = inject(HostingAccountService);
  private readonly tauriAuth = inject(TauriAuthService);
  private readonly holochainService = inject(HolochainClientService);
  private readonly sessionHumanService = inject(SessionHumanService);
  private readonly accountPackage = inject(AccountPackageService);
  private readonly route = inject(ActivatedRoute);
  private readonly eprNav = inject(EprNavService);
  private readonly destroy$ = new Subject<void>();

  readonly lamadProfileHref = '/lamad/me'; // route-literal-ok: sanctioned cross-bundle mount link (elohim-app gospel), not a minted content link

  // ==========================================================================
  // Tab State
  // ==========================================================================

  readonly tabs: readonly { id: ProfileTab; label: string }[] = [
    { id: 'identity', label: 'About you' },
    { id: 'network', label: 'Your account' },
    { id: 'data', label: 'Your data' },
  ];

  readonly activeTab = signal<ProfileTab>('identity');

  // ==========================================================================
  // Component State
  // ==========================================================================

  readonly isEditing = signal(false);
  readonly isSaving = signal(false);
  readonly error = signal<string | null>(null);
  readonly successMessage = signal<string | null>(null);
  readonly hostingFailed = signal(false);
  readonly doorwayCheck = signal<DoorwayCheck>({ state: 'idle' });
  readonly exportState = signal<ExportState>('idle');

  /** Whose words are in the form. */
  private editingFor: string | null = null;

  form = {
    displayName: '',
    bio: '',
    affinities: '',
    location: '',
    profileReach: 'community' as ProfileReach,
  };

  // ==========================================================================
  // Identity Signals
  // ==========================================================================

  readonly profile = this.identityService.profile;
  readonly displayName = this.identityService.displayName;
  readonly mode = this.identityService.mode;
  readonly isAuthenticated = this.identityService.isAuthenticated;
  readonly attestations = this.identityService.attestations;
  readonly isLoading = this.identityService.isLoading;
  readonly did = this.identityService.did;
  readonly identifier = this.authService.identifier;
  readonly identityState = this.identityService.identity;
  readonly profileFailed = computed(() => this.identityService.error() !== null);

  // ==========================================================================
  // Agency Signals
  // ==========================================================================

  readonly agencyStage = this.agencyService.currentStage;
  readonly agencyInfo = this.agencyService.stageInfo;
  readonly canUpgrade = this.agencyService.canUpgrade;
  readonly agencyState = this.agencyService.agencyState;
  readonly connectionStatus = this.agencyService.connectionStatus;

  // ==========================================================================
  // Graduation Signals
  // ==========================================================================

  readonly isTauriApp = this.tauriAuth.isTauri;
  readonly graduationStatus = this.tauriAuth.graduationStatus;
  readonly graduationError = this.tauriAuth.graduationError;
  readonly isGraduationEligible = this.tauriAuth.isGraduationEligible;

  // ==========================================================================
  // Discovery Signals
  // ==========================================================================

  readonly allDiscoveryResults = this.discoveryService.results;
  readonly featuredDiscoveryResults = this.discoveryService.featuredResults;

  // ==========================================================================
  // Hosting Account Signals
  // ==========================================================================

  readonly hostingAccount = this.hostingAccountService.account;

  // ==========================================================================
  // Doorway Signals
  // ==========================================================================

  readonly registeredDoorways = this.doorwayRegistry.doorwaysWithHealth;
  readonly activeDoorway = computed(() => this.doorwayRegistry.selected()?.doorway ?? null);

  readonly doorwayRegistrationContext = computed(() => {
    if (!this.isAuthenticated()) return null;
    const profile = this.profile();
    return {
      identifier: this.authService.identifier(),
      registeredSince: profile?.createdAt ?? null,
      credentialStorage: this.edgeNodeInfo().hasStoredCredentials ? ('browser' as const) : null,
    };
  });

  // ==========================================================================
  // Computed
  // ==========================================================================

  readonly canEdit = computed(() => {
    const mode = this.mode();
    const isNetworkMode = mode === 'hosted' || mode === 'steward';
    return isNetworkMode && this.isAuthenticated();
  });

  readonly edgeNodeInfo = computed(() => this.holochainService.getDisplayInfo());

  readonly notHostedHere = computed(() => this.holochainService.notHostedHere());

  readonly nextStageInfo = computed<AgencyStageInfo | null>(() => {
    const nextStage = this.agencyService.agencyState().migrationTarget;
    if (!nextStage) return null;
    return AGENCY_STAGES[nextStage];
  });

  /** Whether the user is in a non-visitor mode (has at least a session) */
  readonly isNetworkUser = computed(() => {
    const mode = this.mode();
    return mode === 'hosted' || mode === 'steward';
  });

  readonly reachOptions: { value: ProfileReach; label: string; description: string }[] = [
    {
      value: 'community',
      label: getReachLabel('community'),
      description: getReachDescription('community'),
    },
    {
      value: 'public',
      label: getReachLabel('public'),
      description: getReachDescription('public'),
    },
    {
      value: 'trusted',
      label: getReachLabel('trusted'),
      description: getReachDescription('trusted'),
    },
    {
      value: 'private',
      label: getReachLabel('private'),
      description: getReachDescription('private'),
    },
  ];

  constructor() {
    // Another tab may sign someone else in. What the first person wrote must
    // not be saved as the second.
    effect(() => {
      const humanId = this.authService.humanId();
      untracked(() => {
        if (!this.isEditing() || !humanId || humanId === this.editingFor) return;
        this.isEditing.set(false);
        this.error.set(SOMEONE_ELSE);
      });
    });
  }

  // ==========================================================================
  // Lifecycle
  // ==========================================================================

  ngOnInit(): void {
    void this.loadProfile();
    void this.loadDoorways();
    void this.loadHostingAccount();

    this.route.fragment.pipe(takeUntil(this.destroy$)).subscribe(fragment => {
      if (fragment === 'network' || fragment === 'upgrade') {
        this.activeTab.set('network');
      } else if (fragment === 'data') {
        this.activeTab.set('data');
      }
    });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  // ==========================================================================
  // Tab Navigation
  // ==========================================================================

  selectTab(tab: ProfileTab): void {
    this.activeTab.set(tab);
  }

  // ==========================================================================
  // Actions
  // ==========================================================================

  async loadProfile(): Promise<void> {
    try {
      await this.identityService.getCurrentHuman();
    } catch (error) {
      console.warn('[Profile] Non-critical profile refresh failed:', error);
    }
  }

  async loadHostingAccount(): Promise<void> {
    if (this.mode() !== 'hosted') return;
    this.hostingFailed.set(false);
    try {
      this.hostingFailed.set((await this.hostingAccountService.loadAccount()) === null);
    } catch {
      this.hostingFailed.set(true);
    }
  }

  private async loadDoorways(): Promise<void> {
    try {
      await this.doorwayRegistry.loadDoorways();
      await this.doorwayRegistry.refreshHealth();
    } catch (error) {
      console.warn('[Profile] Non-critical doorway refresh failed:', error);
    }
  }

  startEditing(): void {
    const profile = this.profile();
    if (profile) {
      this.form = {
        displayName: profile.displayName,
        bio: profile.bio ?? '',
        affinities: profile.affinities?.join(', ') ?? '',
        location: profile.location ?? '',
        profileReach: profile.profileReach ?? 'community',
      };
    }
    this.editingFor = this.authService.humanId();
    this.isEditing.set(true);
    this.error.set(null);
    this.successMessage.set(null);
  }

  cancelEditing(): void {
    this.isEditing.set(false);
    this.error.set(null);
  }

  async saveProfile(): Promise<void> {
    if (!this.form.displayName.trim()) {
      this.error.set('Your profile needs a name.');
      return;
    }

    this.isSaving.set(true);
    this.error.set(null);

    try {
      const request: UpdateProfileRequest = {
        displayName: this.form.displayName.trim(),
        // An empty field is sent as empty; left out, the server keeps the old words.
        bio: this.form.bio.trim(),
        affinities: this.parseAffinities(this.form.affinities),
        location: this.form.location.trim(),
        profileReach: this.form.profileReach,
      };

      await this.identityService.updateProfile(request);

      this.isEditing.set(false);
      this.successMessage.set('Your profile is saved.');
    } catch {
      this.error.set(NOT_SAVED);
    } finally {
      this.isSaving.set(false);
    }
  }

  async confirmGraduation(password: string): Promise<void> {
    const success = await this.tauriAuth.confirmStewardship(password);
    if (success) {
      this.successMessage.set('Your keys are now on your own device.');
    }
  }

  clearMessages(): void {
    this.error.set(null);
    this.successMessage.set(null);
  }

  // ==========================================================================
  // Event Handlers (from sub-components)
  // ==========================================================================

  navigateToDiscovery(): void {
    this.eprNav.navigate('/lamad/search?q=discovery'); // route-literal-ok: sanctioned EprNavService cross-bundle mount nav (elohim-app gospel), not a minted content link
  }

  navigateToResource(contentNodeId: string): void {
    this.eprNav.navigate(eprToUniversalHref({ id: contentNodeId, tier: 'head' }));
  }

  getBadgeColor(result: DiscoveryResult): string {
    return this.discoveryService.getBadgeDisplay(result).color;
  }

  getDiscoveryCategoryIcon(result: DiscoveryResult): string {
    return getResultIcon(result);
  }

  setDoorwayAsPrimary(doorwayUrl: string): void {
    this.doorwayRegistry.selectDoorwayByUrl(doorwayUrl);
  }

  /** Ask an address whether it is a doorway, and tell the section what it said. */
  async validateDoorway(url: string): Promise<void> {
    this.doorwayCheck.set({ state: 'checking' });
    const answer = await this.doorwayRegistry.validateDoorway(url);
    this.doorwayCheck.set(
      answer.isValid && answer.doorway
        ? { state: 'found', url: answer.doorway.url }
        : { state: 'not-found' }
    );
  }

  /** The registry takes up a doorway only once that address has proved it is one. */
  async addDoorway(url: string): Promise<void> {
    this.doorwayCheck.set({ state: 'checking' });
    const added = await this.doorwayRegistry.selectProbedDoorwayUrl(url, true);
    this.doorwayCheck.set({ state: added ? 'added' : 'not-found' });
  }

  clearDoorwayCheck(): void {
    this.doorwayCheck.set({ state: 'idle' });
  }

  async reconnect(): Promise<void> {
    await this.holochainService.disconnect();
    await this.holochainService.connect();
  }

  /**
   * Give a person their own record as a file. Someone signed in gets the record their
   * account holds; a visitor gets what this browser kept for the visit.
   */
  async exportData(): Promise<void> {
    this.exportState.set('working');
    try {
      const record = this.authService.isAuthenticated()
        ? await this.accountPackage.exportOwnRecord()
        : this.sessionHumanService.prepareMigration();
      if (!record) {
        this.exportState.set('nothing');
        return;
      }
      this.download(record);
      this.exportState.set('done');
    } catch {
      this.exportState.set('failed');
    }
  }

  private download(record: unknown): void {
    const url = URL.createObjectURL(
      new Blob([JSON.stringify(record, null, 2)], { type: 'application/json' })
    );
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: only reachable from exportData(), which runs from a click and never during SSR render
    const link = document.createElement('a');
    link.href = url;
    link.download = 'my-elohim-record.json';
    link.click();
    URL.revokeObjectURL(url);
  }

  private parseAffinities(input: string): string[] {
    return input
      .split(',')
      .map(s => s.trim().toLowerCase())
      .filter(s => s.length > 0);
  }
}
