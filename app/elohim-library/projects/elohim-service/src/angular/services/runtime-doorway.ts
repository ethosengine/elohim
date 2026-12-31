/**
 * Which doorway a bundle talks to. One rule for every app bundle:
 * a page served over http(s) asks the origin that served it. That origin is
 * the doorway itself, or a development server that forwards the doorway's
 * paths (each app's `proxy.conf*.mjs`), so a bundle never carries another
 * host's address into the browser.
 *
 * A native shell keeps the address it was configured with, and so does a
 * server render, which has no page origin.
 *
 * This resolves configuration only and never rewrites an external request URL.
 */
export function resolveDoorwayUrl(configured: string | undefined): string {
  // eslint-disable-next-line no-restricted-syntax -- SSR-safe optional location access; no location means the configured fallback is retained.
  const origin = globalThis.location?.origin;
  if (!('__TAURI__' in globalThis) && origin && /^https?:\/\//.test(origin)) {
    return origin;
  }
  return configured ?? 'http://localhost:8888';
}
