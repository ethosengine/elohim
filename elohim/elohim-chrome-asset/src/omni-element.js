/* elohim omni-element — the runtime-served, self-contained EPR omnibar element.
 *
 * Hand-written vanilla JS (no framework, no build step). ONE self-contained file
 * loaded via a single <script> in ANY context — browser (doorway SSR shell),
 * /deliver CSR, and the Tauri desktop static SPA (index.html). It self-mounts,
 * acquires the wrapped EPR's context (inline-injected OR fetched), renders the
 * rich `protocol-omni` omnibar markup, applies the EPR theme, and wires the
 * behavior — all client-side, identically everywhere.
 *
 * On first expand the element resolves, lazily and best-effort, everything the
 * inline context island does NOT carry: the resilience snapshot, and the EPR's
 * BACKING CLAIMS + nav neighbors from the two Category-C EPR projections
 * (/api/v1/epr/{slug}/nav-context and /api/v1/epr/{slug}/raw). The island's job
 * is only what the client cannot know (the authoritative slug, authenticated);
 * everything else is the element's own client-side resolution.
 *
 * Served content-addressed at /chrome/omni-element.{sha256}.js — immutable.
 * Defensive by construction: every step is guarded; if context cannot be
 * acquired, or the bar is already mounted, the script no-ops. It must never
 * throw uncaught.
 *
 * Design ports (faithful, from the landed Rust):
 *   - markup ............ elohim-render::chrome::omnibar::render_omnibar_markup
 *   - style / --omni-* ... elohim-render::chrome::omnibar::render_omnibar_style
 *   - base palette ....... elohim-render::chrome::theme::base_palette
 *   - behavior ........... elohim-render::chrome::omni-enhance.js
 */
