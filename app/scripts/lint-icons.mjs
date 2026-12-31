#!/usr/bin/env node
// Icon contract gate (design spec section 8; ruling R3 of the 2026-12-31 frontend sweep).
//
// The icon face is a subset font: a name it does not carry draws nothing, and before
// <elohim-icon> it drew the name itself ("cloud_sync" was on /lamad/me for months). So:
//   1. every glyph ICON_GLYPHS lists is really in the shipped woff2 (read from its GSUB
//      ligature table, not from a list beside it), and every concept maps to a listed glyph;
//   2. every icon name a template or an icon map in <srcDir> uses is one of them;
//   3. a button or link that holds only an icon has a name;
//   4. no emoji, no symbol character (however it is spelled: "⋮", "&#x22EE;", "\u22EE"), and no
//      bare icon word stands in for an icon. A host without that character draws a blank.
//
// Usage: lint-icons.mjs <srcDir> [...more]
// Runs in the `lint` script of each bundle; elohim-app's also covers elohim-elements.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliDecompressSync } from "node:zlib";

const CORE = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "../elohim-elements/elohim-core",
);
const FONT = join(CORE, "icons/elohim-icons.woff2");
const NAMES = join(CORE, "src/icons/icon-names.ts");

// woff2 table directory order for tags stored as a 6-bit index (W3C WOFF2, section 4.1).
const WOFF2_TAGS =
  "cmap head hhea hmtx maxp name OS/2 post cvt fpgm glyf loca prep CFF VORG EBDT EBLC gasp hdmx kern LTSH PCLT VDMX vhea vmtx BASE GDEF GPOS GSUB EBSC JSTF MATH CBDT CBLC COLR CPAL SVG sbix acnt avar bdat bloc bsln cvar fdsc feat fmtx fvar gvar hsty just lcar mort morx opbd prop trak Zapf Silf Glat Gloc Feat Sill".split(
    " ",
  );

/** The untransformed cmap and GSUB tables of a woff2 file. */
function woff2Tables(file, wanted) {
  const buf = readFileSync(file);
  if (buf.toString("latin1", 0, 4) !== "wOF2")
    throw new Error(`${file} is not a woff2 file`);
  const numTables = buf.readUInt16BE(12);
  const compressedSize = buf.readUInt32BE(20);
  let at = 48;
  const base128 = () => {
    let value = 0;
    for (let i = 0; i < 5; i += 1) {
      const byte = buf[at++];
      value = value * 128 + (byte & 0x7f);
      if (!(byte & 0x80)) return value;
    }
    throw new Error("bad UIntBase128");
  };
  const dir = [];
  for (let i = 0; i < numTables; i += 1) {
    const flags = buf[at++];
    let tag = WOFF2_TAGS[flags & 0x3f];
    if ((flags & 0x3f) === 0x3f) {
      tag = buf.toString("latin1", at, at + 4).trim();
      at += 4;
    }
    const version = flags >> 6;
    const original = base128();
    // glyf and loca are transformed at version 0; every other table only at a non-zero one.
    const transformed =
      tag === "glyf" || tag === "loca" ? version !== 3 : version !== 0;
    dir.push({ tag, length: transformed ? base128() : original });
  }
  const body = brotliDecompressSync(buf.subarray(at, at + compressedSize));
  const out = {};
  let offset = 0;
  for (const { tag, length } of dir) {
    if (wanted.includes(tag)) out[tag] = body.subarray(offset, offset + length);
    offset += length;
  }
  return out;
}

/** glyph id -> character, for the ASCII range ligature names are written in. */
function asciiGlyphs(cmap) {
  const byGlyph = new Map();
  for (let i = 0; i < cmap.readUInt16BE(2); i += 1) {
    const t = cmap.readUInt32BE(4 + i * 8 + 4);
    const format = cmap.readUInt16BE(t);
    if (format === 4) {
      const segX2 = cmap.readUInt16BE(t + 6);
      for (let s = 0; s < segX2; s += 2) {
        const end = cmap.readUInt16BE(t + 14 + s);
        const start = cmap.readUInt16BE(t + 16 + segX2 + s);
        const delta = cmap.readUInt16BE(t + 16 + 2 * segX2 + s);
        const rangeAt = t + 16 + 3 * segX2 + s;
        const range = cmap.readUInt16BE(rangeAt);
        for (let c = start; c <= Math.min(end, 0x7e); c += 1) {
          const raw =
            range === 0
              ? c
              : cmap.readUInt16BE(rangeAt + range + 2 * (c - start));
          const gid = range !== 0 && raw === 0 ? 0 : (raw + delta) & 0xffff;
          if (gid) byGlyph.set(gid, String.fromCharCode(c));
        }
      }
    } else if (format === 12) {
      for (let g = 0; g < cmap.readUInt32BE(t + 12); g += 1) {
        const [start, end, gid] = [0, 4, 8].map((o) =>
          cmap.readUInt32BE(t + 16 + g * 12 + o),
        );
        for (let c = start; c <= Math.min(end, 0x7e); c += 1) {
          byGlyph.set(gid + c - start, String.fromCharCode(c));
        }
      }
    }
  }
  return byGlyph;
}

