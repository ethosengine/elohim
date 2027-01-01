/**
 * Ask the doorway to hand a signed-in person to the app that sent them.
 *
 * The doorway answers with the address to go to, or with 400 for an app or a return address
 * it does not know. For a sign-in that has ended it redirects to the sign-in page, so a
 * redirect is read here as "signed out" and not followed.
 */

import type { OAuthParams } from '../../services/doorway-federation.service';

export type AppCodeOutcome =
  | { kind: 'ok'; goTo: string }
  | { kind: 'signed-out' }
  | { kind: 'app-refused' }
  | { kind: 'failed' };

export function requestAppCode(token: string, app: OAuthParams): Promise<AppCodeOutcome> {
  const url = new URL('/auth/authorize', globalThis.location.origin);
  url.searchParams.set('client_id', app.clientId);
  url.searchParams.set('redirect_uri', app.redirectUri);
  url.searchParams.set('response_type', app.responseType);
  url.searchParams.set('state', app.state);
  if (app.scope) url.searchParams.set('scope', app.scope);

  return fetch(url.toString(), {
    method: 'GET',
    headers: { Authorization: `Bearer ${token}` },
    redirect: 'manual',
  })
    .then(readAnswer)
    .catch((): AppCodeOutcome => ({ kind: 'failed' }));
}

async function readAnswer(response: Response): Promise<AppCodeOutcome> {
  if (response.type === 'opaqueredirect' || response.status === 401) return { kind: 'signed-out' };
  if (response.status === 400) return { kind: 'app-refused' };
  if (!response.ok) return { kind: 'failed' };
  const answer = (await response.json()) as { redirect_uri?: unknown } | null;
  const goTo = answer?.redirect_uri;
  return typeof goTo === 'string' && goTo ? { kind: 'ok', goTo } : { kind: 'failed' };
}
