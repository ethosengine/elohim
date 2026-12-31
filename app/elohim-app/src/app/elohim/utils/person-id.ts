/** The rule lives in the library, so every app bundle and the governance client read the same one. */
export {
  NotSignedInError,
  isNotSignedIn,
  isPersonId,
  requirePersonId,
} from '@elohim/service/angular/services/person-id';
