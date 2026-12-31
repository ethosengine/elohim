import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it } from 'vitest';

import { AuthService } from '@app/imagodei/services/auth.service';
import { IdentityService } from '@app/imagodei/services/identity.service';

import { NotSignedInError } from '../utils/person-id';

import { SignedInPersonService } from './signed-in-person.service';

describe('SignedInPersonService', () => {
  const auth = {
    isAuthenticated: signal(false),
    humanId: signal<string | null>(null),
    agentPubKey: signal<string | null>(null),
    identifier: signal<string | null>(null),
  };
  // What IdentityService says of a visitor: "authenticated", under a tab's id.
  const identity = {
    mode: signal('session'),
    isAuthenticated: signal(true),
    humanId: signal<string | null>('session-tab-1'),
    agentPubKey: signal<string | null>(null),
    displayName: signal<string | null>('Traveler'),
  };
  let service: SignedInPersonService;

  beforeEach(() => {
    auth.isAuthenticated.set(false);
    auth.humanId.set(null);
    identity.mode.set('session');
    identity.humanId.set('session-tab-1');
    TestBed.configureTestingModule({
      providers: [
        { provide: AuthService, useValue: auth },
        { provide: IdentityService, useValue: identity },
      ],
    });
    service = TestBed.inject(SignedInPersonService);
  });

  it('a visitor is nobody, although their session has an id', () => {
    expect(service.person()).toBeNull();
    expect(() => service.require()).toThrow(NotSignedInError);
  });

  it('knows the person from the doorway sign-in while the identity still says visitor', () => {
    auth.isAuthenticated.set(true);
    auth.humanId.set('human-adam');
    expect(service.require().humanId).toBe('human-adam');
  });

  it('knows the person their own node names, without a doorway sign-in', () => {
    identity.mode.set('steward');
    identity.humanId.set('human-eve');
    expect(service.humanId()).toBe('human-eve');
  });
});