(function () {
  'use strict';

  var THEME_KEY = 'elohim-theme';
  var OMNI_ID = 'elohim-omni';
  var STYLE_ID = 'elohim-omni-style';
  var CONTEXT_SCRIPT_ID = 'elohim-omni-context';
  var LANDING_SLUG = 'elohim-host-landing';

  // ── HTML escape (port of omnibar.rs::html_escape — the XSS guard) ───────────
  // Escapes the five significant characters for text + double-quoted attribute
  // contexts. `&` is handled first so emitted entities are not double-escaped.
  function htmlEscape(raw) {
    if (raw == null) return '';
    return String(raw)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#x27;');
  }

  // ── safeHref (port of omnibar.rs::safe_href — scheme allowlist) ─────────────
  // Allow only same-origin-relative (`/…`) or http(s) absolute hrefs. Anything
  // else — `javascript:`, `data:`, `vbscript:`, a scheme-relative `//host` — is
  // dropped to the supplied safe default (or `null` to omit the link). Defensive:
  // the active paths hardcode these, but a future composition layer that feeds an
  // EPR-derived href must not be able to smuggle `javascript:` past htmlEscape.
  function safeHref(raw, fallback) {
    var fb = fallback === undefined ? '/' : fallback;
    if (raw == null) return fb;
    var s = String(raw);
    // Same-origin-relative path (but not a scheme-relative `//host`).
    if (s.charAt(0) === '/' && s.charAt(1) !== '/') return s;
    if (/^https?:/i.test(s)) return s;
    return fb;
  }

  // The record's own page, and the same address in full for sharing. Null when
  // there is no slug, or it cannot be encoded (a lone surrogate throws).
  function eprPath(slug) {
    try {
      return slug ? '/epr/' + encodeURIComponent(slug) : null;
    } catch (e) {
      return null;
    }
  }
  function eprUrl(origin, slug) {
    var path = eprPath(slug);
    return path ? (origin && origin !== 'null' ? origin : '') + path : null;
  }

  // ── truncate_address (port of omnibar.rs: <=20 passthrough; head6...tail6) ──
  function truncateAddress(address) {
    var s = String(address == null ? '' : address);
    // Match the Rust char-count semantics for the common (BMP) case.
    var chars = Array.from(s);
    if (chars.length <= 20) return s;
    var head = chars.slice(0, 6).join('');
    var tail = chars.slice(chars.length - 6).join('');
    return head + '...' + tail;
  }

  // ── Base palette (port of theme.rs::base_palette — verbatim RGBA) ───────────
  var BASE_PALETTE = {
    light: {
      bg: 'rgba(255, 255, 255, 0.92)',
      fg: 'rgba(20, 22, 30, 0.96)',
      muted: 'rgba(20, 22, 30, 0.55)',
      border: 'rgba(20, 22, 30, 0.14)',
      accent: 'rgba(20, 22, 30, 0.96)',
      shadow: '0 1px 6px rgba(0, 0, 0, 0.08)',
      envRing: '#d97706'
    },
    dark: {
      bg: 'rgba(22, 23, 28, 0.92)',
      fg: 'rgba(232, 234, 240, 0.96)',
      muted: 'rgba(232, 234, 240, 0.55)',
      border: 'rgba(232, 234, 240, 0.16)',
      accent: 'rgba(232, 234, 240, 0.96)',
      shadow: '0 1px 6px rgba(0, 0, 0, 0.35)',
      envRing: '#d97706'
    }
  };

  // The seven --omni-* tokens, in render order. Each maps a CSS var suffix to a
  // ThemeTokens field name (camelCase on the JSON boundary).
  var TOKEN_VARS = [
    ['bg', 'bg'],
    ['fg', 'fg'],
    ['muted', 'muted'],
    ['border', 'border'],
    ['accent', 'accent'],
    ['shadow', 'shadow'],
    ['env-ring', 'envRing']
  ];

  // ── Structural / layout CSS (port of omnibar.rs::OMNI_LAYOUT_CSS) ───────────
  // Every color/shadow/border reads a var(--omni-*); buildStyle writes all seven
  // in the same sheet, falling back to the base palette, so none is ever unset.
  var OMNI_LAYOUT_CSS =
    "#elohim-omni { position: fixed; inset: 0 0 auto 0; z-index: 2147483000; " +
    "font-family: ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', " +
    "Roboto, Helvetica, Arial, sans-serif; font-size: 12px; line-height: 1.2; " +
    'pointer-events: none; }\n' +
    '#elohim-omni .omni-chip, #elohim-omni .omni-toolbar { pointer-events: auto; }\n' +
    '#elohim-omni .omni-pill-group { display: block; }\n' +
    '#elohim-omni .omni-chip { position: absolute; top: 0.45rem; left: 50%; ' +
    'transform: translateX(-50%); display: inline-flex; align-items: center; gap: 0.4rem; ' +
    'padding: 0.28rem 0.7rem; background: var(--omni-bg); ' +
    'color: var(--omni-fg); ' +
    'border: 1px solid var(--omni-border); border-radius: 999px; ' +
    'box-shadow: var(--omni-shadow); backdrop-filter: blur(8px); ' +
    'font: inherit; cursor: pointer; }\n' +
    // Author `display` rules beat the browser's own [hidden] rule; this restores it.
    '#elohim-omni [hidden] { display: none !important; }\n' +
    '#elohim-omni :focus-visible { outline: 2px solid var(--omni-accent); ' +
    'outline-offset: 2px; }\n' +
    // While a skip link just before the bar (see afterSkipLink) has focus, the bar
    // sits under it: the app draws that link at 10000.
    'a:focus + #elohim-omni { z-index: 9999; }\n' +
    '#elohim-omni .omni-chip-env { box-shadow: 0 0 0 2px var(--omni-env-ring), ' +
    'var(--omni-shadow); }\n' +
    '#elohim-omni .omni-glyph { display: block; width: 14px; height: 14px; flex: none; ' +
    'color: var(--omni-accent); }\n' +
    '#elohim-omni .omni-label { color: var(--omni-fg); }\n' +
    '#elohim-omni .omni-toolbar { position: absolute; top: 0; left: 0; right: 0; ' +
    'display: none; align-items: center; gap: 0.75rem; padding: 0.5rem 1rem; ' +
    'background: var(--omni-bg); ' +
    'color: var(--omni-fg); ' +
    'border-bottom: 1px solid var(--omni-border); ' +
    'box-shadow: var(--omni-shadow); backdrop-filter: blur(10px); }\n' +
    "#elohim-omni[data-omni-state='expanded'] .omni-toolbar { display: flex; }\n" +
    "#elohim-omni[data-omni-state='expanded'] .omni-pill-group { display: none; }\n" +
    '#elohim-omni .omni-toolbar button, #elohim-omni .omni-toolbar a { ' +
    'background: transparent; border: 1px solid var(--omni-border); ' +
    'border-radius: 6px; padding: 0.25rem 0.6rem; font: inherit; ' +
    'color: var(--omni-fg); text-decoration: none; cursor: pointer; }\n' +
    '#elohim-omni .omni-toolbar button:hover, #elohim-omni .omni-toolbar a:hover { ' +
    'border-color: var(--omni-accent); }\n' +
    '#elohim-omni .omni-epr-group { display: inline-flex; align-items: center; gap: 0.35rem; }\n' +
    '#elohim-omni .omni-epr { display: inline-flex; align-items: center; gap: 0.5rem; }\n' +
    '#elohim-omni .omni-epr-label { color: var(--omni-muted); }\n' +
    '#elohim-omni .omni-epr-value { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }\n' +
    '#elohim-omni .omni-env { display: inline-flex; align-items: center; gap: 0.35rem; ' +
    'border: 1px solid var(--omni-env-ring); }\n' +
    '#elohim-omni .omni-env-tier { text-transform: uppercase; font-weight: 700; ' +
    'font-size: 10px; letter-spacing: 0.04em; }\n' +
    '#elohim-omni .omni-env-build { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }\n' +
    '#elohim-omni .omni-resilience-wrap, #elohim-omni .omni-claims-wrap { ' +
    'position: relative; display: inline-flex; }\n' +
    '#elohim-omni .omni-resilience, #elohim-omni .omni-claims { ' +
    'display: inline-flex; align-items: center; ' +
    'color: var(--omni-fg); padding: 0 0.25rem; ' +
    'background: transparent; border: none; font: inherit; cursor: pointer; }\n' +
    '#elohim-omni .omni-resilience-neutral { font-size: 12px; line-height: 1; }\n' +
    '#elohim-omni .omni-resilience-neutral svg { display: block; }\n' +
    // Drilldown cards: top-chrome affordances fold DOWN, inline-start-aligned
    // (omnibar spec §11 tooltip-direction convention — never up off-screen).
    // The bar's own blur keeps a card's from working, so the card is painted twice
    // over: page text must not show through what it says.
    '#elohim-omni .omni-resilience-card, #elohim-omni .omni-claims-card { ' +
    'position: absolute; top: 100%; ' +
    'inset-inline-start: 0; margin-top: 0.4rem; min-width: 15rem; max-width: 22rem; ' +
    'padding: 0.6rem 0.75rem; text-align: start; ' +
    '--c: var(--omni-bg); ' +
    'background: linear-gradient(var(--c), var(--c)), linear-gradient(var(--c), var(--c)); ' +
    'color: var(--omni-fg); ' +
    'border: 1px solid var(--omni-border); border-radius: 8px; ' +
    'box-shadow: var(--omni-shadow); }\n' +
    '#elohim-omni .omni-resilience-card p { margin: 0 0 0.35rem 0; }\n' +
    '#elohim-omni .omni-resilience-headline { font-weight: 700; }\n' +
    '#elohim-omni .omni-resilience-reassure { color: var(--omni-muted); }\n' +
    '#elohim-omni .omni-resilience-facts { display: block; ' +
    'color: var(--omni-muted); font-size: 11px; }\n' +
    '#elohim-omni .omni-resilience-card a { display: inline-block; margin-top: 0.5rem; }\n' +
    '#elohim-omni .omni-nav-slot { display: inline-flex; align-items: center; }\n' +
    // Nothing to show takes no gap.
    '#elohim-omni .omni-nav-slot:empty, ' +
    '#elohim-omni .omni-claims-wrap:has(> .omni-claims[hidden]) { display: none; }\n' +
    '#elohim-omni .omni-nav { display: inline-flex; align-items: center; gap: 0.3rem; }\n' +
    '#elohim-omni .omni-claims-row { display: flex; align-items: baseline; ' +
    'gap: 0.5rem; margin-bottom: 0.3rem; }\n' +
    '#elohim-omni .omni-claims-leg { flex: 0 0 auto; min-width: 5.5rem; ' +
    'color: var(--omni-muted); font-size: 11px; }\n' +
    // Card links are compact text, not the toolbar's chip-buttons: this rule
    // follows `.omni-toolbar a` in source order at equal specificity, so it wins.
    '#elohim-omni .omni-claims-card a { border: none; border-radius: 0; padding: 0; }\n' +
    '#elohim-omni .omni-epr-link { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; ' +
    'color: var(--omni-fg); text-decoration: none; ' +
    'border-bottom: 1px solid var(--omni-border); }\n' +
    '#elohim-omni .omni-claims-card a:hover { ' +
    'border-bottom-color: var(--omni-accent); }\n' +
    '#elohim-omni .omni-collapse { margin-left: auto; }\n' +
    // Narrow screens: the bar wraps, cards span it, and the chip leaves while
    // the person reads on down. Keyboard focus always brings the chip back.
    '@media (max-width: 640px) {\n' +
    '#elohim-omni .omni-toolbar { flex-wrap: wrap; gap: 0.35rem; ' +
    'padding: 0.4rem 2.4rem 0.4rem 0.5rem; }\n' +
    // However many rows it takes, the way out stays in the first one.
    '#elohim-omni .omni-collapse { position: absolute; top: 0.4rem; right: 0.5rem; }\n' +
    '#elohim-omni .omni-epr-group > *, #elohim-omni .omni-toolbar > button { ' +
    'padding-inline: 0.45rem; }\n' +
    '#elohim-omni .omni-resilience-wrap, #elohim-omni .omni-claims-wrap { position: static; }\n' +
    '#elohim-omni .omni-resilience-card, #elohim-omni .omni-claims-card { ' +
    'inset-inline: 0.5rem; max-width: none; }\n' +
    '#elohim-omni[data-omni-away] .omni-chip:not(:focus-visible) { ' +
    'transform: translate(-50%, -4rem); opacity: 0; }\n' +
    '}\n' +
    '@media (max-width: 380px) { #elohim-omni .omni-epr-label { display: none; } }\n' +
    '@media (prefers-reduced-motion: no-preference) {\n' +
    '#elohim-omni .omni-chip { transition: transform 0.2s ease, opacity 0.2s ease; }\n' +
    '}\n';

  // ── CSS-value allowlist (port of omnibar.rs::is_safe_token_value) ───────────
  // A theme token is read raw from the EPR content node's metadata.theme and
  // spliced into a client-side <style>. Reject any value that could break out of
  // the `--omni-*: <value>;` declaration or smuggle a fetch/expression: a `;`,
  // `}`, `{`, `<`, or `@` ends/escapes the declaration or rule, and `url(` /
  // `expression(` pull in external/active content. Legitimate tokens
  // (`rgba(...)`, `#hex`, named colors, the `0 1px 6px rgba(0,0,0,0.08)`
  // box-shadow) contain none of these, so the deny-list passes them untouched.
  function isSafeTokenValue(value) {
    if (typeof value !== 'string') return false;
    if (/[;{}<@]/.test(value)) return false;
    if (/url\s*\(/i.test(value)) return false;
    if (/expression\s*\(/i.test(value)) return false;
    return true;
  }

  // ── Token-block / style synthesis (port of render_omnibar_style) ────────────
  function tokenBlock(tokens, indent) {
    var pad = indent || '  ';
    var out = '';
    for (var i = 0; i < TOKEN_VARS.length; i++) {
      var suffix = TOKEN_VARS[i][0];
      var field = TOKEN_VARS[i][1];
      var value = tokens && tokens[field] != null ? tokens[field] : BASE_PALETTE.light[field];
      // Reject an unsafe token value (CSS-injection guard) → base-palette default.
      if (!isSafeTokenValue(value)) value = BASE_PALETTE.light[field];
      out += pad + '--omni-' + suffix + ': ' + value + ';\n';
    }
    return out;
  }

  // Resolve the (light, dark) token sets the style should bind, mirroring
  // resolve_token_sets: EPR tokens occupy the slot matching their scheme, the
  // base palette supplies the other slot.
  function resolveTokenSets(theme) {
    if (!theme || !theme.tokens) {
      return { light: BASE_PALETTE.light, dark: BASE_PALETTE.dark };
    }
    var scheme = normalizeScheme(theme.colorScheme);
    if (scheme === 'dark') {
      // The EPR's tokens are its dark set; base supplies the light default.
      return { light: BASE_PALETTE.light, dark: theme.tokens };
    }
    // light | auto: EPR tokens are the light set; base supplies the dark override.
    return { light: theme.tokens, dark: BASE_PALETTE.dark };
  }

  function normalizeScheme(scheme) {
    return scheme === 'dark' || scheme === 'light' ? scheme : 'auto';
  }

  // Build the scoped style text (port of render_omnibar_style authority chain).
  function buildStyle(theme) {
    var sets = resolveTokenSets(theme);
    var scheme = normalizeScheme(theme && theme.colorScheme);
    var css = '';

    // (1) :root default — light for auto/light, dark for dark.
    var rootTokens = scheme === 'dark' ? sets.dark : sets.light;
    css += ':root {\n' + tokenBlock(rootTokens) + '}\n';

    // (2) Auto only: prefers-color-scheme dark override with the dark set.
    if (scheme === 'auto') {
      css += '@media (prefers-color-scheme: dark) {\n';
      // Only an explicit choice opts out: the app writes data-theme="device"
      // when the person has chosen nothing.
      css += "  :root:not([data-theme='light']):not([data-theme='dark']) {\n";
      css += tokenBlock(sets.dark, '    ');
      css += '  }\n';
      css += '}\n';
    }

    // (3) data-theme override hooks — the client toggle always wins.
    css += ":root[data-theme='light'] {\n" + tokenBlock(sets.light) + '}\n';
    css += ":root[data-theme='dark'] {\n" + tokenBlock(sets.dark) + '}\n';

    css += OMNI_LAYOUT_CSS;
    return css;
  }

  function applyStyle(theme) {
    try {
      var existing = document.getElementById(STYLE_ID);
      if (existing && existing.parentNode) existing.parentNode.removeChild(existing);
      var style = document.createElement('style');
      style.id = STYLE_ID;
      style.textContent = buildStyle(theme);
      (document.head || document.documentElement).appendChild(style);
    } catch (e) {
      /* styling is best-effort; an unstyled bar still works. */
    }
  }

  // On a record's page, anchored and focused items stop below the chip or bar.
  // The rule sits in a layer of its own at the top of the head, so any rule the
  // page writes wins, layered or not. Elsewhere it is off: a page that snaps to
  // full screens must keep its own stops.
  var clearance = null;
  function publishClearance() {
    if (!clearance) {
      clearance = document.createElement('style');
      clearance.textContent =
        '@layer elohim-omni { html { scroll-padding-top: ' +
        'calc(var(--omni-inset-top, 0px) + 2.75rem); } }';
      document.head.insertBefore(clearance, document.head.firstChild);
    }
    clearance.disabled = !/^\/epr\/./.test(herePath());
  }

  // Drawn inline: the characters these replace are missing from many fonts and
  // showed as blank gaps.
  function icon(shapes) {
    return '<svg class="omni-glyph" viewBox="0 0 20 20" aria-hidden="true">' + shapes + '</svg>';
  }
  var MARK = icon(
    '<path d="M4 15L10 4L16 13Z" fill="none" stroke="#d4a03e" stroke-width="1.5"/>' +
      '<g fill="currentColor"><circle cx="4" cy="15" r="2.6"/><circle cx="10" cy="4" r="2.6"/>' +
      '<circle cx="16" cy="13" r="2.6"/></g>'
  );
  var HALF = icon(
    '<circle cx="10" cy="10" r="7" fill="none" stroke="currentColor" stroke-width="1.8"/>' +
      '<path d="M10 3a7 7 0 0 1 0 14Z" fill="currentColor"/>'
  );
  var PERSON = icon(
    '<g fill="currentColor"><circle cx="10" cy="6" r="3.6"/><path d="M3 18a7 7 0 0 1 14 0Z"/></g>'
  );

  var CLAIMS = icon(
    '<path d="M10 2L18 10L10 18L2 10Z" fill="none" stroke="currentColor" stroke-width="1.6"/>' +
      '<path d="M10 6.5L13.5 10L10 13.5L6.5 10Z" fill="currentColor"/>'
  );
  function arrow(d) {
    return icon('<path d="' + d + '" fill="none" stroke="currentColor" stroke-width="1.8"/>');
  }

  // A previous or next link, or nothing when its address is not one we allow.
  function navLink(dir, link) {
    var href = link ? safeHref(link.href, null) : null;
    if (!href) return '';
    var back = dir === 'back';
    var label = htmlEscape(link.label || (back ? 'Previous' : 'Next'));
    return (
      '<a href="' + htmlEscape(href) + '" class="omni-nav omni-nav-' + dir +
      '" title="' + label + '" aria-label="' + label + '">' +
      (back ? arrow('M17 10H4M9 4L3 10L9 16') + label : label + arrow('M3 10H16M11 4L17 10L11 16')) +
      '</a>'
    );
  }

  // ── Markup synthesis (port of render_omnibar_markup) ────────────────────────
  // Returns the inner HTML for #elohim-omni. Every interpolated value is
  // HTML-escaped. Behavior is expressed as data-omni-* hooks the listener wires.
  function buildMarkup(ctx) {
    var slug = ctx.slug || '';
    var title = ctx.title || '';
    var path = htmlEscape((recordFromPath(herePath()) && eprPath(slug)) || '');
    var truncated = htmlEscape(truncateAddress(slug));

    var envTier = ctx.envTier || '';
    var buildMarker = ctx.buildMarker || '';
    var envVisible =
      !!ctx.showEnv && envTier !== '' && envTier !== 'production';
    var shortBuild = buildMarker ? Array.from(buildMarker).slice(0, 7).join('') : '';

    var html = '';

    // === COLLAPSED CHIP: the `elohim-protocol` pill ===
    html += '<div class="omni-pill-group">';
    var chipClass = envVisible ? 'omni-chip omni-chip-env' : 'omni-chip';
    html +=
      '<button type="button" class="' +
      chipClass +
      '" data-omni-action="toggle" aria-expanded="false" aria-controls="elohim-omni-bar" ' +
      'aria-label="Elohim Protocol — click for details">';
    html += MARK;
    html += '<span class="omni-label">elohim-protocol</span>';
    html += '</button>';
    html += '</div>';

    // === EXPANDED TOOLBAR ===
    html += '<div class="omni-toolbar" id="elohim-omni-bar" role="region" aria-label="Protocol context">';

    // Back nav SLOT: the island's target (ctx.navBack), else filled on first
    // expand from the EPR nav-context API (`fillNavSlot`).
    html += '<span class="omni-nav-slot" data-omni-nav-slot="back">';
    html += navLink('back', ctx.navBack);
    html += '</span>';

    // EPR group: on a record, a link to its own page; a copy of the address
    // (`shareAddress`); and the (optional) env-context badge.
    html += '<span class="omni-epr-group">';
    if (path) {
      html +=
        '<a class="omni-epr" data-omni-epr href="' +
        path +
        '" title="Open the page for ' +
        htmlEscape(title || slug) +
        '">';
      html += '<span class="omni-epr-label">EPR</span>';
      html += '<code class="omni-epr-value">' + truncated + '</code>';
      html += '</a>';
    }
    html +=
      '<button type="button" class="omni-copy" data-omni-action="copy">Copy link</button>';

    if (envVisible) {
      var tier = htmlEscape(envTier);
      html +=
        '<a href="/doorway/elohim" class="omni-env" title="Serving environment: ' +
        tier +
        '" aria-label="Serving environment: ' +
        tier +
        '">';
      html += '<span class="omni-env-tier">' + tier + '</span>';
      if (shortBuild) {
        html += '<code class="omni-env-build">' + htmlEscape(shortBuild) + '</code>';
      }
      html += '</a>';
    }
    html += '</span>';

    // Resilience indicator — neutral glyph; JS swaps it on first expand from
    // the live household snapshot, and click drills down into the card.
    if (hasHolders()) {
      html += '<span class="omni-resilience-wrap">';
      html +=
        '<button type="button" class="omni-resilience" ' +
        'data-omni-action="resilience-toggle" aria-expanded="false" ' +
        'aria-label="Resilience indicator">';
      html +=
        '<span class="omni-resilience-neutral" data-omni-resilience-glyph ' +
        'title="Resilience snapshot unavailable">◉</span>';
      html += '</button>';
      html += '<div class="omni-resilience-card" data-omni-resilience-card hidden></div>';
      html += '</span>';
    }

    // Backing-claims indicator — starts HIDDEN and stays hidden unless the
    // EPR has claims to show (no empty flyout).
    html += '<span class="omni-claims-wrap">';
    html +=
      '<button type="button" class="omni-claims" ' +
      'data-omni-action="claims-toggle" aria-expanded="false" ' +
      'aria-label="Backing claims" hidden>';
    html +=
      '<span class="omni-claims-glyph" data-omni-claims-glyph ' +
      'title="Backing claims">' + CLAIMS + '</span>';
    html += '</button>';
    html += '<div class="omni-claims-card" data-omni-claims-card hidden></div>';
    html += '</span>';

    // Forward nav SLOT (island target if supplied, else nav-context-resolved).
    html += '<span class="omni-nav-slot" data-omni-nav-slot="forward">';
    html += navLink('forward', ctx.navForward);
    html += '</span>';

    // Fair-trade receipt — what was traded for this visit, in the words a
    // friend would use, with the precise form ONE request away (never the first
    // thing said). Absent when the doorway that answered accounted for nothing:
    // a chrome that always showed a receipt line would be asserting an exchange
    // nobody recorded.
    var receipt = ctx.receipt;
    if (receipt && receipt.href) {
      var receiptHref = htmlEscape(safeHref(receipt.href, ''));
      if (receiptHref) {
        html +=
          '<a href="' +
          receiptHref +
          '" class="omni-receipt" data-omni-receipt title="' +
          htmlEscape(receipt.sentence || '') +
          '">' +
          htmlEscape(receipt.label || 'What this visit traded') +
          '</a>';
      }
    }

    // Account link — hidden + data-omni-account hook when unauthenticated.
    var accountHref = htmlEscape(safeHref(ctx.accountHref || '/account', '/account'));
    var hiddenAttr = ctx.authenticated ? '' : ' hidden';
    html +=
      '<a href="' +
      accountHref +
      '" class="omni-account" data-omni-account aria-label="Account"' +
      hiddenAttr +
      '>' +
      PERSON +
      '</a>';

    // Theme toggle (opt-in; default on).
    if (ctx.showThemeToggle !== false) {
      html +=
        '<button type="button" class="omni-theme" data-omni-action="theme-toggle" ' +
        'aria-label="Toggle theme">' +
        HALF +
        '</button>';
    }

    // Build marker inline — only when present AND not shown in the env badge.
    if (buildMarker && !envVisible) {
      html +=
        '<span class="omni-marker" title="' + htmlEscape(buildMarker) + '">via ' +
        htmlEscape(truncateAddress(buildMarker)) + '</span>';
    }

    // Collapse.
    html +=
      '<button type="button" class="omni-collapse" data-omni-action="toggle" ' +
      'aria-expanded="true" aria-controls="elohim-omni-bar" aria-label="Collapse">×</button>';

    html += '</div>';
    return html;
  }

  // ── Theme restore (port of omni-enhance.js) ─────────────────────────────────
  function restoreTheme() {
    try {
      var stored = window.localStorage ? window.localStorage.getItem(THEME_KEY) : null;
      if (stored === 'light' || stored === 'dark') {
        document.documentElement.dataset.theme = stored;
      }
    } catch (e) {
      /* localStorage may throw (private mode, disabled); ignore. */
    }
  }

  // ── aria-live announcer ─────────────────────────────────────────────────────
  var liveRegion = null;
  function announce(msg) {
    try {
      if (!liveRegion) {
        liveRegion = document.createElement('div');
        liveRegion.setAttribute('aria-live', 'polite');
        liveRegion.setAttribute('aria-atomic', 'true');
        liveRegion.style.cssText =
          'position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap;';
        document.body.appendChild(liveRegion);
      }
      liveRegion.textContent = '';
      window.setTimeout(function () {
        liveRegion.textContent = msg;
      }, 30);
    } catch (e) {
      /* announcement is best-effort. */
    }
  }

  // ── Toggle expand/collapse ─────────────────────────────────────────────────
  // Focus follows: into the bar on open, back to the chip on collapse, unless
  // the person is leaving for a place on the page (keepFocus).
  function setExpanded(omni, open, keepFocus) {
    if (!omni) return;
    if (open) {
      // Before focus goes in, or the next Tab would move the bar and repeat it.
      afterSkipLink(omni, true);
      followLocation(omni);
    }
    else closeCards(omni);
    showState(omni, open);
    if (!keepFocus) focusOn(open ? firstControl(omni) : omni.querySelector('.omni-chip'));
  }

  function showState(omni, open) {
    omni.setAttribute('data-omni-state', open ? 'expanded' : 'pill');
    omni.removeAttribute('data-omni-away');
    var chip = omni.querySelector('.omni-chip');
    if (chip) chip.setAttribute('aria-expanded', open ? 'true' : 'false');
    publishInset(omni);
    if (open) {
      maybeLoadResilience(omni);
      maybeLoadClaims(omni);
    }
  }

  function firstControl(omni) {
    return omni.querySelector('.omni-toolbar a[href], .omni-toolbar button');
  }

  function focusOn(el) {
    if (el) el.focus({ preventScroll: true });
  }

  function isExpanded(omni) {
    return !!omni && omni.getAttribute('data-omni-state') === 'expanded';
  }

  // The height the bar takes from the top of the page, for pages that lay out
  // around it. The collapsed chip floats and takes none.
  function publishInset(omni) {
    var bar = isExpanded(omni) ? omni.querySelector('.omni-toolbar') : null;
    document.documentElement.style.setProperty(
      '--omni-inset-top',
      (bar ? Math.ceil(bar.getBoundingClientRect().height) : 0) + 'px'
    );
  }

  // Close every open card but `except`; returns the button of one it closed.
  function closeCards(omni, except) {
    var closed = null;
    var btns = omni.querySelectorAll('.omni-toolbar [aria-expanded="true"]:not(.omni-collapse)');
    for (var i = 0; i < btns.length; i++) {
      if (btns[i] === except) continue;
      btns[i].setAttribute('aria-expanded', 'false');
      if (btns[i].nextElementSibling) btns[i].nextElementSibling.setAttribute('hidden', '');
      closed = btns[i];
    }
    return closed;
  }

  // Escape closes one layer at a time, card then bar. It acts only when focus
  // is in the bar or nowhere, so a page's own field or dialog keeps its Escape.
  function onKeydown(evt) {
    var omni = document.getElementById(OMNI_ID);
    if (evt.key !== 'Escape' || evt.defaultPrevented || !isExpanded(omni)) return;
    var at = document.activeElement;
    if (at && at !== document.body && !omni.contains(at)) return;
    evt.preventDefault();
    evt.stopPropagation();
    var btn = closeCards(omni);
    if (btn) focusOn(btn);
    else setExpanded(omni, false);
  }

  // Scrolling down sends the chip away, scrolling up or reaching the top brings
  // it back; travel under 6px is held over, so jitter does nothing. The CSS
  // acts on this on narrow screens only.
  function chipScroll(prev, y) {
    if (y <= 8) return { y: y, away: false };
    if (Math.abs(y - prev.y) < 6) return prev;
    return { y: y, away: y > prev.y };
  }

  function watchPage(omni) {
    var seen = { y: window.scrollY || 0, away: false };
    window.addEventListener(
      'scroll',
      function () {
        seen = chipScroll(seen, window.scrollY || 0);
        if (seen.away && !isExpanded(omni)) omni.setAttribute('data-omni-away', '');
        else omni.removeAttribute('data-omni-away');
      },
      { passive: true }
    );
    document.addEventListener(
      'keydown',
      function (evt) {
        if (evt.key === 'Tab') afterSkipLink(omni);
        else onKeydown(evt);
      },
      true
    );
    publishInset(omni);
    window.addEventListener('resize', function () {
      publishInset(omni);
    });
    watchBar(omni);
  }

  // The bar also changes height when a late reading or nav link wraps it.
  function watchBar(omni) {
    if (typeof window.ResizeObserver !== 'function') return;
    new window.ResizeObserver(function () {
      publishInset(omni);
    }).observe(omni.querySelector('.omni-toolbar'));
  }

  // What 'Copy link' shares, worked out when it is pressed: the record's own
  // address on a record, this page's address anywhere else.
  function shareAddress(slug) {
    var here = window.location;
    return (recordFromPath(herePath()) && eprUrl(here.origin, slug)) || here.href;
  }

  function copyAddress(el) {
    function say(shown, spoken) {
      el.textContent = shown;
      announce(spoken);
      window.setTimeout(function () {
        el.textContent = 'Copy link';
      }, 2000);
    }
    function failed() {
      say('Not copied', 'The link could not be copied');
    }
    var clip = navigator.clipboard;
    if (!clip || typeof clip.writeText !== 'function') return failed();
    clip.writeText(shareAddress(mountedCtx.slug)).then(function () {
      say('Copied', 'Link copied');
    }, failed);
  }

  // The theme on screen now: the person's choice, else the one the record fixes
  // for itself, else the device's.
  function themeInForce(chosen, deviceDark, fixed) {
    if (chosen === 'light' || chosen === 'dark') return chosen;
    if (fixed === 'light' || fixed === 'dark') return fixed;
    return deviceDark ? 'dark' : 'light';
  }

  // ── Theme toggle (flip, persist, broadcast) ────────────────────────────────
  function toggleTheme() {
    var root = document.documentElement;
    var current = themeInForce(
      root.dataset.theme,
      !!window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches,
      mountedCtx.theme && mountedCtx.theme.colorScheme
    );
    var next = current === 'dark' ? 'light' : 'dark';
    root.dataset.theme = next;
    try {
      if (window.localStorage) window.localStorage.setItem(THEME_KEY, next);
    } catch (e) {
      /* persistence is best-effort. */
    }
    try {
      window.dispatchEvent(
        new CustomEvent('elohim-theme-changed', { detail: { theme: next } })
      );
    } catch (e) {
      /* CustomEvent should always be available; guard anyway. */
    }
    announce('Theme set to ' + next);
  }

  // ── Lazy resilience snapshot (best-effort, on first expand only) ───────────
  // data-omni-resilience-loaded is TRI-STATE so the DOM itself testifies:
  // "loading" (fetch in flight / re-entry guard) → "applied" (glyph+card
  // populated) or "unmatched" (fetch failed OR payload had no mappable
  // fields — the state that distinguishes network trouble from a
  // contract mismatch at a glance).
  function maybeLoadResilience(omni) {
    if (!omni || !hasHolders() || omni.getAttribute('data-omni-resilience-loaded')) return;
    var slug = omni.getAttribute('data-omni-resilience-slug');
    if (!slug || typeof window.fetch !== 'function') return;
    omni.setAttribute('data-omni-resilience-loaded', 'loading');

    // Prefer the /household variant (felt-status idiom, omnibar spec §11);
    // fall back to the base snapshot for older storage builds.
    var base = '/api/v1/resilience/' + encodeURIComponent(slug);
    var opts = { headers: { accept: 'application/json' }, credentials: 'same-origin' };
    function fetchBase() {
      return window.fetch(base, opts).then(function (r2) {
        if (!r2 || !r2.ok) return null;
        return r2.json();
      });
    }
    window
      .fetch(base + '/household', opts)
      .then(function (resp) {
        if (resp && resp.ok) {
          // A 200 whose body fails to parse (e.g. an older build's catch-all
          // serving the HTML shell) still falls back to the base snapshot.
          return resp.json().catch(fetchBase);
        }
        return fetchBase();
      })
      .then(function (data) {
        if (omni.getAttribute('data-omni-slug') !== slug) return; // moved on
        if (!data) {
          omni.setAttribute('data-omni-resilience-loaded', 'unmatched');
          return;
        }
        applyResilience(omni, data);
      })
      .catch(function () {
        /* best-effort; leave the neutral glyph. */
        if (omni.getAttribute('data-omni-slug') !== slug) return; // moved on
        omni.setAttribute('data-omni-resilience-loaded', 'unmatched');
      });
  }

  // ── Resilience dial — deterministic three-plane glyph ─────────────────────
  // One dial, three complications in FIXED slots (watch-face discipline —
  // nothing moves, only state changes; same snapshot → same drawing; every
  // state keeps the vertical mirror axis). Design sheet:
  // app/graphos/design-assets/curated/omni-resilience-dial/index.html
  //   bezel ring  = doorway plane (reach hint): solid=local · +crown=local-hub
  //                 · dashed=remote
  //   orbit triad = p2p plane (replication vs the content's floor): symmetric
  //                 configs 0={} 1={bottom} 2={top pair + chord} 3=all; the
  //                 triad CLOSES only when the floor is met (protected)
  //   center mark = dht plane (trust): commitment-backed → amber 4-point star
  //                 (the elohim seal), else hollow dot
  // Unmeasured stays honest: all orbit slots faint, never a fake verdict.
  var SVG_NS = 'http://www.w3.org/2000/svg';
  var DIAL_AMBER = 'var(--omni-amber, #D4A03E)';

  function svgEl(name, attrs) {
    var e = document.createElementNS(SVG_NS, name);
    for (var k in attrs) {
      if (Object.prototype.hasOwnProperty.call(attrs, k)) e.setAttribute(k, String(attrs[k]));
    }
    return e;
  }

  // Doorway-plane hint from the serving location (client-side, best-effort):
  // loopback (Tauri sidecar, local dev stack) → local; mDNS *.local or
  // private-LAN host → local-hub; anything else → remote.
  function reachHint() {
    try {
      var h = (window.location && window.location.hostname) || '';
      if (h === 'localhost' || h === '127.0.0.1' || h === '[::1]' || h === 'tauri.localhost') {
        return 'local';
      }
      if (
        /\.local$/.test(h) ||
        /^10\./.test(h) ||
        /^192\.168\./.test(h) ||
        /^172\.(1[6-9]|2\d|3[01])\./.test(h)
      ) {
        return 'hub';
      }
      return 'remote';
    } catch (e) {
      return 'remote';
    }
  }

  function renderDial(state) {
    var s = svgEl('svg', { width: 18, height: 18, viewBox: '0 0 24 24', 'aria-hidden': 'true' });
    var cx = 12;
    var cy = 12;
    // bezel — doorway plane
    var bezel = svgEl('circle', {
      cx: cx, cy: cy, r: 10.5, fill: 'none', stroke: 'currentColor', 'stroke-width': 1.6
    });
    if (state.reach === 'remote') {
      bezel.setAttribute('stroke-dasharray', '2.4 2.2');
      bezel.setAttribute('opacity', '0.65');
    }
    s.appendChild(bezel);
    if (state.reach === 'hub') {
      // the "crown" at 12 o'clock — the home-hub antenna, on the mirror axis
      s.appendChild(svgEl('line', {
        x1: 12, y1: 0.2, x2: 12, y2: 3.4,
        stroke: 'currentColor', 'stroke-width': 1.6, 'stroke-linecap': 'round'
      }));
    }
    // orbit triad — p2p plane (slots: 0=topL 210° · 1=topR 330° · 2=bottom 90°)
    var R = 6.8;
    var pts = [210, 330, 90].map(function (a) {
      var r = (a * Math.PI) / 180;
      return { x: cx + R * Math.cos(r), y: cy + R * Math.sin(r) };
    });
    var lit = state.measured ? Math.max(0, Math.min(3, state.lit)) : 0;
    // symmetric configuration per count — a state display, not an accumulation
    var CONFIG = [[], [2], [0, 1], [0, 1, 2]];
    var on = CONFIG[lit];
    var stroke = state.sealed ? DIAL_AMBER : 'currentColor';
    var chords =
      lit >= 2 ? (lit === 3 && state.floorMet ? [[0, 1], [1, 2], [2, 0]] : [[0, 1]]) : [];
    for (var c = 0; c < chords.length; c++) {
      s.appendChild(svgEl('line', {
        x1: pts[chords[c][0]].x, y1: pts[chords[c][0]].y,
        x2: pts[chords[c][1]].x, y2: pts[chords[c][1]].y,
        stroke: stroke, 'stroke-width': 1.2, opacity: 0.9
      }));
    }
    for (var i = 0; i < pts.length; i++) {
      var isOn = on.indexOf(i) !== -1;
      s.appendChild(svgEl('circle', {
        cx: pts[i].x, cy: pts[i].y, r: isOn ? 2.0 : 1.4,
        fill: isOn ? stroke : 'none',
        stroke: isOn ? 'none' : 'currentColor', 'stroke-width': 1.0,
        opacity: isOn ? 1 : state.measured ? 0.4 : 0.22
      }));
    }
    // center — dht trust plane
    if (state.sealed) {
      var d = '';
      for (var j = 0; j < 8; j++) {
        var a = -Math.PI / 2 + (j * Math.PI) / 4;
        var r = j % 2 === 0 ? 3.4 : 1.05;
        d += (j === 0 ? 'M' : 'L') + (cx + r * Math.cos(a)).toFixed(2) + ' ' +
          (cy + r * Math.sin(a)).toFixed(2);
      }
      s.appendChild(svgEl('path', { d: d + 'Z', fill: DIAL_AMBER }));
    } else {
      s.appendChild(svgEl('circle', {
        cx: cx, cy: cy, r: 1.5, fill: 'none',
        stroke: 'currentColor', 'stroke-width': 1, opacity: 0.55
      }));
    }
    return s;
  }

  // Map the ResilienceSnapshotView wire shape onto the dial's three planes.
  function dialStateFromSnapshot(data, status, felt) {
    var floor = felt && felt.floor && typeof felt.floor === 'object' ? felt.floor : null;
    var has =
      floor && typeof floor.hasHouseholds === 'number'
        ? floor.hasHouseholds
        : typeof data.stewardingCollectives === 'number'
          ? data.stewardingCollectives
          : 0;
    return {
      reach: reachHint(),
      measured: data.distributionState !== 'unmeasured',
      lit: Math.min(3, has),
      floorMet: status === 'protected',
      sealed:
        typeof data.commitmentBackedCollectives === 'number' &&
        data.commitmentBackedCollectives > 0
    };
  }

  function applyResilience(omni, data) {
    try {
      // Real wire contract (resilience-snapshot-view.schema.json):
      // protectionStatus + coverageShortfall (+ feltStatus on /household).
      var status =
        typeof data.protectionStatus === 'string' ? data.protectionStatus : null;
      var felt = data.feltStatus && typeof data.feltStatus === 'object' ? data.feltStatus : null;
      var headline = felt && typeof felt.headline === 'string' ? felt.headline : null;
      var label = headline || statusWords(status);
      if (!status && !label) {
        omni.setAttribute('data-omni-resilience-loaded', 'unmatched');
        return;
      }
      omni.setAttribute('data-omni-resilience-loaded', 'applied');
      var ds = dialStateFromSnapshot(data, status, felt);
      var marks = omni.querySelectorAll('[data-omni-resilience-glyph]');
      for (var i = 0; i < marks.length; i++) {
        while (marks[i].firstChild) marks[i].removeChild(marks[i].firstChild);
        marks[i].appendChild(renderDial(ds));
        if (label) marks[i].setAttribute('title', label);
        // page-model legibility: the DOM testifies each plane's state
        marks[i].setAttribute('data-omni-dial-reach', ds.reach);
        marks[i].setAttribute('data-omni-dial-lit', String(ds.lit));
        marks[i].setAttribute('data-omni-dial-floor', ds.floorMet ? 'met' : 'short');
        marks[i].setAttribute('data-omni-dial-sealed', ds.sealed ? '1' : '0');
        marks[i].setAttribute('data-omni-dial-measured', ds.measured ? '1' : '0');
      }
      renderResilienceCard(omni, data, status, felt);
    } catch (e) {
      /* never let a projection-shape surprise break the page — but never
       * strand the marker on "loading" either (a post-"applied" throw keeps
       * its applied state; only an early throw downgrades). */
      if (omni.getAttribute('data-omni-resilience-loaded') === 'loading') {
        omni.setAttribute('data-omni-resilience-loaded', 'unmatched');
      }
    }
  }

  /// Fill the drilldown card from the snapshot. Text via textContent only —
  /// snapshot strings never touch innerHTML.
  function renderResilienceCard(omni, data, status, felt) {
    var card = omni.querySelector('[data-omni-resilience-card]');
    if (!card) return;
    while (card.firstChild) card.removeChild(card.firstChild);

    function line(cls, text) {
      if (!text) return;
      var p = document.createElement('p');
      p.className = cls;
      p.textContent = text;
      card.appendChild(p);
    }

    line('omni-resilience-headline', (felt && felt.headline) || statusWords(status));
    line('omni-resilience-reassure', felt && REASSURANCE[felt.reassurance]);
    line('omni-resilience-facts', holdingFacts(data, felt).join(' · '));

    var path = eprPath(omni.getAttribute('data-omni-slug'));
    if (path && recordFromPath(herePath())) {
      var a = document.createElement('a');
      a.setAttribute('href', path + '#holds');
      a.textContent = 'See who holds it';
      card.appendChild(a);
    }
  }

  // The snapshot's states in plain words. An unknown state says nothing.
  var REASSURANCE = {
    protected: 'Enough households hold this.',
    watching: 'Still held, with less to spare than it should have.',
    'needs-help': 'It needs another household to hold it.',
    'not-yet-seen': 'We have not measured this one yet.'
  };
  function statusWords(status) {
    if (status === 'protected') return 'Enough households hold this';
    if (status === 'partial') return 'Held, but not by enough households yet';
    if (status === 'at-risk') return 'Too few households hold this';
    return null;
  }

  // Supporting facts, in words: a ratio such as 0.2857143 is never shown. An
  // unmeasured snapshot's counts are not zeros, so none are given.
  function holdingFacts(data, felt) {
    if (data.distributionState === 'unmeasured') return felt ? [] : ['Not measured yet'];
    var facts = [];
    var held = data.stewardingCollectives;
    if (!felt && typeof held === 'number') {
      facts.push('Held by ' + held + (held === 1 ? ' household or group' : ' households or groups'));
    }
    var short = data.coverageShortfall;
    if (typeof short === 'number' && short > 0) {
      facts.push(Math.ceil(short) + ' more needed');
    }
    if (typeof data.diversityScore === 'number') {
      facts.push(
        data.diversityScore >= 1 ? 'Spread as widely as asked' : 'Not yet spread as widely as asked'
      );
    }
    return facts;
  }

  // ── Backing claims (EPR nav-context + raw coupling legs) ──────────────────
  // An EPR is coupled to the claims that back it (story, value, governance) and
  // sits inside a graph. Two read-only Category-C projections serve that, and
  // the element resolves both itself on first expand:
  //   GET /api/v1/epr/{slug|cid}/nav-context → prev · next · partOf[] · related[]
  //   GET /api/v1/epr/{slug|cid}/raw         → coupling{knowledge,value,governance}
  // Both accept a slug or a CIDv1. They are fetched in PARALLEL with INDEPENDENT
  // failure handling: either one alone still fills what it knows.
  //
  // data-omni-claims-loaded is TRI-STATE (mirrors the resilience marker so the
  // DOM itself testifies): "loading" (fetches in flight / re-entry guard) →
  // "applied" (at least one claim link rendered) or "unmatched" (both
  // projections absent/404/empty — nothing to show, so the group stays hidden
  // and the omnibar stays quiet).
  var CLAIM_LEGS = [
    ['knowledge', 'story'],
    ['value', 'value'],
    ['governance', 'governance']
  ];
  var CLAIM_REF_CAP = 4;

  // An EPR ref is either an EprNavRef object ({cid,label?,resilienceTier?} —
  // epr-nav-context-view.schema.json) or a bare CID string (the /raw coupling
  // legs + reversePartOf). Normalize to the CID.
  function refCid(ref) {
    if (!ref) return '';
    if (typeof ref === 'string') return ref;
    return typeof ref.cid === 'string' ? ref.cid : '';
  }

  // The universal EPR address (doorway §12.1): every claim link targets
  // /epr/{cid}, which serves the lens-complete shell viewer for that atom.
  function eprHref(cid) {
    return safeHref('/epr/' + encodeURIComponent(cid), null);
  }

  // Build a claim link element. textContent only — projection strings never
  // touch innerHTML — and the href goes through the safeHref allowlist.
  function eprLinkEl(ref) {
    var cid = refCid(ref);
    if (!cid) return null;
    var href = eprHref(cid);
    if (!href) return null;
    var a = document.createElement('a');
    a.className = 'omni-epr-link';
    a.setAttribute('href', href);
    a.setAttribute('data-omni-epr-link', cid);
    a.setAttribute('title', cid);
    var label = ref && typeof ref.label === 'string' && ref.label ? ref.label : truncateAddress(cid);
    a.textContent = label;
    if (ref && typeof ref.resilienceTier === 'string') {
      a.setAttribute('data-omni-epr-tier', ref.resilienceTier);
    }
    return a;
  }

  // Fill a nav slot the inline island did NOT supply. A slot with a child is
  // island-authored and is never overwritten — the island still wins when it
  // speaks; the element only resolves what was left to it.
  function fillNavSlot(omni, dir, ref) {
    var slot = omni.querySelector('[data-omni-nav-slot="' + dir + '"]');
    if (!slot || slot.firstChild) return false;
    var cid = refCid(ref);
    if (!cid) return false;
    var href = eprHref(cid);
    if (!href) return false;
    var label = (ref && typeof ref.label === 'string' && ref.label) || truncateAddress(cid);
    slot.innerHTML = navLink(dir, { href: href, label: label });
    slot.firstChild.setAttribute('data-omni-nav-resolved', 'nav-context');
    return true;
  }

  // Render the claims card. Returns the number of links rendered (0 ⇒ nothing
  // to show; the caller keeps the group hidden).
  function renderClaimsCard(omni, nav, raw) {
    var card = omni.querySelector('[data-omni-claims-card]');
    if (!card) return 0;
    while (card.firstChild) card.removeChild(card.firstChild);
    var count = 0;

    function row(legKey, legLabel, ref) {
      var link = eprLinkEl(ref);
      if (!link) return;
      var r = document.createElement('div');
      r.className = 'omni-claims-row';
      r.setAttribute('data-omni-claim-leg', legKey);
      var l = document.createElement('span');
      l.className = 'omni-claims-leg';
      l.textContent = legLabel;
      r.appendChild(l);
      r.appendChild(link);
      card.appendChild(r);
      count += 1;
    }

    // (1) The three coupling legs — the EPR's backing claims (EprRawView).
    var coupling = raw && raw.coupling && typeof raw.coupling === 'object' ? raw.coupling : {};
    for (var i = 0; i < CLAIM_LEGS.length; i++) {
      row(CLAIM_LEGS[i][0], CLAIM_LEGS[i][1], coupling[CLAIM_LEGS[i][0]]);
    }

    // (2) part of — nav-context's partOf refs, else /raw's reversePartOf CIDs
    //     (independent failure handling: whichever projection answered).
    var partOf = nav && Array.isArray(nav.partOf) && nav.partOf.length ? nav.partOf : null;
    if (!partOf && raw && Array.isArray(raw.reversePartOf)) partOf = raw.reversePartOf;
    var j;
    if (partOf) {
      for (j = 0; j < partOf.length && j < CLAIM_REF_CAP; j++) {
        row('part-of', j === 0 ? 'part of' : '', partOf[j]);
      }
    }

    // (3) related — outbound coupling targets + claim CIDs (nav-context).
    if (nav && Array.isArray(nav.related)) {
      for (j = 0; j < nav.related.length && j < CLAIM_REF_CAP; j++) {
        row('related', j === 0 ? 'related' : '', nav.related[j]);
      }
    }

    return count;
  }

  function applyClaims(omni, nav, raw) {
    try {
      if (nav) {
        fillNavSlot(omni, 'back', nav.prev);
        fillNavSlot(omni, 'forward', nav.next);
      }
      var count = renderClaimsCard(omni, nav, raw);
      omni.setAttribute('data-omni-claims-count', String(count));
      if (!count) {
        // Nothing recorded (or neither projection answered) — stay quiet: the
        // group keeps its `hidden` attribute, no empty flyout is offered.
        omni.setAttribute('data-omni-claims-loaded', 'unmatched');
        return;
      }
      var btn = omni.querySelector('[data-omni-action="claims-toggle"]');
      if (btn) btn.removeAttribute('hidden');
      omni.setAttribute('data-omni-claims-loaded', 'applied');
    } catch (e) {
      /* never let a projection-shape surprise break the page — and never
       * strand the marker on "loading". */
      if (omni.getAttribute('data-omni-claims-loaded') === 'loading') {
        omni.setAttribute('data-omni-claims-loaded', 'unmatched');
      }
    }
  }

  function maybeLoadClaims(omni) {
    if (!omni || omni.getAttribute('data-omni-claims-loaded')) return;
    var slug = omni.getAttribute('data-omni-slug');
    if (!slug || typeof window.fetch !== 'function') return;
    omni.setAttribute('data-omni-claims-loaded', 'loading');

    var base = '/api/v1/epr/' + encodeURIComponent(slug);
    var opts = { headers: { accept: 'application/json' }, credentials: 'same-origin' };
    // Each leg swallows its own failure (404 on an un-seeded atom is the
    // COMMON case today) and resolves to null — one absent projection never
    // denies the other.
    function get(url) {
      return window
        .fetch(url, opts)
        .then(function (resp) {
          if (!resp || !resp.ok) return null;
          return resp.json().catch(function () {
            return null;
          });
        })
        .catch(function () {
          return null;
        });
    }

    Promise.all([get(base + '/nav-context'), get(base + '/raw')])
      .then(function (both) {
        if (omni.getAttribute('data-omni-slug') !== slug) return; // moved on
        applyClaims(omni, both[0], both[1]);
      })
      .catch(function () {
        omni.setAttribute('data-omni-claims-loaded', 'unmatched');
      });
  }

  // One rule for both cards: a button opens its own card (the element after it),
  // pressing it again closes it, and opening one closes the other.
  function toggleCard(omni, actionEl) {
    var card = actionEl.nextElementSibling;
    if (!omni || !card || !card.firstChild) return; // nothing loaded — no empty flyout
    closeCards(omni, actionEl);
    var open = card.hasAttribute('hidden');
    if (open) card.removeAttribute('hidden');
    else card.setAttribute('hidden', '');
    actionEl.setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  // ── Event delegation ────────────────────────────────────────────────────────
  function onClick(evt) {
    var target = evt.target;
    if (!target || typeof target.closest !== 'function') return;
    var omni = document.getElementById(OMNI_ID);
    var actionEl = target.closest('[data-omni-action]');
    var link = target.closest('a');
    if (followLocation(omni)) {
      // What was pressed named the last page. A button acts on this one instead.
      if (link) evt.preventDefault();
      if (link || !actionEl) return;
      actionEl = omni.querySelector('.' + actionEl.classList[0]);
    }
    // A link to a place on this same page: get the bar out of its way.
    if (link && link.hash && link.pathname === window.location.pathname) {
      setExpanded(omni, false, true);
    }
    if (!actionEl) return;
    var action = actionEl.getAttribute('data-omni-action');
    if (action === 'toggle') {
      setExpanded(omni, !isExpanded(omni));
    } else if (action === 'copy') {
      copyAddress(actionEl);
    } else if (action === 'theme-toggle') {
      toggleTheme();
    } else if (action === 'resilience-toggle' || action === 'claims-toggle') {
      toggleCard(omni, actionEl);
    }
  }

  // ── Context acquisition ─────────────────────────────────────────────────────
  // Prefer an inline JSON island injected by the runtime (the doorway path);
  // else fetch the current EPR's content node and read metadata.theme. The
  // landing `/` resolves to LANDING_SLUG.
  function readInlineContext() {
    try {
      var el = document.getElementById(CONTEXT_SCRIPT_ID);
      if (!el || !el.textContent) return null;
      var parsed = JSON.parse(el.textContent);
      return parsed && typeof parsed === 'object' ? parsed : null;
    } catch (e) {
      return null;
    }
  }

  // The record an address names: /epr/<id>, /apps/<slug>/ and any page beneath
  // them (/epr/<id>/raw is still <id>). Null on every other screen.
  function recordFromPath(path) {
    var m = /^\/(?:epr|apps)\/([^/]+)/.exec(path || '');
    try {
      return m ? decodeURIComponent(m[1]) : null;
    } catch (e) {
      return null;
    }
  }

  // Resolve the EPR slug for a path. Root → the landing slug; a record's
  // address → that record; otherwise the last non-empty segment (/resource/<cid> → <cid>,
  // /deliver/<slug> → <slug>).
  function slugFromPath(path) {
    try {
      var segs = (path || '/').split('/').filter(Boolean);
      return recordFromPath(path) || (segs.length ? decodeURIComponent(segs.pop()) : LANDING_SLUG);
    } catch (e) {
      return LANDING_SLUG;
    }
  }

  function herePath() {
    return (window.location && window.location.pathname) || '/';
  }

  // Map a fetched content node (the /db/content/{slug} wire shape) to a context.
  function contextFromContentNode(slug, node) {
    var meta = (node && node.metadata) || {};
    var theme = meta.theme || null;
    var buildMarker = node && (node.blobCid || node.serverBlobCid) ? node.blobCid || node.serverBlobCid : '';
    return {
      slug: slug,
      title: (node && node.title) || '',
      theme: theme,
      buildMarker: buildMarker,
      // The element cannot safely infer env tier / auth client-side; the
      // inline-context path (doorway) supplies those. Sensible defaults here.
      envTier: '',
      showEnv: false,
      authenticated: false,
      accountHref: '/account',
      showThemeToggle: true,
      // No producer supplies nav; the element resolves it on first expand
      // (`fillNavSlot`), so the slots stay empty until the projection answers.
      navBack: null,
      navForward: null
    };
  }

  // Fetch the EPR context. Returns a Promise<context|null>.
  function fetchContext(slug) {
    if (typeof window.fetch !== 'function') return Promise.resolve(null);
    var url = '/db/content/' + encodeURIComponent(slug);
    return window
      .fetch(url, { headers: { accept: 'application/json' }, credentials: 'same-origin' })
      .then(function (resp) {
        if (!resp || !resp.ok) return null;
        return resp.json();
      })
      .then(function (node) {
        if (!node) return null;
        return contextFromContentNode(slug, node);
      })
      .catch(function () {
        return null;
      });
  }

  // ── Mount ───────────────────────────────────────────────────────────────────
  // The app can move without a reload. The bar then names what the address bar
  // names, open or not, and names the first page as it did when it returns there.
  var first = null; // { key, ctx } as mounted
  var mountedKey = null;
  var mountedCtx = null;
  // App screens that name no record have no holders to show. The landing page has.
  function hasHolders() {
    var path = herePath();
    return path === '/' || !!recordFromPath(path);
  }

  function placeKey() {
    var path = herePath();
    return (recordFromPath(path) ? '/' : '') + slugFromPath(path);
  }

  // True when the address had moved and the bar was drawn again.
  function followLocation(omni) {
    publishClearance();
    var key = placeKey();
    if (key === mountedKey) return false;
    mountedKey = key;
    mountedCtx =
      key === first.key
        ? first.ctx
        : Object.assign({}, first.ctx, {
            slug: key.replace(/^\//, ''),
            title: '',
            buildMarker: '',
            navBack: null,
            navForward: null,
            receipt: null
          });
    var held = omni.contains(document.activeElement);
    var at = held ? document.activeElement.classList[0] : null;
    var open = isExpanded(omni);
    address(omni, mountedCtx.slug);
    omni.removeAttribute('data-omni-resilience-loaded');
    omni.removeAttribute('data-omni-claims-loaded');
    omni.innerHTML = buildMarkup(mountedCtx);
    watchBar(omni);
    if (open) showState(omni, true);
    if (held) focusOn((at && omni.querySelector('.' + at)) || firstControl(omni));
    return true;
  }

  // Browsers without the Navigation API get a look shortly after each click.
  function watchLocation(omni) {
    function follow() {
      followLocation(omni);
    }
    window.addEventListener('popstate', follow);
    if (window.navigation && window.navigation.addEventListener) {
      window.navigation.addEventListener('currententrychange', follow);
    } else {
      document.addEventListener('click', function () {
        window.setTimeout(follow, 600);
      });
    }
  }

  // A page whose first stop is a skip link keeps it first: the bar goes right
  // after it. Checked as Tab is pressed, because the app draws that link late
  // and may draw it again. Never moves the bar while focus is in it, unless the
  // caller is about to set focus itself.
  var keeper = null;
  function afterSkipLink(omni, focusFollows) {
    if (!focusFollows && omni.contains(document.activeElement)) return;
    var stop = document.querySelector(
      ':is(a[href], button, input, select, textarea, [tabindex]):not(#elohim-omni *)'
    );
    var skip = stop && /^#./.test(stop.getAttribute('href') || '') && /\bskip\b/i.test(stop.textContent);
    if (!skip || stop.nextSibling === omni) return;
    stop.parentNode.insertBefore(omni, stop.nextSibling);
    if (keeper || typeof window.MutationObserver !== 'function') return;
    // Now inside the app's own markup: if the app redraws that, come back.
    keeper = new window.MutationObserver(function () {
      if (!omni.isConnected) document.body.insertBefore(omni, document.body.firstChild);
    });
    keeper.observe(document.body, { childList: true, subtree: true });
  }

  // The EPR address every lazy projection fetch is keyed on (resilience keeps
  // its own historical attribute; claims + nav read the other).
  function address(omni, slug) {
    omni.setAttribute('data-omni-resilience-slug', slug);
    omni.setAttribute('data-omni-slug', slug);
  }

  function mount(ctx) {
    try {
      if (!ctx || !ctx.slug) return;
      if (document.getElementById(OMNI_ID)) return; // idempotent: already mounted.
      if (!document.body) return;

      applyStyle(ctx.theme || null);

      var container = document.createElement('div');
      container.id = OMNI_ID;
      container.setAttribute('data-omni-state', 'pill');
      address(container, ctx.slug);
      mountedKey = placeKey();
      mountedCtx = ctx;
      first = { key: mountedKey, ctx: ctx };
      container.innerHTML = buildMarkup(ctx);
      // First in the document, so keyboard order matches where it is drawn.
      document.body.insertBefore(container, document.body.firstChild);

      container.addEventListener('click', onClick);
      watchPage(container);
      watchLocation(container);
      publishClearance();
    } catch (e) {
      /* mounting must never throw uncaught. */
    }
  }

  function init() {
    restoreTheme();

    var inline = readInlineContext();
    if (inline) {
      // Inline context may omit slug; fall back to the location-derived slug.
      // Beneath a record's page the doorway sends the last segment ("raw"), so
      // there the address names the record.
      var path = herePath();
      if (!inline.slug || /^\/(epr|apps)\/[^/]+\/+[^/]/.test(path)) inline.slug = slugFromPath(path);
      mount(inline);
      return;
    }

    var slug = slugFromPath(herePath());
    fetchContext(slug).then(function (ctx) {
      if (ctx) mount(ctx);
    });
  }

  // Pure logic, reachable for the node tests.
  window.__elohimOmni = {
    eprPath: eprPath,
    eprUrl: eprUrl,
    slugFromPath: slugFromPath,
    shareAddress: shareAddress,
    themeInForce: themeInForce,
    chipScroll: chipScroll,
    holdingFacts: holdingFacts,
    statusWords: statusWords,
    buildMarkup: buildMarkup,
    buildStyle: buildStyle
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
