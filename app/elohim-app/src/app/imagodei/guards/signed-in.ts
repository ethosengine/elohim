import type { AuthService } from '../services/auth.service';
import type { IdentityService } from '../services/identity.service';

/**
 * Whether this person is signed in, answered now.
 *
 * AuthService knows from the stored, unexpired sign-in the moment the app
 * starts, and ends one whose time is up. IdentityService adds what the network says about them later. A guard
 * must not wait for that: the router draws nothing while a guard is pending.
 * The network identity still counts by itself for a steward whose own device
 * holds their key and who never signed in at a doorway.
 */
export function isSignedIn(auth: AuthService, identity: IdentityService): boolean {
  return auth.stillSignedIn() || identity.isKnownWithoutSignIn();
}
