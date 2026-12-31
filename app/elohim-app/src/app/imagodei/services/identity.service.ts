/**
 * Identity Service - Unified identity management for Elohim app.
 *
 * Philosophy:
 * - Provides a single source of truth for identity state
 * - Abstracts the difference between session and Holochain identity
 * - Supports graceful migration from session to Holochain
 *
 * This service wraps:
 * - SessionHumanService for localStorage-based sessions
 * - HolochainClientService for Holochain zome calls
 * - AgencyService for agency stage tracking
 *
 * It does NOT replace these services - they remain available for direct use.
 */

import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject, signal, computed, effect, untracked } from '@angular/core';

// @coverage: 59.4% (2026-02-24)

import { HolochainClientService } from '../../elohim/services/holochain-client.service';
import { IDENTITY_API } from '../interfaces/identity.interface';
import {
  type IdentityState,
  type IdentityMode,
  type HumanProfile,
  type HumanEntry,
  type HumanSessionResult,
  type RegisterHumanRequest,
  type UpdateProfileRequest,
  type RegisterHumanPayload,
  type UpdateHumanPayload,
  type ProfileReach,
  type HostingCostSummary,
  INITIAL_IDENTITY_STATE,
  getInitials,
  isNetworkMode,
} from '../models/identity.model';

import { AgencyService } from './agency.service';
import { AuthService } from './auth.service';
import { SessionHumanService } from './session-human.service';

const STAGE_APP_STEWARD = 'app-steward';

// Re-export utility functions for consumers
export { isNetworkMode, getInitials } from '../models/identity.model';

// =============================================================================
// Type Mappers
// =============================================================================

/**
 * Map wire format Human to domain HumanProfile.
 */
function mapToProfile(entry: HumanEntry): HumanProfile {
  return {
    id: entry.id,
    displayName: entry.displayName,
    bio: entry.bio,
    affinities: entry.affinities ?? [],
    profileReach: entry.profileReach as ProfileReach,
    location: entry.location,
    createdAt: entry.createdAt,
    updatedAt: entry.updatedAt,
  };
}

/**
 * Generate a unique human ID.
 * Uses crypto.randomUUID() for secure random UUIDs.
 */
function generateHumanId(): string {
  return crypto.randomUUID();
}

/**
 * Map domain RegisterHumanRequest to wire format.
 */
function toRegisterPayload(request: RegisterHumanRequest): RegisterHumanPayload {
  return {
    id: generateHumanId(),
    displayName: request.displayName,
    bio: request.bio,
    affinities: request.affinities,
    profileReach: request.profileReach,
    location: request.location,
  };
}

/**
 * Map domain UpdateProfileRequest to wire format.
 */
function toUpdatePayload(request: UpdateProfileRequest): UpdateHumanPayload {
  return {
    displayName: request.displayName,
    bio: request.bio,
    affinities: request.affinities,
    profileReach: request.profileReach,
    location: request.location,
  };
}

// =============================================================================
// Constants
// =============================================================================

/** Error message for registration failures */
const REGISTRATION_FAILED_MESSAGE = 'Registration failed. Please try again.';

/** The person is signed in, but the page about them could not be fetched. */
const PROFILE_FAILED_MESSAGE =
  "We couldn't load your profile just now. You are still signed in. Try again in a moment.";

/** An edit to the profile did not reach the server. */
const PROFILE_UPDATE_FAILED_MESSAGE =
  'Your changes were not saved. Check your connection and try again.';

/** Shown when a sign-in names nobody. Never an id: nobody recognises themselves in one. */
const UNNAMED_SIGNED_IN = 'You';

// =============================================================================
// DID Generation
// =============================================================================

/**
 * Gateway domain for session DIDs.
 * In production, this would come from environment configuration.
 */
const GATEWAY_DOMAIN = 'gateway.elohim.host';

/**
 * Hosted domain for hosted identity DIDs.
 */
const HOSTED_DOMAIN = 'hosted.elohim.host';

