// Pins the live element's pure logic by loading it in a bare vm sandbox (no DOM)
// and calling the hook it exposes. frame-attributes.test.mjs imports this file,
// so the crate's cargo test runs both.
import test from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const src = readFileSync(fileURLToPath(new URL('../src/omni-element.js', import.meta.url)), 'utf8');
// No fetch, no context island: mounting must be a silent no-op.
const window = { location: { pathname: '/epr/component-gallery/raw', origin: 'https://alpha.example' } };
const document = { readyState: 'complete', getElementById: () => null };
vm.runInNewContext(src, { window, document });
const o = window.__elohimOmni;

test('an /epr/ address names its record, on its page and beneath it', () => {
  assert.equal(o.slugFromPath('/epr/component-gallery'), 'component-gallery');
  assert.equal(o.slugFromPath('/epr/component-gallery/'), 'component-gallery');
  assert.equal(o.slugFromPath('/epr/component-gallery/raw'), 'component-gallery');
  assert.equal(o.slugFromPath('/epr/a%20b/raw'), 'a b');
  assert.equal(o.slugFromPath('/apps/component-gallery/index.html'), 'component-gallery');
  assert.equal(o.slugFromPath('/resource/bafy123'), 'bafy123');
  assert.equal(o.slugFromPath('/'), 'elohim-host-landing');
  assert.equal(o.slugFromPath(''), 'elohim-host-landing');
  assert.equal(o.slugFromPath('/epr/%E0%A4%A'), 'elohim-host-landing');
});

test('the record page and its full address; nothing when there is no usable slug', () => {
  assert.equal(o.eprPath('a/b?c'), '/epr/a%2Fb%3Fc');
  assert.equal(o.eprUrl('https://alpha.example', 'x'), 'https://alpha.example/epr/x');
  assert.equal(o.eprUrl('null', 'x'), '/epr/x');
  for (const bad of ['', null, undefined, '\ud800']) assert.equal(o.eprPath(bad), null);
});

// Run `fn` as if the address bar held `pathname`.
const at = (pathname, fn) => {
  const was = window.location;
  window.location = { pathname, origin: 'https://alpha.example', href: `https://alpha.example${pathname}?q=1` };
  try {
    return fn();
  } finally {
    window.location = was;
  }
};

test('a record is linked and copied by its own address, on its page and in its app', () => {
  for (const p of ['/epr/x', '/epr/x/raw', '/apps/x/', '/apps/x/index.html']) {
    assert.match(at(p, () => o.buildMarkup({ slug: 'x' })), /data-omni-epr href="\/epr\/x"/, p);
    assert.equal(at(p, () => o.shareAddress('x')), 'https://alpha.example/epr/x', p);
  }
});

test('a screen that is not a record offers no record, and copies its own address', () => {
  for (const p of ['/', '/shefa', '/lamad/map', '/epr', '/epr/', '/apps/', '/eprx/y']) {
    const html = at(p, () => o.buildMarkup({ slug: 'shefa' }));
    assert.ok(!html.includes('/epr/') && html.includes('data-omni-action="copy"'), p);
    assert.equal(at(p, () => o.shareAddress('shefa')), `https://alpha.example${p}?q=1`, p);
  }
});

test('the bar links to the record and offers a copy', () => {
  const html = o.buildMarkup({ slug: 'component-gallery', title: 'A "small" <app>' });
  assert.match(html, /<a class="omni-epr" data-omni-epr href="\/epr\/component-gallery"/);
  assert.match(html, /data-omni-action="copy">Copy link</);
  assert.ok(!html.includes('<app>'));
  assert.match(html, /class="omni-chip" data-omni-action="toggle" aria-expanded="false"/);
  assert.ok(html.includes('<svg class="omni-glyph"') && !html.includes('\u2BC2'));
});

test('with no usable slug there is no dead link, and the copy is of the page itself', () => {
  assert.ok(!o.buildMarkup({}).includes('data-omni-epr '));
  assert.equal(at('/epr/x', () => o.shareAddress('')), 'https://alpha.example/epr/x?q=1');
});

