import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, ActivatedRoute } from '@angular/router';
import { signal, type WritableSignal } from '@angular/core';

import { EMPTY, of } from 'rxjs';

import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import { DiscoveryAttestationService } from '@app/lamad/quiz-engine/services/discovery-attestation.service';

import type { HumanProfile } from '../../models/identity.model';
import { AccountPackageService } from '../../services/account-package.service';
import { AgencyService } from '../../services/agency.service';
import { AuthService } from '../../services/auth.service';
import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { HostingAccountService } from '../../services/hosting-account.service';
import { IdentityService } from '../../services/identity.service';
import { SessionHumanService } from '../../services/session-human.service';
import { TauriAuthService } from '../../services/tauri-auth.service';
import { ProfileComponent } from './profile.component';
import { vi } from 'vitest';

describe('ProfileComponent', () => {
  let component: ProfileComponent;
  let fixture: ComponentFixture<ProfileComponent>;
  let mockIdentityService: any;
  let mockAgencyService: any;
  let mockDiscoveryService: any;
  let mockRouter: any;
  let mockEprNav: any;
  let mockAccountPackage: any;
  let mockRegistry: any;
  let signedInAs: WritableSignal<string | null>;

  const mockProfile: HumanProfile = {
    id: 'human-123',
    displayName: 'Test User',
    bio: 'Test bio',
    affinities: ['learning', 'philosophy'],
    location: 'Test Location',
    profileReach: 'community',
    createdAt: '2024-01-01T00:00:00Z',
    updatedAt: '2024-01-01T00:00:00Z',
  };

  beforeEach(async () => {
    signedInAs = signal('human-123');
    mockIdentityService = {
      getCurrentHuman: vi.fn(),
      updateProfile: vi.fn(),
      profile: signal(mockProfile),
      displayName: signal('Test User'),
      mode: signal('hosted'),
      isAuthenticated: signal(true),
      attestations: signal([]),
      isLoading: signal(false),
      error: signal<string | null>(null),
      did: signal('did:web:hosted.elohim.host:humans:human-123'),
      identity: signal({
        mode: 'hosted',
        isAuthenticated: true,
        humanId: 'human-123',
        displayName: 'Test User',
        agentPubKey: null,
        did: 'did:web:hosted.elohim.host:humans:human-123',
        profile: mockProfile,
        attestations: [],
        agencyStage: 'hosted',
        keyLocation: 'custodial',
        canExportKeys: false,
        keyBackup: null,
        isLocalConductor: false,
        conductorUrl: null,
        linkedSessionId: null,
        hasPendingMigration: false,
        hostingCost: null,
        nodeOperatorIncome: null,
        isLoading: false,
        error: null,
      }),
    };
    mockIdentityService.getCurrentHuman.mockReturnValue(Promise.resolve(mockProfile));
    mockIdentityService.updateProfile.mockReturnValue(Promise.resolve(mockProfile));

    mockAgencyService = {
      currentStage: signal('hosted'),
      stageInfo: signal({
        stage: 'hosted',
        description: 'Test',
        label: 'Hosted User',
        icon: 'cloud',
        tagline: 'Keys held by Elohim',
        benefits: [],
        limitations: [],
        order: 2,
      }),
      canUpgrade: signal(false),
      agencyState: signal({
        currentStage: 'hosted',
        keys: [],
        dataResidency: [],
        migrationTarget: null,
        connectionStatus: { state: 'offline', label: 'Offline' },
        stageInfo: {
          stage: 'hosted',
          label: 'Hosted User',
          tagline: 'Keys held by Elohim',
          description: 'Test',
          icon: 'cloud',
          benefits: [],
          limitations: [],
          order: 2,
        },
        hasStoredCredentials: false,
        migrationAvailable: false,
      }),
      connectionStatus: signal({
        state: 'offline',
        label: 'Offline',
        description: 'Not connected',
      }),
    };

    mockDiscoveryService = {
      toggleFeatured: vi.fn(),
      getBadgeDisplay: vi.fn(),
      featuredResults: signal([]),
      results: signal([]),
    };
    mockDiscoveryService.getBadgeDisplay.mockReturnValue({
      label: 'ISTP',
      icon: '🔧',
      color: '#8B5CF6',
    });

    mockRouter = {
      navigate: vi.fn(),
      events: EMPTY,
      createUrlTree: vi.fn(),
      serializeUrl: vi.fn(),
    };
    mockRouter.navigate.mockReturnValue(Promise.resolve(true));

    mockAccountPackage = { exportOwnRecord: vi.fn() };
    mockRegistry = {
      selected: signal(null),
      selectedUrl: vi.fn().mockReturnValue(null),
      validateDoorway: vi.fn(),
      selectProbedDoorwayUrl: vi.fn(),
    };
    mockEprNav = { navigate: vi.fn(), ownsPath: vi.fn(), recordHandoff: vi.fn() };

    await TestBed.configureTestingModule({
      imports: [ProfileComponent],
      providers: [
        { provide: IdentityService, useValue: mockIdentityService },
        { provide: AgencyService, useValue: mockAgencyService },
        { provide: DiscoveryAttestationService, useValue: mockDiscoveryService },
        { provide: Router, useValue: mockRouter },
        { provide: AccountPackageService, useValue: mockAccountPackage },
        {
          provide: AuthService,
          useValue: {
            isAuthenticated: vi.fn().mockReturnValue(true),
            humanId: signedInAs,
            identifier: signal('ruth@alpha.example'),
          },
        },
        {
          provide: SessionHumanService,
          useValue: { hasSession: signal(false), getSession: vi.fn().mockReturnValue(null) },
        },
        {
          provide: DoorwayRegistryService,
          useValue: mockRegistry,
        },
        {
          provide: HolochainClientService,
          useValue: {
            isConnected: signal(true),
            getDisplayInfo: vi.fn(),
            notHostedHere: signal(false),
          },
        },
        {
          provide: TauriAuthService,
          useValue: { isTauri: signal(false), needsUnlock: vi.fn().mockReturnValue(false) },
        },
        {
          provide: HostingAccountService,
          useValue: { getHostingInfo: vi.fn().mockReturnValue(Promise.resolve(null)) },
        },
        {
          provide: ActivatedRoute,
          useValue: { queryParams: of({}), fragment: of(null), snapshot: { fragment: null } },
        },
        {
          provide: EprNavService,
          useValue: mockEprNav,
        },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(ProfileComponent);
    component = fixture.componentInstance;
  });

  it('tells "no profile yet" apart from "could not be loaded"', () => {
    const heading = (): string =>
      fixture.nativeElement.querySelector('#profile-panel elohim-state-panel h2').textContent;
    mockIdentityService.profile.set(null);

    fixture.detectChanges();
    expect(heading()).toContain('You have no profile here yet');

    mockIdentityService.error.set('We could not load your profile.');
    fixture.detectChanges();
    expect(heading()).toContain("couldn't load");
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('Profile Loading', () => {
    it('should load profile on init', async () => {
      await component.loadProfile();

      expect(mockIdentityService.getCurrentHuman).toHaveBeenCalled();
    });

    it('should handle profile load failure silently', async () => {
      mockIdentityService.getCurrentHuman.mockReturnValue(
        Promise.reject(new Error('Network error'))
      );

      await component.loadProfile();

      // Should not throw, just log warning
    });
  });

  describe('Tab Navigation', () => {
    it('should default to identity tab', () => {
      expect(component.activeTab()).toBe('identity');
    });

    it('should switch tabs', () => {
      component.selectTab('network');
      expect(component.activeTab()).toBe('network');

      component.selectTab('data');
      expect(component.activeTab()).toBe('data');

      component.selectTab('identity');
      expect(component.activeTab()).toBe('identity');
    });
  });

  describe('Editing Mode', () => {
    it('should enter edit mode', () => {
      component.startEditing();

      expect(component.isEditing()).toBe(true);
      expect(component.form.displayName).toBe(mockProfile.displayName);
      expect(component.form.bio).toBe(mockProfile.bio ?? '');
      expect(component.form.location).toBe(mockProfile.location ?? '');
    });

    it('should cancel editing', () => {
      component.isEditing.set(true);

      component.cancelEditing();

      expect(component.isEditing()).toBe(false);
    });

    it('should require display name for save', async () => {
      component.form.displayName = '';

      await component.saveProfile();

      expect(component.error()).toContain('needs a name');
    });

    it('should save profile with valid data', async () => {
      component.form.displayName = 'Updated Name';
      component.form.bio = 'Updated bio';

      await component.saveProfile();

      expect(mockIdentityService.updateProfile).toHaveBeenCalledWith(
        expect.objectContaining({
          displayName: 'Updated Name',
          bio: 'Updated bio',
        })
      );
      expect(component.isEditing()).toBe(false);
      expect(component.successMessage()).toContain('saved');
    });

    it('sends a cleared field as empty, so that the old words are removed', async () => {
      component.startEditing();
      component.form.bio = ' ';
      component.form.location = '';

      await component.saveProfile();

      expect(mockIdentityService.updateProfile).toHaveBeenCalledWith(
        expect.objectContaining({ bio: '', location: '' })
      );
    });

    it('closes the form when someone else signs in, but not when the sign-in ends', () => {
      component.startEditing();
      TestBed.tick();

      signedInAs.set(null);
      TestBed.tick();
      expect(component.isEditing()).toBe(true);

      signedInAs.set('human-eve');
      TestBed.tick();
      expect(component.isEditing()).toBe(false);
      expect(component.error()).toContain('nothing was saved');
    });

    it('should handle save error', async () => {
      mockIdentityService.updateProfile.mockReturnValue(
        Promise.reject(new Error('Holochain not connected'))
      );
      component.startEditing();
      component.form.displayName = 'Test';

      await component.saveProfile();

      expect(component.error()).toContain('was not saved');
      expect(component.error()).not.toContain('Holochain');
      expect(component.isEditing()).toBe(true);
    });
  });

  describe('Computed Properties', () => {
    it('should compute canEdit for network mode', () => {
      expect(component.canEdit()).toBe(true);
    });

    it('should compute isNetworkUser for hosted mode', () => {
      expect(component.isNetworkUser()).toBe(true);
    });
  });

  describe('Message Clearing', () => {
    it('should clear error and success messages', () => {
      component.error.set('Error');
      component.successMessage.set('Success');

      component.clearMessages();

      expect(component.error()).toBeNull();
      expect(component.successMessage()).toBeNull();
    });
  });

  describe('Navigation', () => {
    it('should navigate to discovery', () => {
      component.navigateToDiscovery();

      expect(mockEprNav.navigate).toHaveBeenCalledWith('/lamad/search?q=discovery');
    });

    it("should navigate to the atom's universal address by contentNodeId", () => {
      component.navigateToResource('content-enneagram-001');

      expect(mockEprNav.navigate).toHaveBeenCalledWith('/epr/content-enneagram-001');
    });
  });

  describe('Discovery Badge Helpers', () => {
    const mockResult = {
      id: 'discovery-1',
      assessmentId: 'assessment-mbti',
      assessmentTitle: 'MBTI Assessment',
      contentNodeId: 'content-mbti-001',
      framework: 'mbti',
      category: 'personality',
      humanId: 'human-123',
      completedAt: '2026-01-15T10:00:00.000Z',
      primaryType: { typeId: 'istp', name: 'ISTP', score: 0.9 },
      subscaleScores: {},
      displayString: 'ISTP',
      shortDisplay: 'ISTP',
    } as any;

    it('should return badge color from discovery service', () => {
      const color = component.getBadgeColor(mockResult);

      expect(mockDiscoveryService.getBadgeDisplay).toHaveBeenCalledWith(mockResult);
      expect(color).toBe('#8B5CF6');
    });

    it('should return category icon for discovery result', () => {
      const icon = component.getDiscoveryCategoryIcon(mockResult);

      expect(icon).toBeTruthy();
    });

    it('should expose featuredDiscoveryResults from service', () => {
      expect(component.featuredDiscoveryResults()).toEqual([]);
    });
  });

  it('drops the old connection before it tries again', async () => {
    const steps: string[] = [];
    Object.assign(TestBed.inject(HolochainClientService), {
      disconnect: () => Promise.resolve(steps.push('disconnect')),
      connect: () => Promise.resolve(steps.push('connect')),
    });

    await component.reconnect();

    expect(steps).toEqual(['disconnect', 'connect']);
  });

  it('gives as their address the name they sign in with, not an identifier no page takes', () => {
    fixture.detectChanges();
    const page = fixture.nativeElement as HTMLElement;
    const address = page.querySelector('[data-testid="profile-address"]');
    expect(address?.textContent?.trim()).toBe('ruth@alpha.example');
    expect(page.querySelector('details:not([open]) code')?.textContent).toContain('did:web:');
  });

  it('shows no cost or room used, because nothing measures them yet', () => {
    mockIdentityService.identity.update((state: object) => ({
      ...state,
      hostingCost: {
        coverageSource: 'commons',
        monthlyCostDisplay: 'Free (Commons)',
        storageUsedDisplay: '0 MB',
        migrationRecommended: false,
      },
    }));
    component.selectTab('data');
    fixture.detectChanges();

    const words = (fixture.nativeElement as HTMLElement).textContent;
    expect(words).toContain('Download my record');
    expect(words).not.toContain('0 MB');
  });

  describe('Taking your record with you', () => {
    let saved: Blob[];

    beforeEach(() => {
      saved = [];
      vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
      URL.createObjectURL = vi.fn((blob: Blob) => {
        saved.push(blob);
        return 'blob:record';
      }) as typeof URL.createObjectURL;
      URL.revokeObjectURL = vi.fn();
    });

    afterEach(() => vi.restoreAllMocks());

    it('gives someone signed in the record their account holds', async () => {
      mockAccountPackage.exportOwnRecord.mockResolvedValue({ signedInAs: 'ruth@example.org' });

      await component.exportData();

      expect(await saved[0].text()).toContain('ruth@example.org');
      expect(component.exportState()).toBe('done');
    });

    it('makes no file, and says so, when the record cannot be read whole', async () => {
      mockAccountPackage.exportOwnRecord.mockRejectedValue(new Error('503'));

      await component.exportData();

      expect(saved).toHaveLength(0);
      expect(component.exportState()).toBe('failed');
    });
  });

  describe('Adding a doorway', () => {
    it('hands back what the address answered', async () => {
      mockRegistry.validateDoorway.mockResolvedValue({ isValid: false, error: 'timeout' });
      await component.validateDoorway('https://nothing.example');
      expect(component.doorwayCheck().state).toBe('not-found');

      mockRegistry.validateDoorway.mockResolvedValue({
        isValid: true,
        doorway: { url: 'https://doorway.example' },
      });
      await component.validateDoorway('https://doorway.example');
      expect(component.doorwayCheck()).toEqual({ state: 'found', url: 'https://doorway.example' });
    });

    it('does not say it was added when the address could not prove it is a doorway', async () => {
      mockRegistry.selectProbedDoorwayUrl.mockResolvedValue(false);
      await component.addDoorway('https://doorway.example');
      expect(component.doorwayCheck().state).toBe('not-found');
    });
  });
});