/**
 * Generate a W3C DID based on identity mode.
 *
 * DID patterns by mode (mapped to Elohim trust tiers):
 * - anonymous: null (no DID for travelers)
 * - session: did:web:gateway.elohim.host:session:{sessionId} (ephemeral visitor)
 * - hosted: did:web:hosted.elohim.host:humans:{humanId} (custodial, medium trust)
 * - self-sovereign (steward): did:key:{multibase-pubkey} (cryptographic, highest trust)
 * - migrating: keeps previous DID during migration
 *
 * Note: The mode value 'self-sovereign' maps to "steward" in Elohim terminology.
 * Stewards own their keys and operate as first-class network participants.
 *
 * @param mode - Current identity mode
 * @param humanId - Human ID (for session/hosted)
 * @param agentPubKey - Agent public key base64 (for steward/self-sovereign)
 * @param sessionId - Session ID (for session mode fallback)
 */
function generateDID(
  mode: IdentityMode,
  humanId: string | null,
  agentPubKey: string | null,
  sessionId: string | null
): string | null {
  switch (mode) {
    case 'anonymous':
      return null;

    case 'session':
      // Session-based DID using session ID (ephemeral visitor)
      if (humanId) {
        return `did:web:${GATEWAY_DOMAIN}:session:${humanId}`;
      }
      if (sessionId) {
        return `did:web:${GATEWAY_DOMAIN}:session:${sessionId}`;
      }
      return null;

    case 'hosted':
      // Hosted identity DID using human ID (custodial keys)
      if (humanId) {
        return `did:web:${HOSTED_DOMAIN}:humans:${humanId}`;
      }
      return null;

    case 'steward':
      // Steward DID using agent public key (cryptographic, self-custodied keys)
      // did:key uses multibase encoding - we use z prefix for base58btc
      if (agentPubKey) {
        // Convert base64 agentPubKey to multibase format
        // For simplicity, we use the raw pubkey with z prefix
        // A full implementation would use proper multicodec encoding
        return `did:key:z${agentPubKey.replaceAll(/[+/=]/g, '')}`;
      }
      return null;

    case 'migrating':
      // During migration, DID should be preserved from previous state
      // The caller should handle this by not updating DID during migration
      return null;

    default:
      return null;
  }
}

// =============================================================================
// Identity Service
// =============================================================================

@Injectable({ providedIn: 'root' })
export class IdentityService {
  // Dependencies
  private readonly identityApi = inject(IDENTITY_API);
  private readonly holochainClient = inject(HolochainClientService); // connection state only
  private readonly sessionHumanService = inject(SessionHumanService);
  private readonly agencyService = inject(AgencyService);
  private readonly authService = inject(AuthService);

  // ==========================================================================
  // State
  // ==========================================================================

  /** Core identity state signal */
  private readonly identitySignal = signal<IdentityState>(INITIAL_IDENTITY_STATE);

  /** Guard to prevent re-entry during async operations */
  private isCheckingIdentity = false;

  /** Track if we've already tried checking Holochain identity (avoid retrying on error) */
  private hasCheckedHolochainIdentity = false;

  /**
   * Whose sign-in this identity currently stands on, or null when it stands on
   * a visitor session or on the network alone. While it is set, losing the
   * network changes nothing about who the person is.
   */
  private adoptedSignIn: string | null = null;

  /** Numbers profile requests, so a late answer never overwrites a newer person. */
  private profileRequest = 0;

  /** Gate for auth effect - prevents processing restored auth during init */
  private readonly initCompleted = signal(false);

  // ==========================================================================
  // Public Signals (read-only)
  // ==========================================================================

  /** Complete identity state */
  readonly identity = this.identitySignal.asReadonly();

  /** Current identity mode */
  readonly mode = computed(() => this.identitySignal().mode);

  /** Whether user is authenticated (session or Holochain) */
  readonly isAuthenticated = computed(() => this.identitySignal().isAuthenticated);

  /** Human ID */
  readonly humanId = computed(() => this.identitySignal().humanId);

  /** Display name for UI */
  readonly displayName = computed(() => this.identitySignal().displayName);

  /** Holochain agent public key */
  readonly agentPubKey = computed(() => this.identitySignal().agentPubKey);

  /** W3C Decentralized Identifier for this identity */
  readonly did = computed(() => this.identitySignal().did);

  /** Full profile (may be null if not loaded) */
  readonly profile = computed(() => this.identitySignal().profile);

  /** Attestations earned */
  readonly attestations = computed(() => this.identitySignal().attestations);

  /** Whether identity is loading */
  readonly isLoading = computed(() => this.identitySignal().isLoading);

  /** Error message if any */
  readonly error = computed(() => this.identitySignal().error);

  // ==========================================================================
  // Derived Signals
  // ==========================================================================

