/**
 * Session Migration Service: carry what a visitor did onto the account they
 * just signed in to.
 *
 * This service does NOT create identities. Registration happens at the doorway
 * portal (apps are relying parties, never portals), so by the time this runs
 * the human is already authenticated and the only question left is what their
 * visitor session should contribute:
 *
 * 1. Its profile fields, and only those the account does not have (a display
 *    name the doorway defaulted from the identifier, a bio, interests)
 * 2. The learning progress on this device, which becomes theirs
 * 3. Mastery and older progress records, sent to the network when it is there
 * 4. The session is then settled: it stays on the device, with what it said
 *    about the person taken off it
 *
 * When any of 1 or 2 fails nothing is removed, and the next sign-in tries again.
 *
 * Called from AuthCallbackComponent after a successful OAuth exchange.
 */

import { Injectable, inject, signal, computed } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import { ContentMasteryService } from '@app/lamad/services/content-mastery.service';

import { HolochainClientService } from '../../elohim/services/holochain-client.service';
import { SignedInPersonService } from '../../elohim/services/signed-in-person.service';
import {
  type MigrationState,
  type MigrationResult,
  type UpdateProfileRequest,
  INITIAL_MIGRATION_STATE,
} from '../models/identity.model';

import { IdentityService } from './identity.service';
import { SessionHumanService } from './session-human.service';
import { giveVisitorProgressTo } from './visitor-progress';

// =============================================================================
// Migration Service
// =============================================================================

@Injectable({ providedIn: 'root' })
export class SessionMigrationService {
  private readonly holochainClient = inject(HolochainClientService);
  private readonly sessionHumanService = inject(SessionHumanService);
  private readonly identityService = inject(IdentityService);
  private readonly signedIn = inject(SignedInPersonService);
  private readonly contentMasteryService = inject(ContentMasteryService);

  // ==========================================================================
  // State
  // ==========================================================================

  /** Migration state */
  private readonly migrationSignal = signal<MigrationState>(INITIAL_MIGRATION_STATE);

  // ==========================================================================
  // Public Signals
  // ==========================================================================

  /** Current migration state */
  readonly state = this.migrationSignal.asReadonly();

  /** Migration status */
  readonly status = computed(() => this.migrationSignal().status);

  /** Whether migration is in progress */
  readonly isInProgress = computed(() => {
    const status = this.migrationSignal().status;
    return status === 'preparing' || status === 'registering' || status === 'transferring';
  });

  /**
   * Whether there is visitor progress to carry onto an account.
   *
   * Deliberately NOT gated on a conductor socket: an anonymous visitor cannot
   * open one, and gating on it is what made the old in-app registration form
   * refuse the very people it existed for. The transfer steps below each fail
   * soft when the socket is absent — this predicate answers only "is there
   * something to carry?".
   */
  readonly canMigrate = computed(() => this.sessionHumanService.hasSession());

  // ==========================================================================
  // Migration
  // ==========================================================================

  /**
   * Apply a visitor session to the profile of the human who just signed in,
   * carry their progress across, then settle the session.
   *
   * Registration already happened — at the doorway's portal — so nothing here
   * creates an identity or handles a credential. `identifier` is the account
   * the doorway issued; it is used only to tell a real display name apart from
   * one the doorway defaulted out of the identifier's local part.
   */
  async applySessionToProfile(identifier?: string): Promise<MigrationResult> {
    if (!this.canMigrate()) {
      return { success: false, error: 'No visitor session to carry over' };
    }

    const session = this.sessionHumanService.getSession();
    if (!session) {
      return { success: false, error: 'No session to migrate' };
    }

    await this.identityService.waitForAuthenticatedState();

    // Never the visitor's own id, which IdentityService answers with until the
    // sign-in reaches it: that would attach the visit to itself. It is also the
    // id AgentService looks for this person's progress under.
    const humanId = this.signedIn.humanId();
    if (!humanId) {
      return { success: false, error: 'Not signed in yet — nothing to attach the session to' };
    }

    try {
      // Step 1: Prepare migration data
      this.updateState({
        status: 'preparing',
        currentStep: 'Packaging session data...',
        progress: 10,
      });

      const migrationPackage = this.sessionHumanService.prepareMigration();
      if (!migrationPackage) {
        throw new Error('Failed to prepare migration package');
      }

      // Step 2: Apply the session's profile fields to the profile the portal
      // just created. Profile is not auth — these were never registration
      // fields; they are what this visitor already told us about themselves.
      this.updateState({
        status: 'transferring',
        currentStep: 'Carrying your profile over...',
        progress: 30,
      });

      await this.applyProfileFields(session, identifier);

      // Step 3: The progress on this device becomes theirs
      this.updateState({ currentStep: 'Transferring progress...', progress: 60 });
      const givenCount = await giveVisitorProgressTo(humanId, session.sessionId);

      // Step 3b: Older progress records and mastery go to the network. They stay
      // under the session id here, so only the first person to sign in sends
      // them: later they may hold what somebody else learned.
      this.updateState({ currentStep: 'Migrating learning progress...', progress: 75 });
      const firstToSignIn = !session.linkedHumanId;
      const pathProgress = firstToSignIn ? (migrationPackage.pathProgress ?? []) : [];
      for (const progress of pathProgress) {
        await this.transferPathProgress(progress, humanId);
      }

      let masteryCount = 0;
      if (firstToSignIn) {
        const masteryResult = await this.contentMasteryService.migrateToBackend();
        if (masteryResult.success) {
          masteryCount = masteryResult.migrated;
        }
      }

      this.updateState({ currentStep: 'Finalizing...', progress: 90 });

      // Step 4: Settle the session. Affinity stays with it on this device; the
      // count says how much there is, not that any of it was sent.
      const affinityCount = Object.keys(migrationPackage.affinity ?? {}).length;
      this.sessionHumanService.settleOnAccount(humanId);

      // Success!
      this.updateState({ status: 'completed', currentStep: 'Migration complete!', progress: 100 });

      return {
        success: true,
        newHumanId: humanId,
        migratedData: {
          affinityCount,
          pathProgressCount: givenCount + pathProgress.length,
          activityCount: migrationPackage.activities?.length ?? 0,
          masteryCount,
        },
      };
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : 'Migration failed';
      this.updateState({ status: 'failed', error: errorMessage });

      return {
        success: false,
        error: errorMessage,
      };
    }
  }