/** Every ligature the font draws, as the word a page would type to get it. */
export function ligatureNames(file = FONT) {
  const { cmap, GSUB } = woff2Tables(file, ["cmap", "GSUB"]);
  const chars = asciiGlyphs(cmap);
  const names = new Set();
  const u16 = (o) => GSUB.readUInt16BE(o);
  const coverage = (o) => {
    if (u16(o) === 1)
      return Array.from({ length: u16(o + 2) }, (_, i) => u16(o + 4 + i * 2));
    const glyphs = [];
    for (let r = 0; r < u16(o + 2); r += 1) {
      const at = o + 4 + r * 6;
      for (let g = u16(at); g <= u16(at + 2); g += 1) glyphs.push(g);
    }
    return glyphs;
  };
  const ligatureSubst = (o) => {
    const first = coverage(o + u16(o + 2));
    for (let s = 0; s < u16(o + 4); s += 1) {
      const set = o + u16(o + 6 + s * 2);
      for (let l = 0; l < u16(set); l += 1) {
        const lig = set + u16(set + 2 + l * 2);
        const rest = Array.from({ length: u16(lig + 2) - 1 }, (_, i) =>
          u16(lig + 4 + i * 2),
        );
        names.add([first[s], ...rest].map((g) => chars.get(g) ?? "?").join(""));
      }
    }
  };
  const lookups = u16(8);
  for (let i = 0; i < u16(lookups); i += 1) {
    const lookup = lookups + u16(lookups + 2 + i * 2);
    for (let s = 0; s < u16(lookup + 4); s += 1) {
      const sub = lookup + u16(lookup + 6 + s * 2);
      if (u16(lookup) === 4) ligatureSubst(sub);
      else if (u16(lookup) === 7 && u16(sub + 2) === 4)
        ligatureSubst(sub + GSUB.readUInt32BE(sub + 4));
    }
  }
  return names;
}

/** The glyph list and the concept map, as icon-names.ts declares them. */
export function declaredNames(file = NAMES) {
  const src = readFileSync(file, "utf8");
  const block = (name, close) => {
    const start = src.indexOf(`export const ${name}`);
    if (start < 0) throw new Error(`${file}: no ${name}`);
    return src.slice(src.indexOf("=", start), src.indexOf(close, start));
  };
  const glyphs = [
    ...block("ICON_GLYPHS", "] as const").matchAll(/'([a-z0-9_]+)'/g),
  ].map((m) => m[1]);
  const concepts = [
    ...block("ICON_CONCEPTS", "} as const").matchAll(
      /^\s*'?([a-z][a-z-]*)'?:\s*'([a-z0-9_]+)'/gm,
    ),
  ].map((m) => [m[1], m[2]]);
  return { glyphs, concepts };
}

