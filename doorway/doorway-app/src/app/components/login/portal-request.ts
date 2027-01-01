/**
 * What brought a person to the sign-in or create-account page: an app that asked
 * for them, a page of this doorway they were on, a name to fill in. Both pages
 * read it here and carry all of it to each other, so changing pages loses nothing.
 */

import type { Params } from '@angular/router';

import { RETURN_URL_PARAM, safeReturnUrl } from '../../core/guards/auth.guard';
import type { OAuthParams } from '../../services/doorway-federation.service';

import { NO_WAY_BACK, UNKNOWN_APP } from './portal-words';

export interface PortalRequest {
  /** The app's request, when an app sent the person. */
  app: OAuthParams | null;
  /** The page inside this doorway to go back to. */
  returnUrl: string | null;
  /** The account name to fill in, as it was handed over. */
  loginHint: string | null;
}

const text = (value: unknown): string | null => (typeof value === 'string' && value ? value : null);

export function readPortalRequest(params: Params): PortalRequest {
  const clientId = text(params['client_id']);
  const redirectUri = text(params['redirect_uri']);
  const state = text(params['state']);
  return {
    app:
      clientId && redirectUri && state
        ? {
            clientId,
            redirectUri,
            state,
            responseType: text(params['response_type']) ?? 'code',
            scope: text(params['scope']) ?? undefined,
          }
        : null,
    returnUrl: safeReturnUrl(params[RETURN_URL_PARAM]),
    loginHint: text(params['login_hint']),
  };
}

/** The same request as query parameters, for the other sign-in pages. */
export function portalRequestParams(request: PortalRequest): Record<string, string> {
  const { app, returnUrl, loginHint } = request;
  return {
    ...(app && {
      client_id: app.clientId,
      redirect_uri: app.redirectUri,
      response_type: app.responseType,
      state: app.state,
    }),
    ...(app?.scope && { scope: app.scope }),
    ...(loginHint && { login_hint: loginHint }),
    ...(returnUrl && { [RETURN_URL_PARAM]: returnUrl }),
  };
}

/** A link to another page of this doorway that carries the request along. */
export function portalLink(path: string, request: PortalRequest): string {
  return thresholdLink(path, portalRequestParams(request));
}

/** Set on the page of doorways when the person is choosing where to have an account. */
export const TO_REGISTER = { for: 'register' };

/** The page of doorways, for someone who has no account yet. */
export function registerElsewhereLink(request: PortalRequest): string {
  return thresholdLink('doorways', { ...TO_REGISTER, ...portalRequestParams(request) });
}

function thresholdLink(path: string, params: Record<string, string>): string {
  const query = new URLSearchParams(params).toString();
  return query ? `/threshold/${path}?${query}` : `/threshold/${path}`;
}

/** The apps this doorway takes people to. No answer of the doorway lists them for a page to read. */
const APP_NAMES = new Map([['elohim-app', 'Elohim']]);

/** What to call the app that asked, or null when this doorway has no name for it. */
export function appName(app: OAuthParams): string | null {
  return APP_NAMES.get(app.clientId) ?? null;
}

/**
 * The web page the app wants the person sent back to. Null when it named none, or not in the
 * way a browser writes an address: then nobody can say for sure which page is meant.
 */
function returnAddress(app: OAuthParams): URL | null {
  if (!URL.canParse(app.redirectUri)) return null;
  const address = new URL(app.redirectUri);
  if (address.protocol !== 'https:' && address.protocol !== 'http:') return null;
  // An origin alone is written without its slash.
  return [address.href, address.origin].includes(app.redirectUri) ? address : null;
}

/**
 * The host an app takes the person to, when that is not this page's own origin. The page names
 * it beside the app, and sends nobody there before they have pressed a button that says it.
 */
export function otherHost(app: OAuthParams, origin: string): string | null {
  const address = returnAddress(app);
  return address && address.origin !== origin ? address.host : null;
}

/** Why this page takes nobody to the app that asked, or null when it may offer to. */
export function whyNotApp(app: OAuthParams): string | null {
  if (!appName(app)) return UNKNOWN_APP;
  return returnAddress(app) ? null : NO_WAY_BACK;
}

/** Where "Back to the app" leads: the app's first page, when it is on this page's own origin. */
export function appHome(app: OAuthParams, origin: string): string | null {
  if (!appName(app) || !URL.canParse(app.redirectUri)) return null;
  return new URL(app.redirectUri).origin === origin ? `${origin}/` : null;
}

/**
 * How a person chooses a doorway in the app that waits. Where the page has a link back to the
 * app they can follow it; otherwise only the browser can take them back.
 */
export function chooseInApp(app: OAuthParams, origin: string, doorway = 'your doorway'): string {
  const name = appName(app) ?? 'the app';
  return appHome(app, origin)
    ? `Go back to ${name} and choose ${doorway} there.`
    : `Use your browser’s Back button to return to ${name}, then choose ${doorway} there.`;
}