  /** Whether user can access gated content (requires network authentication) */
  readonly canAccessGatedContent = computed(() => {
    const mode = this.identitySignal().mode;
    return isNetworkMode(mode) && this.identitySignal().isAuthenticated;
  });

  /** Whether user has a session (can be upgraded) */
  readonly hasSession = computed(() => this.sessionHumanService.hasSession());

  /** Whether Holochain is connected */
  readonly isHolochainConnected = computed(() => this.holochainClient.isConnected());

  /** Whether user can upgrade from session to Holochain */
  readonly canUpgrade = computed(
    () => this.hasSession() && this.isHolochainConnected() && this.mode() === 'session'
  );

  // ==========================================================================
  // Constructor
  // ==========================================================================

  constructor() {
    // No credential provider is registered here. elohim-app is a relying party:
    // sign-in and registration happen at the doorway's own portal, and the
    // session that comes back is carried by AuthService/DoorwaySessionClient.

    // Watch for Holochain connection changes. Only the connection is tracked:
    // identity state written here must not run the effect again.
    effect(() => {
      const isConnected = this.holochainClient.isConnected();
      untracked(() => this.onConnectionChange(isConnected));
    });

    // Watch for sign-in and sign-out.
    // Gated by initCompleted: initializeIdentity already adopts a restored sign-in.
    effect(() => {
      const auth = this.authService.auth();
      if (!this.initCompleted()) return;
      untracked(() => {
        if (auth.isAuthenticated) this.adoptSignIn();
        else this.releaseSignIn();
      });
    });

    // Initialize identity state (non-blocking)
    this.init();
  }

  // ==========================================================================
  // Initialization
  // ==========================================================================

  /**
   * Initialize identity state asynchronously.
   * Called after constructor to avoid async operations in constructor.
   */
  private init(): void {
    void this.initializeIdentity();
  }

  /**
   * Initialize identity state based on current connections.
   */
  private async initializeIdentity(): Promise<void> {
    // Start with session identity if available
    const session = this.sessionHumanService.getSession();

    if (session) {
      // Determine mode based on session state (always session for initial)
      const mode: IdentityMode = 'session';

      // Generate DID for session identity
      const did = generateDID(
        mode,
        session.sessionId,
        session.linkedAgentPubKey ?? null,
        session.sessionId
      );

      this.updateState({
        mode,
        isAuthenticated: true,
        humanId: session.sessionId,
        displayName: session.displayName,
        agentPubKey: session.linkedAgentPubKey ?? null,
        did,
        agencyStage: 'visitor',

        // Session-specific state
        keyLocation: 'none',
        canExportKeys: false,
        keyBackup: null,
        isLocalConductor: false,
        conductorUrl: null,
        linkedSessionId: null,
        hasPendingMigration: session.sessionState === 'upgrading',
        hostingCost: null,
        nodeOperatorIncome: null,
      });
    }

    // AuthService restores a stored, unexpired sign-in before this runs. That is
    // enough to know who this is; nothing here may wait on the network for it.
    if (this.authService.auth().isAuthenticated) {
      this.adoptSignIn();
    } else if (this.holochainClient.isConnected()) {
      await this.checkHolochainIdentity();
    }

    // Signal that init is complete - auth effect can now process new logins
    this.initCompleted.set(true);
  }

  /**
   * React to the Holochain connection coming or going.
   */
  private onConnectionChange(isConnected: boolean): void {
    const mode = this.identitySignal().mode;

    if (isConnected) {
      if (mode === 'session') {
        // Holochain just connected - check if we have an identity there
        void this.checkHolochainIdentity();
      } else if (mode === 'hosted') {
        // The connection says where this person's keys live, and may bring a
        // profile that was not there before.
        void this.loadProfile();
      }
    } else if (this.adoptedSignIn !== null) {
      // Still the same person, signed in; only the conductor went away.
      this.updateState({ isLocalConductor: false, conductorUrl: null });
    } else if (isNetworkMode(mode)) {
      this.fallbackToSession();
    }
  }

  /**
   * Take up the sign-in AuthService holds: say who this is at once from what
   * the sign-in carries, then fetch the rest.
   */
  private adoptSignIn(): void {
    const { humanId, agentPubKey, identifier, token } = this.authService.auth();
    const person = humanId ?? identifier ?? token ?? '';
    if (this.adoptedSignIn === person) return;
    // A steward already known by the key on their own device stays that person.
    if (this.adoptedSignIn === null && isNetworkMode(this.identitySignal().mode)) return;

    this.adoptedSignIn = person;
    this.setMinimalAuthenticatedState(humanId, agentPubKey);
    void this.loadProfile();
  }