test('marks many fonts lack are drawn, not typed', () => {
  const html = o.buildMarkup({
    slug: 'x', navBack: { href: '/a', label: '<b>' }, navForward: { href: '/c' }
  });
  assert.ok(!/[\u25C8\u2190\u2192]/.test(html));
  assert.match(html, /data-omni-claims-glyph title="Backing claims"><svg/);
  assert.match(html, /omni-nav-back" title="&lt;b&gt;" aria-label="&lt;b&gt;"><svg.*<\/svg>&lt;b&gt;<\/a>/);
  assert.match(html, /omni-nav-forward" title="Next" aria-label="Next">Next<svg/);
  assert.ok(!o.buildMarkup({ navBack: { href: 'javascript:x', label: 'y' } }).includes('omni-nav-back'));
});

test('a long build marker is shortened, and kept whole in its title', () => {
  const cid = 'bafkr4ib3lgba5lhy6x62obk6timp2fqi7t2x6nvrwmf4hw4sya4wfi6dvu';
  assert.ok(o.buildMarkup({ buildMarker: cid }).includes(`title="${cid}">via bafkr4...fi6dvu</span>`));
});

test('every colour the bar uses is written by its own style', () => {
  const css = o.buildStyle(null);
  for (const [, name] of css.matchAll(/var\((--omni-[a-z-]+)\)/g)) assert.ok(css.includes(`  ${name}: `), name);
});

test('hidden wins over the bar’s own display rules', () => {
  assert.ok(o.buildStyle(null).includes('#elohim-omni [hidden] { display: none !important; }'));
});

test('a dark device darkens the bar unless a theme was chosen', () => {
  assert.ok(o.buildStyle(null).includes(":root:not([data-theme='light']):not([data-theme='dark'])"));
  assert.equal(o.themeInForce('device', true), 'dark');
  assert.equal(o.themeInForce(undefined, true), 'dark');
  assert.equal(o.themeInForce('device', false), 'light');
  assert.equal(o.themeInForce('light', true), 'light');
  assert.equal(o.themeInForce('dark', false), 'dark');
  // A record that fixes its own theme is what is on screen until the person chooses.
  assert.equal(o.themeInForce('device', false, 'dark'), 'dark');
  assert.equal(o.themeInForce(undefined, true, 'light'), 'light');
  assert.equal(o.themeInForce('light', false, 'dark'), 'light');
  assert.equal(o.themeInForce(undefined, true, 'auto'), 'dark');
});

test('the chip leaves on the way down, returns on the way up and at the top', () => {
  let s = { y: 0, away: false };
  const go = y => (s = o.chipScroll(s, y)).away;
  assert.equal(go(5), false);
  assert.equal(go(200), true);
  assert.equal(go(197), true, 'jitter changes nothing');
  assert.equal(go(193), false, 'small steps up add up');
  assert.equal(go(260), true);
  assert.equal(go(0), false);
  assert.equal(go(-40), false, 'overscroll');
});

test('holding facts are words, never a raw ratio', () => {
  const live = {
    distributionState: 'measured', stewardingCollectives: 2, diversityScore: 0.2857143,
    protectionStatus: 'partial', coverageShortfall: 1
  };
  const felt = o.holdingFacts(live, { headline: 'x' }).join(' · ');
  assert.equal(felt, '1 more needed · Not yet spread as widely as asked');
  const bare = o.holdingFacts(live, null).join(' · ');
  assert.equal(bare, 'Held by 2 households or groups · 1 more needed · Not yet spread as widely as asked');
  assert.ok(!/\d\.\d/.test(felt + bare));
  assert.equal(o.holdingFacts({ ...live, diversityScore: 1, coverageShortfall: 0 }, {}).join(), 'Spread as widely as asked');
});

test('an unmeasured record gives no counts, and an unknown state says nothing', () => {
  const data = { distributionState: 'unmeasured', stewardingCollectives: 0, diversityScore: 0 };
  assert.equal(o.holdingFacts(data, null).join(), 'Not measured yet');
  assert.equal(o.holdingFacts(data, {}).length, 0);
  assert.equal(o.statusWords('banana'), null);
  assert.equal(o.statusWords(null), null);
});