  /**
   * Push the session's self-description onto the freshly authenticated profile.
   *
   * Only fields the portal could not have known are sent, and the display name
   * is only replaced when the doorway defaulted it out of the identifier's
   * local part: a name the human actually chose at the portal always wins.
   * Nothing to say means no request at all.
   *
   * What the account already holds is read first. Not knowing is not the same
   * as empty: when it cannot be read this rejects and nothing is sent, because
   * the server would replace what the person wrote with what the visitor did.
   */
  private async applyProfileFields(
    session: NonNullable<ReturnType<SessionHumanService['getSession']>>,
    identifier?: string
  ): Promise<void> {
    const sessionName = session.displayName?.trim();
    const name = sessionName && sessionName !== 'Traveler' ? sessionName : null;
    const bio = session.bio?.trim();
    const interests = session.interests ?? [];
    if (!name && !bio && interests.length === 0) return;

    const profile = await this.identityService.getCurrentHuman();
    if (!profile && this.identityService.error()) {
      throw new Error('The profile on the account could not be read');
    }

    const update: UpdateProfileRequest = {};
    if (name && this.isPlaceholder(profile?.displayName, identifier)) update.displayName = name;
    if (bio && !profile?.bio) update.bio = bio;
    if (interests.length > 0 && !profile?.affinities?.length) update.affinities = interests;

    if (Object.keys(update).length === 0) return;

    await this.identityService.updateProfile(update);
  }

  /**
   * True when the account's display name is nothing but the identifier or its
   * local part, i.e. the doorway had no better answer and neither does the human's
   * account yet, so the visitor's own name is an improvement.
   */
  private isPlaceholder(accountName: string | undefined, identifier = ''): boolean {
    const current = accountName?.trim().toLowerCase() ?? '';
    const known = identifier.trim().toLowerCase();
    return !current || current === known || current === known.split('@')[0];
  }

  /**
   * Transfer path progress to network.
   */
  private async transferPathProgress(
    progress: { pathId: string; currentStepIndex: number },
    agentId: string
  ): Promise<void> {
    try {
      // Agent progress lives in imagodei DNA (identity-bound learning state)
      // Note: imagodei expects agent_id - we use the person's human ID
      await this.holochainClient.callZome({
        zomeName: 'imagodei',
        fnName: 'get_or_create_agent_progress',
        payload: {
          agent_id: agentId,
          path_id: progress.pathId,
        },
        roleName: 'imagodei',
      });

      // Update with migrated data
      await this.holochainClient.callZome({
        zomeName: 'imagodei',
        fnName: 'update_agent_progress',
        payload: {
          agent_id: agentId,
          path_id: progress.pathId,
          completed_step_index:
            progress.currentStepIndex > 0 ? progress.currentStepIndex - 1 : undefined,
        },
        roleName: 'imagodei',
      });
    } catch {
      // Silently continue with other progress - individual path failures should not fail the entire migration
    }
  }

  /**
   * Reset migration state (e.g., after dismissing error).
   */
  reset(): void {
    this.migrationSignal.set(INITIAL_MIGRATION_STATE);
  }

  // ==========================================================================
  // State Management
  // ==========================================================================

  /**
   * Update migration state.
   */
  private updateState(partial: Partial<MigrationState>): void {
    this.migrationSignal.update(current => ({
      ...current,
      ...partial,
    }));
  }
}