  /**
   * The sign-in this identity stood on has ended (signed out, or expired).
   */
  private releaseSignIn(): void {
    if (this.adoptedSignIn === null) return;
    this.adoptedSignIn = null;
    this.profileRequest++;
    this.fallbackToSession();
  }

  /**
   * Fetch the signed-in person's profile. It is plain HTTP with their sign-in,
   * so it does not depend on Holochain. A failure leaves them signed in and
   * says so in `error`.
   */
  private async loadProfile(): Promise<void> {
    const request = ++this.profileRequest;
    this.updateState({ isLoading: true, error: null });

    try {
      const found = await this.identityApi.getMyHuman();
      if (request !== this.profileRequest) return;
      if (found) this.updateAuthenticatedIdentityState(found);
      else this.updateState({ isLoading: false });
    } catch (error) {
      if (request !== this.profileRequest) return;
      console.warn('[IdentityService] Profile could not be loaded:', error);
      this.updateState({ isLoading: false, error: PROFILE_FAILED_MESSAGE });
    }
  }

  /**
   * Check if we have an identity in Holochain.
   * This is optional - visitors can browse without a Holochain identity.
   */
  private async checkHolochainIdentity(): Promise<void> {
    if (!this.shouldCheckHolochainIdentity()) {
      return;
    }

    this.isCheckingIdentity = true;
    this.hasCheckedHolochainIdentity = true;
    this.updateState({ isLoading: true, error: null });

    try {
      const result = await this.fetchHolochainIdentity();

      if (result.success && result.data) {
        this.handleHolochainIdentityFound(result.data);
      } else {
        // No Holochain identity - keep session mode
        this.updateState({ isLoading: false });
      }
    } catch (error) {
      this.handleHolochainIdentityError(error);
    } finally {
      this.isCheckingIdentity = false;
    }
  }

  /**
   * Check if we should proceed with Holochain identity check.
   * Prevents re-entry and duplicate checks.
   */
  private shouldCheckHolochainIdentity(): boolean {
    // Prevent re-entry while already checking
    if (this.isCheckingIdentity) {
      return false;
    }

    // Don't retry if we've already checked (successful or not)
    if (this.hasCheckedHolochainIdentity) {
      return false;
    }

    return true;
  }

  /**
   * Fetch identity via the identity API boundary.
   */
  private async fetchHolochainIdentity(): Promise<{
    success: boolean;
    data: HumanSessionResult | null;
  }> {
    try {
      const data = await this.identityApi.getMyHuman();
      return { success: data !== null, data };
    } catch {
      return { success: false, data: null };
    }
  }

  /**
   * Handle successful Holochain identity fetch.
   * Updates state with conductor info, keys, and profile.
   */
  private handleHolochainIdentityFound(sessionResult: HumanSessionResult): void {
    // Determine conductor type and key location
    const conductorInfo = this.detectConductorType();
    const identityMode = conductorInfo.isLocal ? 'steward' : 'hosted';
    const keyLocation = conductorInfo.isLocal ? 'device' : 'custodial';
    const agencyStage = conductorInfo.isLocal ? STAGE_APP_STEWARD : 'hosted';

    // Check if session exists alongside Holochain
    const session = this.sessionHumanService.getSession();
    const linkedSessionId = session?.sessionId ?? null;

    // Generate DID for this identity
    const did = generateDID(
      identityMode,
      sessionResult.human.id,
      sessionResult.agentPubkey,
      linkedSessionId
    );

    this.updateState({
      mode: identityMode,
      isAuthenticated: true,
      humanId: sessionResult.human.id,
      displayName: sessionResult.human.displayName,
      agentPubKey: sessionResult.agentPubkey,
      did,
      profile: mapToProfile(sessionResult.human),
      attestations: sessionResult.attestations.map(a => a.attestation.attestationType),
      agencyStage,

      // Key management
      keyLocation,
      canExportKeys: keyLocation === 'custodial', // Can export from hosted to device
      keyBackup: null, // Key backup not yet implemented in conductor

      // Conductor info
      isLocalConductor: conductorInfo.isLocal,
      conductorUrl: conductorInfo.url,

      // Session link
      linkedSessionId,
      hasPendingMigration: session?.sessionState === 'upgrading',

      // Hosting costs
      hostingCost: agencyStage === 'hosted' ? this.getDefaultHostingCost() : null,
      nodeOperatorIncome: null, // Node operator income tracking not yet implemented

      isLoading: false,
    });

    // If session exists, link it to this Holochain identity
    this.linkSessionIfNeeded(session, sessionResult);
  }

