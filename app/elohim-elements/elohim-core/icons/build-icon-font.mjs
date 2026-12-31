#!/usr/bin/env node
// Rebuild elohim-icons.woff2 from ICON_GLYPHS (src/icons/icon-names.ts).
//
// Run by hand after changing the list, on a machine with a network; the result is committed.
// Nothing in a build or a page calls this. Google's font service cuts the subset, and the
// result is read back so that a name it did not know is an error here and not a blank icon.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { declaredNames, ligatureNames } from '../../../scripts/lint-icons.mjs';

const FONT = fileURLToPath(new URL('elohim-icons.woff2', import.meta.url));
// Without a current browser's agent string the service answers with ttf.
const headers = { 'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/120' };

async function get(url) {
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`${res.status} from ${url}`);
  return res;
}

const names = [...new Set(declaredNames().glyphs)].sort();
const css = await get(
  'https://fonts.googleapis.com/css2?family=Material+Symbols+Rounded:opsz,wght,FILL,GRAD@24,400,0,0' +
    `&icon_names=${names.join(',')}`
).then(res => res.text());
const url = /url\((https:[^)]+)\) format\('woff2'\)/.exec(css)?.[1];
if (!url) throw new Error('the font service returned no woff2 URL');
const font = Buffer.from(await get(url).then(res => res.arrayBuffer()));
writeFileSync(FONT, font);

const drawn = ligatureNames(FONT);
const missing = names.filter(name => !drawn.has(name));
if (missing.length > 0) throw new Error(`not in Material Symbols Rounded: ${missing.join(', ')}`);
console.log(`elohim-icons.woff2: ${names.length} icons, ${(font.length / 1024).toFixed(1)} KB`);
