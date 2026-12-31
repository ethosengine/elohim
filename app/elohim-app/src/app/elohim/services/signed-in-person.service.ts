import { Injectable, computed, inject } from '@angular/core';

import { AuthService } from '@app/imagodei/services/auth.service';
import { IdentityService, isNetworkMode } from '@app/imagodei/services/identity.service';

import { NotSignedInError, isPersonId } from '../utils/person-id';

/** The person using this device, as the network knows them. */
export interface SignedInPerson {
  /** Their id on every request and every record. The node also calls it the agent CID. */
  humanId: string;
  /** Their signing key, once the doorway or their own node has named it. */
  agentPubKey: string | null;
  displayName: string | null;
}

/**
 * The one answer to "who is signed in", for requests and for the records people
 * create.
 *
 * A visitor has a session on this device, and `IdentityService.isAuthenticated`
 * is true for it. That session id names a browser tab and means nothing to the
 * network, so it is never the answer here: a visitor is nobody, and `person()`
 * is null.
 */
@Injectable({ providedIn: 'root' })
export class SignedInPersonService {
  private readonly auth = inject(AuthService);
  private readonly identity = inject(IdentityService);

  /** Who is signed in, or null when nobody is. */
  readonly person = computed<SignedInPerson | null>(() => {
    const known = isNetworkMode(this.identity.mode()) && this.identity.isAuthenticated();
    // The doorway sign-in is restored before the first render; the identity it
    // leads to can take seconds. So the sign-in answers first.
    const humanId = this.auth.isAuthenticated() ? this.auth.humanId() : null;
    if (isPersonId(humanId)) {
      return {
        humanId,
        agentPubKey: this.auth.agentPubKey(),
        displayName: (known ? this.identity.displayName() : null) ?? this.auth.identifier(),
      };
    }

    // On a person's own node there is no doorway sign-in: the node names them.
    const ownId = known ? this.identity.humanId() : null;
    if (!isPersonId(ownId)) return null;
    return {
      humanId: ownId,
      agentPubKey: this.identity.agentPubKey(),
      displayName: this.identity.displayName(),
    };
  });

  /** Whether somebody is signed in. False for a visitor. */
  readonly isSignedIn = computed(() => this.person() !== null);

  /** The signed-in person's id, or null when nobody is signed in. */
  readonly humanId = computed(() => this.person()?.humanId ?? null);

  /** The signed-in person. Throws {@link NotSignedInError} when nobody is, so nothing is sent. */
  require(): SignedInPerson {
    const person = this.person();
    if (!person) throw new NotSignedInError();
    return person;
  }
}