  /**
   * Link existing session to Holochain identity if not already linked.
   */
  private linkSessionIfNeeded(
    session: ReturnType<SessionHumanService['getSession']>,
    sessionResult: HumanSessionResult
  ): void {
    if (session && session.sessionState !== 'linked' && session.sessionState !== 'migrated') {
      this.sessionHumanService.linkToHolochainIdentity(
        sessionResult.agentPubkey,
        sessionResult.human.id
      );
    }
  }

  /**
   * Handle errors when checking Holochain identity.
   * Expected errors (user not registered) are silently handled.
   */
  private handleHolochainIdentityError(error: unknown): void {
    // This is expected for visitors - the zome function may not exist or user may not be registered
    // Don't treat this as an error - just stay in session mode
    const errorMessage = error instanceof Error ? error.message : String(error);
    const isExpectedError =
      errorMessage.includes("doesn't exist") ||
      errorMessage.includes('not found') ||
      errorMessage.includes('No human found');

    // Log unexpected errors for debugging, but don't set error state
    if (!isExpectedError) {
      console.warn('[IdentityService] Unexpected error checking Holochain identity:', errorMessage);
    }

    // Clear loading state, don't set error for expected cases
    this.updateState({
      isLoading: false,
      error: isExpectedError ? null : errorMessage,
    });
  }

  /**
   * Detect whether connected to local or remote conductor.
   * Uses appUrl to determine if running locally (localhost/127.0.0.1/[::1]).
   * Only a live connection is evidence: the address alone is also set when
   * nothing answered on it.
   * Future enhancement: Query conductor metadata for more reliable detection.
   */
  private detectConductorType(): { isLocal: boolean; url: string | null } {
    if (!this.holochainClient.isConnected()) return { isLocal: false, url: null };

    const displayInfo = this.holochainClient.getDisplayInfo();

    // Use appUrl to determine if local or remote
    const url = displayInfo.appUrl ?? null;
    const isLocal = url
      ? url.includes('localhost') || url.includes('127.0.0.1') || url.includes('[::1]')
      : false;

    return { isLocal, url };
  }

  /**
   * Get default hosting cost for new hosted users.
   */
  private getDefaultHostingCost(): HostingCostSummary {
    return {
      coverageSource: 'commons',
      monthlyCostDisplay: 'Free (Commons)',
      storageUsedDisplay: '0 MB',
      migrationRecommended: false,
    };
  }

  /**
   * Fall back to session identity when Holochain disconnects.
   */
  private fallbackToSession(): void {
    const session = this.sessionHumanService.getSession();

    if (session) {
      // Determine mode based on session state (always session for fallback)
      const mode: IdentityMode = 'session';
      const isAuthenticated = session.sessionState !== 'migrated';

      // Generate DID for session identity
      const did = generateDID(
        mode,
        session.sessionId,
        session.linkedAgentPubKey ?? null,
        session.sessionId
      );

      this.updateState({
        mode,
        isAuthenticated,
        humanId: session.sessionId,
        displayName: session.displayName,
        agentPubKey: session.linkedAgentPubKey ?? null,
        did,
        profile: null,
        attestations: [],
        agencyStage: 'visitor',

        // Key management - no keys in session mode
        keyLocation: 'none',
        canExportKeys: false,
        keyBackup: null,

        // Conductor - disconnected
        isLocalConductor: false,
        conductorUrl: null,

        // Session link - preserve if was linked
        linkedSessionId: session.linkedHumanId ? session.sessionId : null,
        hasPendingMigration: session.sessionState === 'upgrading',

        // No hosting costs in visitor mode
        hostingCost: null,
        nodeOperatorIncome: null,
      });
    } else {
      this.updateState(INITIAL_IDENTITY_STATE);
    }
  }

  // ==========================================================================
  // Registration
  // ==========================================================================

  /**
   * There is no hosted `registerHuman` here. A hosted human's account is
   * created at their doorway's own portal (`/threshold/register`, reached with
   * OAuth `prompt=create`); the app never posts a registration and never sees a
   * password. `registerHumanNative` below is the NATIVE path — a steward whose
   * own conductor holds their key — and is unaffected by that rule.
   */

