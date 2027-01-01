import type { AccountResponse, AgencyStep } from './doorway.model';

/**
 * Where an account stands, read from what the doorway recorded and from nothing else.
 *
 * `agencyPhase` decides first: it is recorded at registration and when an account moves to a
 * node's key. Rows older than 2026-10-15 have none, and then only `isSteward` and `conductorId`
 * (the doorway keeps a space for this account) say anything. A missing `conductorId` proves
 * nothing.
 */
export type AccountStanding =
  | 'hosted'
  | 'hosted-steward'
  | 'own-device'
  | 'own-node'
  | 'steward'
  /** The account that runs the doorway itself. */
  | 'operator'
  | 'unknown';

type Standing = Pick<
  AccountResponse,
  'agencyPhase' | 'conductorId' | 'isSteward' | 'keyExported' | 'nodeKeyBoundAt'
>;

export function accountStanding(account: Standing): AccountStanding {
  if (account.isSteward) return account.conductorId ? 'hosted-steward' : 'steward';
  if (account.agencyPhase === 'node' || account.nodeKeyBoundAt) return 'own-node';
  if (account.agencyPhase === 'device') return 'own-device';
  if (account.agencyPhase === 'doorway') return 'operator';
  if (account.agencyPhase === 'hosted' || account.conductorId) return 'hosted';
  return 'unknown';
}

/** The doorway takes a move only from an account it hosts. */
export function mayMoveToOwnNode(account: Standing): boolean {
  return account.agencyPhase === 'hosted' && !account.isSteward;
}

/** The person's journey: the steps behind them, and the one they are at. */
export interface Journey {
  done: ReadonlySet<AgencyStep>;
  /** Null when the doorway has not recorded one, or the journey is not this account's. */
  current: AgencyStep | null;
}

/**
 * The step a person is AT, which is the stage elohim-app's agency badge names, not the next one
 * they could take. See genesis/a2o/features/auth/hosted-human/05-leaving.feature.
 */
export function accountJourney(account: Standing): Journey {
  const keyHeld: AgencyStep[] = account.keyExported ? ['key_export'] : [];
  const done = (...steps: AgencyStep[]) => new Set<AgencyStep>(steps);
  switch (accountStanding(account)) {
    case 'steward':
      return { done: done('hosted', 'key_export', 'install_app', 'steward'), current: 'steward' };
    case 'own-node':
      return { done: done('hosted', 'key_export', 'install_app'), current: 'steward' };
    case 'own-device':
      return { done: done('hosted', 'key_export', 'install_app'), current: 'install_app' };
    case 'hosted-steward':
      // Not finished while the doorway still keeps their space: the badge says so too.
      return { done: done('hosted', ...keyHeld), current: 'steward' };
    case 'hosted':
      return {
        done: done('hosted', ...keyHeld),
        current: account.keyExported ? 'key_export' : 'hosted',
      };
    case 'operator':
    case 'unknown':
      return { done: done(), current: null };
  }
}

const STANDING_LABELS: Record<AccountStanding, string | null> = {
  hosted: 'Hosted by this doorway',
  'hosted-steward': 'Hosted steward',
  'own-device': 'On your own device',
  'own-node': 'On your own node',
  steward: 'Steward',
  operator: 'Runs this doorway',
  unknown: null,
};

/** The standing in a person's words, or null when the doorway has not recorded one. */
export function standingLabel(account: Standing): string | null {
  return STANDING_LABELS[accountStanding(account)];
}
