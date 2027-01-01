import { describe, expect, it } from 'vitest';

import { accountJourney, accountStanding, standingLabel } from './account-standing';

const nobody = { isSteward: false, keyExported: false };

describe('where an account stands', () => {
  it('shows no missing step to someone whose account answers to their own node', () => {
    const { done, current } = accountJourney({ ...nobody, agencyPhase: 'node' });
    expect([...done]).toEqual(['hosted', 'key_export', 'install_app']);
    expect(current).toBe('steward');
    expect(standingLabel({ ...nobody, agencyPhase: 'node' })).toBe('On your own node');
  });

  it('claims nothing about an account whose stage the doorway never recorded', () => {
    expect(accountStanding(nobody)).toBe('unknown');
    expect(accountJourney(nobody)).toEqual({ done: new Set(), current: null });
    expect(standingLabel(nobody)).toBeNull();
  });
});