  /**
   * Register a new human identity via local conductor (steward mode).
   *
   * Used when running with a local conductor (native app or dev mode).
   * Calls the imagodei zome directly.
   */
  async registerHumanNative(request: RegisterHumanRequest): Promise<HumanProfile> {
    if (!this.holochainClient.isConnected()) {
      throw new Error('Holochain not connected');
    }

    this.updateState({ isLoading: true, error: null });

    try {
      const payload = toRegisterPayload(request);
      const sessionResult = await this.identityApi.createHuman(payload);
      const profile = mapToProfile(sessionResult.human);

      // Get session for linking
      const session = this.sessionHumanService.getSession();

      // Generate DID for steward identity
      const did = generateDID(
        'steward',
        sessionResult.human.id,
        sessionResult.agentPubkey,
        session?.sessionId ?? null
      );

      this.updateState({
        mode: 'steward',
        isAuthenticated: true,
        humanId: sessionResult.human.id,
        displayName: sessionResult.human.displayName,
        agentPubKey: sessionResult.agentPubkey,
        did,
        profile,
        attestations: sessionResult.attestations.map(a => a.attestation.attestationType),
        agencyStage: STAGE_APP_STEWARD,
        keyLocation: 'device',
        canExportKeys: false,
        keyBackup: null,
        isLocalConductor: true,
        conductorUrl: this.detectConductorType().url,
        linkedSessionId: session?.sessionId ?? null,
        hasPendingMigration: false,
        hostingCost: null,
        nodeOperatorIncome: null,
        isLoading: false,
      });

      // Mark session as migrated if it exists
      if (session) {
        this.sessionHumanService.markAsMigrated(sessionResult.agentPubkey, sessionResult.human.id);
      }

      return profile;
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : REGISTRATION_FAILED_MESSAGE;
      this.updateState({ isLoading: false, error: errorMessage });
      throw err;
    }
  }

  // ==========================================================================
  // Profile Management
  // ==========================================================================

  /**
   * Get the current human's profile. Null when there is none, and also when it
   * could not be fetched; `error` then says so.
   */
  async getCurrentHuman(): Promise<HumanProfile | null> {
    if (!this.canReachProfile()) {
      return null;
    }

    try {
      const sessionResult = await this.identityApi.getMyHuman();

      if (sessionResult) {
        const profile = mapToProfile(sessionResult.human);
        this.updateState({ profile, error: null });
        return profile;
      }

      // The answer is "none". An earlier failure no longer says anything true.
      this.updateState({ error: null });
      return null;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (!message.includes('not found') && !message.includes("doesn't exist")) {
        console.warn('[IdentityService] Unexpected error fetching profile:', message);
        this.updateState({ error: PROFILE_FAILED_MESSAGE });
      }
      return null;
    }
  }

  /**
   * Update the current human's profile.
   */
  async updateProfile(request: UpdateProfileRequest): Promise<HumanProfile> {
    if (!this.canReachProfile()) {
      throw new Error('Holochain not connected');
    }

    const mode = this.mode();
    if (!isNetworkMode(mode)) {
      throw new Error('Cannot update profile in session mode');
    }

    this.updateState({ isLoading: true, error: null });

    try {
      const payload = toUpdatePayload(request);
      const updateResult = await this.identityApi.updateHuman(payload);
      const profile = mapToProfile(updateResult.human);

      this.updateState({
        displayName: profile.displayName,
        profile,
        isLoading: false,
      });

      return profile;
    } catch (err) {
      const errorMessage =
        err instanceof Error && !(err instanceof HttpErrorResponse)
          ? err.message
          : PROFILE_UPDATE_FAILED_MESSAGE;
      this.updateState({ isLoading: false, error: errorMessage });
      throw err;
    }
  }

  /**
   * Whether the network knows this person by the key on their own device, with no
   * doorway sign-in behind it. An identity taken up from a sign-in lasts exactly
   * as long as that sign-in, so it never counts here.
   */
  isKnownWithoutSignIn(): boolean {
    return this.adoptedSignIn === null && isNetworkMode(this.mode()) && this.isAuthenticated();
  }

  /** The profile is served to a sign-in, or by a connected conductor. */
  private canReachProfile(): boolean {
    return this.authService.auth().isAuthenticated || this.holochainClient.isConnected();
  }