const NAME = /^[a-z][a-z0-9_-]*$/;
const literals = (expr) =>
  // Values only: the arms of a ternary, a fallback or a plain literal, never a compared operand.
  [...expr.matchAll(/(^|\?\??|:|\|\|)\s*\(?\s*'([^']+)'/g)].map((m) => m[2]);

/** Icon names used in one source file: `[line, name, legacy]`; the legacy class draws no concepts. */
export function usedNames(text) {
  const found = [];
  const add = (index, name, legacy = false) => {
    if (NAME.test(name))
      found.push([text.slice(0, index).split("\n").length, name, legacy]);
  };
  for (const m of text.matchAll(
    /<elohim-icon\b((?:[^>"']|"[^"]*"|'[^']*')*)>/g,
  )) {
    const fixed = /\sname="([^"$]*)"/.exec(m[1]);
    if (fixed) add(m.index, fixed[1]);
    const bound = /\[(?:attr\.)?name\]="([^"]*)"/.exec(m[1]);
    if (bound) for (const name of literals(bound[1])) add(m.index, name);
  }
  // Legacy form, kept working: <span class="material-icons">ligature</span>
  for (const m of text.matchAll(/<\w+[^>]*\bmaterial-icons\b[^>]*>([^<]*)</g)) {
    const body = m[1].trim();
    if (body.startsWith("{{")) {
      for (const name of literals(body.slice(2).trim()))
        add(m.index, name, true);
    } else if (body) add(m.index, body, true);
  }
  // Icon maps in TypeScript: `icon: 'dns'` beside a label, and what a `getSomethingIcon()` answers.
  for (const m of text.matchAll(/\bicon:\s*'([^']+)'/g)) add(m.index, m[1]);
  for (const m of text.matchAll(
    /^( *)(?:export )?(?:function |private |protected )?\w*[iI]con\([^)]*\)[^\n{]*\{\n/gm,
  )) {
    const end = text.indexOf(`\n${m[1]}}`, m.index + m[0].length);
    const body = text.slice(m.index + m[0].length, end);
    // A `??` default counts only on the line that answers: elsewhere it is the looked-up key.
    for (const v of body.matchAll(
      /(?:return(?: [^\n;']*(?:\?\?|\|\|))?|(?<!\?)\?(?!\?)|:)\s*'([^']+)'/g,
    )) {
      add(m.index + m[0].length + v.index, v[1]);
    }
  }
  return found;
}

/** Controls that hold an icon and nothing else, and so have no name: `[line, tag]`. */
export function namelessControls(text) {
  const found = [];
  for (const m of text.matchAll(
    /<(button|a)\b((?:[^>"']|"[^"]*"|'[^']*')*)>((?:(?!<\/\1>)[\s\S])*)<\/\1>/g,
  )) {
    if (!/<elohim-icon|material-icons/.test(m[3])) continue;
    if (
      /aria-label|title\b/.test(m[2]) ||
      /<elohim-icon[^>]*\blabel\b/.test(m[3])
    )
      continue;
    const words = m[3]
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<(\w+)[^>]*material-icons[^>]*>[^<]*<\/\1>/g, "")
      .replace(/<(?:[^>"']|"[^"]*"|'[^']*')*>/g, "")
      .replace(/@(?:if|else|for|switch|case|default)[^{]*\{|\}(?!\})/g, "");
    if (!/[\p{L}{]/u.test(words))
      found.push([text.slice(0, m.index).split("\n").length, m[1]]);
  }
  return found;
}

/** A class that means "icon" around a bare lower-case word: the word itself is what people see. */
export function undrawnWords(text) {
  return [
    ...text.matchAll(
      /<\w+[^>]*class="([^"]*\bicon\b[^"]*|[^"]*-icon\b[^"]*)"[^>]*>\s*([a-z][a-z0-9_]+)\s*</g,
    ),
  ]
    .filter((m) => !m[0].includes("material-icons"))
    .map((m) => [text.slice(0, m.index).split("\n").length, m[2]]);
}

// Pictographs, and the technical, geometric, dingbat and arrow-like symbols used as small icons.
// Not ©, ®, ™ or the plain arrows of running text ("a → b").
const SYMBOL =
  /(?![©®™\u2190-\u21FF])\p{Extended_Pictographic}|[\u22EE\u22EF\u2300-\u23FF\u2460-\u27EF\u2900-\u297F\u2B00-\u2BFF]/u;
/** An arrow or a times sign that is all an element says: a button's icon. */
const LONE_SIGN = /(?:^|>)\s*[×\u2190-\u21FF]\s*(?:<|$)/;
const ENTITIES = {
  times: "×",
  larr: "←",
  uarr: "↑",
  rarr: "→",
  darr: "↓",
  check: "✓",
  cross: "✗",
  star: "☆",
  vellip: "⋮",
};

const character = (whole, code) =>
  code <= 0x10ffff ? String.fromCodePoint(code) : whole;

/** Source text with HTML entities and JavaScript escapes read as the characters they draw. */
function asDrawn(text) {
  return text
    .replace(/&#x([0-9a-f]+);/gi, (m, hex) =>
      character(m, Number.parseInt(hex, 16)),
    )
    .replace(/&#(\d+);/g, (m, dec) => character(m, Number(dec)))
    .replace(/&([a-z]+);/g, (m, name) => ENTITIES[name] ?? m)
    .replace(/\\u\{([0-9a-f]+)\}/gi, (m, hex) =>
      character(m, Number.parseInt(hex, 16)),
    )
    .replace(/(?:\\u[0-9a-f]{4})+/gi, (run) => JSON.parse(`"${run}"`));
}

/** Lines that draw an emoji or a symbol where the interface has an icon. `icon-ok: <reason>` keeps one. */
export function symbolLines(text) {
  const blank = (comment) => comment.replace(/[^\n]/g, " ");
  const lines = text.split("\n");
  return text
    .replace(/<!--[\s\S]*?-->|^\s*\/\*[\s\S]*?\*\//gm, blank)
    .split("\n")
    .flatMap((line, i) => {
      // `[[☃ radio 1]]` is how Perseus marks where a widget goes; nobody sees it.
      const code = asDrawn(
        line.replace(/\/\/ .*$/, "").replaceAll("[[☃", ""),
      ).trim();
      if (lines[i].includes("icon-ok:") || code.startsWith("//")) return [];
      return SYMBOL.test(code) || LONE_SIGN.test(code)
        ? [[i + 1, code.slice(0, 60)]]
        : [];
    });
}

/** `{{ x.icon }}` printed as text: an icon's name, which people then read. */
export function printedNames(text) {
  return [
    ...text.matchAll(
      /<\w+((?:[^>"']|"[^"]*"|'[^']*')*)>\s*\{\{([^}]*[iI]con\b[^}]*)\}\}/g,
    ),
  ]
    .filter((m) => !m[1].includes("material-icons"))
    .map((m) => [text.slice(0, m.index).split("\n").length, m[2].trim()]);
}

function* sources(dir) {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) {
      if (!["generated", "node_modules", "dist"].includes(entry))
        yield* sources(path);
    } else if (/\.(ts|html)$/.test(entry) && !/\.(spec|d)\.ts$/.test(entry))
      yield path;
  }
}

function main(dirs) {
  if (dirs.length === 0) {
    console.error("usage: lint-icons.mjs <srcDir>...");
    return 2;
  }
  const problems = [];
  const inFont = ligatureNames();
  const { glyphs, concepts } = declaredNames();
  for (const name of glyphs) {
    if (!inFont.has(name))
      problems.push(`${NAMES}: '${name}' is listed but not in the font`);
  }
  for (const [concept, glyph] of concepts) {
    if (!glyphs.includes(glyph)) {
      problems.push(
        `${NAMES}: concept '${concept}' maps to '${glyph}', which is not listed`,
      );
    }
  }
  const known = new Set([...glyphs, ...concepts.map(([concept]) => concept)]);
  let uses = 0;
  for (const dir of dirs) {
    for (const file of sources(dir)) {
      const text = readFileSync(file, "utf8");
      for (const [line, name, legacy] of usedNames(text)) {
        uses += 1;
        if (!(legacy ? inFont : known).has(name)) {
          problems.push(
            `${file}:${line}: no icon named '${name}'${legacy && known.has(name) ? " for .material-icons; use <elohim-icon>" : ""}`,
          );
        }
      }
      for (const [line, tag] of namelessControls(text)) {
        problems.push(
          `${file}:${line}: <${tag}> holds only an icon; give it an aria-label`,
        );
      }
      for (const [line, word] of undrawnWords(text)) {
        problems.push(
          `${file}:${line}: '${word}' is shown as a word; draw it with <elohim-icon>`,
        );
      }
      for (const [line, expr] of printedNames(text)) {
        problems.push(
          `${file}:${line}: {{ ${expr} }} prints the icon's name; use [attr.name]`,
        );
      }
      for (const [line, code] of symbolLines(text)) {
        problems.push(`${file}:${line}: symbol as interface icon: ${code}`);
      }
    }
  }
  for (const problem of problems) console.error(problem);
  if (problems.length > 0) {
    console.error(
      `\n${problems.length} icon problem(s). Names come from ${NAMES}; to add one, list it there and run elohim-core/icons/build-icon-font.mjs.`,
    );
    return 1;
  }
  console.log(`icons: ${uses} uses checked against ${inFont.size} drawn names`);
  return 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url))
  process.exit(main(process.argv.slice(2)));
