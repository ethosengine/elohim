/**
 * Angular Dev Server Proxy Configuration.
 *
 * Forwards substrate reads from the dev server to the local doorway, so the
 * bundle asks its own origin in development exactly as it does when a doorway
 * serves it. Twin of app/elohim-app/proxy.conf.mjs; `start:alpha` overrides it.
 */
export default [
  {
    context: ['/api', '/db', '/blob', '/apps', '/epr-head', '/account', '/health', '/p2p'],
    target: process.env.DOORWAY_TARGET ?? 'http://localhost:8888',
    secure: false,
    changeOrigin: true,
    logLevel: 'info',
  },
];