  // ==========================================================================
  // Authentication (Login/Logout)
  // ==========================================================================

  /**
   * Logout and return to visitor session.
   */
  async logout(): Promise<void> {
    // Logout from auth service
    await this.authService.logout();

    // Fall back to session identity
    this.adoptedSignIn = null;
    this.profileRequest++;
    this.fallbackToSession();
  }

  /**
   * Wait for identity to be fully authenticated (hosted or steward mode).
   *
   * Use this after login to ensure the identity state is fully established
   * before navigating away from the login page.
   *
   * @param timeoutMs - Maximum time to wait in milliseconds (default: 3000)
   * @returns True if authenticated state was reached, false if timed out
   */
  async waitForAuthenticatedState(timeoutMs = 3000): Promise<boolean> {
    // If already in authenticated mode, return immediately
    const currentMode = this.mode();
    if (currentMode === 'hosted' || currentMode === 'steward') {
      return true;
    }

    // Wait for mode to change or timeout
    return new Promise(resolve => {
      const startTime = Date.now();
      const checkInterval = setInterval(() => {
        const mode = this.mode();
        if (mode === 'hosted' || mode === 'steward') {
          clearInterval(checkInterval);
          resolve(true);
        } else if (Date.now() - startTime > timeoutMs) {
          clearInterval(checkInterval);
          resolve(false);
        }
      }, 100);
    });
  }

  /**
   * Update identity state with authenticated user profile from Holochain.
   */
  private updateAuthenticatedIdentityState(sessionResult: HumanSessionResult): void {
    // Update identity state
    const conductorInfo = this.detectConductorType();
    const identityMode = conductorInfo.isLocal ? 'steward' : 'hosted';
    const keyLocation = conductorInfo.isLocal ? 'device' : 'custodial';
    const agencyStage = conductorInfo.isLocal ? STAGE_APP_STEWARD : 'hosted';

    // Generate DID for authenticated identity
    const did = generateDID(identityMode, sessionResult.human.id, sessionResult.agentPubkey, null);

    this.updateState({
      mode: identityMode,
      isAuthenticated: true,
      humanId: sessionResult.human.id,
      displayName: sessionResult.human.displayName,
      agentPubKey: sessionResult.agentPubkey,
      did,
      profile: mapToProfile(sessionResult.human),
      attestations: sessionResult.attestations.map(a => a.attestation.attestationType),
      agencyStage,
      keyLocation,
      canExportKeys: keyLocation === 'custodial',
      isLocalConductor: conductorInfo.isLocal,
      conductorUrl: conductorInfo.url,
      hostingCost: agencyStage === 'hosted' ? this.getDefaultHostingCost() : null,
      isLoading: false,
      error: null,
    });
  }

  /**
   * Show the person as signed in from what the sign-in itself carries. What only
   * the server knows is cleared, so nothing of a previous person stays on screen.
   */
  private setMinimalAuthenticatedState(humanId: string | null, agentPubKey: string | null): void {
    this.updateState({
      mode: 'hosted',
      isAuthenticated: true,
      humanId,
      agentPubKey,
      did: generateDID('hosted', humanId, agentPubKey, null),
      displayName: this.authService.identifier() ?? UNNAMED_SIGNED_IN,
      profile: null,
      attestations: [],
      agencyStage: 'hosted',
      keyLocation: 'custodial',
      canExportKeys: true,
      isLocalConductor: false,
      conductorUrl: null,
      hostingCost: this.getDefaultHostingCost(),
      isLoading: false,
      error: null,
    });
  }

  // ==========================================================================
  // Display Helpers
  // ==========================================================================

  /**
   * Get display information for UI components.
   */
  getDisplayInfo(): {
    name: string;
    initials: string;
    avatarUrl: string | null;
    mode: IdentityMode;
  } {
    const identity = this.identitySignal();

    return {
      name: identity.displayName,
      initials: getInitials(identity.displayName),
      avatarUrl: identity.profile?.avatarUrl ?? null,
      mode: identity.mode,
    };
  }

  /**
   * Clear any error state.
   */
  clearError(): void {
    this.updateState({ error: null });
  }

  // ==========================================================================
  // State Management
  // ==========================================================================

  /**
   * Update identity state (partial update).
   */
  private updateState(partial: Partial<IdentityState>): void {
    this.identitySignal.update(current => ({
      ...current,
      ...partial,
    }));
  }
}
