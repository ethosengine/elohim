// Reviewable file form of the store model's lives; no expected value comes from the model.
// `holds` is a change from the previous step, initially EMPTY below (the eleven keys of
// every recorded read). Omitted keys stay unchanged; {"@append": [...]} adds an array tail;
// {"@unchanged": true} means nothing changed. Other values replace the whole key.
// These reserved markers cannot be store keys: only EMPTY's keys are accepted in a change.
// {"$": name} refers to a repeated subtree in defs and is written on one line; names describe
// content, with #2, #3
// on collisions in first-appearance order. Steps, acts, appended entries and holds changes
// stay inline. Single-use definitions return inline. Cite line numbers are never stored.
// {"@address": value}, {"@compacted": tuple}, {"@retired": tuple} encode symbolic addresses.
// Objects consisting solely of a reserved marker are form syntax, never literal data.
// `write(expand(file))` is byte-for-byte canonical; the test checks, never repairs it.
// Commands from the repository root:
//   node genesis/orchestrator/feedback-store-lives-form.mjs show [<life>]
//     fully expands a life and adds current quote lines (or "quote not found"); lists without a name.
//   node genesis/orchestrator/feedback-store-lives-form.mjs write
//     explicitly rewrites lives.json in this form.
export const canonical = value => JSON.stringify(value, (_, v) => v && typeof v === 'object' && !Array.isArray(v)
  ? Object.fromEntries(Object.keys(v).sort().map(k => [k, v[k]])) : v);
const KINDS = [['compacted:address:', '@compacted'], ['retired:address:', '@retired'], ['address:', '@address']];
const MIN = 80; // a shorter subtree is cheaper written out than referred to
function encode(v) {
  if (typeof v === 'string') {
    for (const [prefix, tag] of KINDS) if (v.startsWith(prefix)) {
      let payload;
      try { payload = JSON.parse(v.slice(prefix.length)); } catch { return v; }
      if (prefix + canonical(payload) !== v) return v; // not the model's own form: keep the string
      return { [tag]: encode(payload) };
    }
    return v;
  }
  if (Array.isArray(v)) return v.map(encode);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, encode(x)]));
  return v;
}
function decode(v) {
  if (Array.isArray(v)) return v.map(decode);
  if (v && typeof v === 'object') {
    const keys = Object.keys(v);
    if (keys.length === 1) for (const [prefix, tag] of KINDS) if (keys[0] === tag) return prefix + canonical(decode(v[tag]));
    return Object.fromEntries(keys.map(k => [k, decode(v[k])]));
  }
  return v;
}
// Fixed, literal baseline, inferred from the recorded reads, independent of the model.
const EMPTY = { records: [], links: [], receipts: [], spool: {}, clock: 0,
  aggregates: [], interpretations: [], releaseLinks: [], notes: [], addresses: [], count: 0 };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const marker = (v, key) => v && typeof v === 'object' && Object.keys(v).length === 1 && key in v;
const withoutLines = v => Array.isArray(v) ? v.map(withoutLines)
  : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v)
    .filter(([k]) => !(k === 'line' && typeof v.path === 'string' && typeof v.quote === 'string'))
    .map(([k, x]) => [k, withoutLines(x)])) : v;
function changes(lives) {
  return withoutLines(lives).map(life => {
    let previous = EMPTY;
    return { ...life, steps: life.steps.map((step, i) => {
      if (!same(Object.keys(step.holds), Object.keys(EMPTY)))
        throw new Error(`${life.name} step ${i + 1}: holds cannot be expressed against EMPTY: expected ${Object.keys(EMPTY)}`);
      const delta = {};
      for (const [k, value] of Object.entries(step.holds)) {
        const old = previous[k];
        if (same(old, value)) continue;
        delta[k] = Array.isArray(old) && Array.isArray(value) && value.length > old.length && same(old, value.slice(0, old.length))
          ? { '@append': value.slice(old.length) } : value;
      }
      previous = step.holds;
      // Preserve the two existing authoring layouts, independent of input key order.
      const order = 'oracle' in step
        ? ['act', 'holds', 'by', 'cite', 'oracle', 'result', 'error', 'decidedBy']
        : ['act', 'by', 'cite', 'error', 'holds', 'result', 'decidedBy'];
      return Object.fromEntries([...order.filter(k => k in step), ...Object.keys(step).filter(k => !order.includes(k))]
        .map(k => [k, k === 'holds' ? Object.keys(delta).length ? delta : { '@unchanged': true } : step[k]]));
    }) };
  });
}
function readings(lives) {
  return lives.map(life => {
    let previous = structuredClone(EMPTY);
    return { ...life, steps: life.steps.map((step, i) => {
      const delta = step.holds;
      if (!delta || typeof delta !== 'object' || Array.isArray(delta))
        throw new Error(`${life.name} step ${i + 1}: holds must be a change against EMPTY`);
      const next = structuredClone(previous);
      if (marker(delta, '@unchanged')) {
        if (delta['@unchanged'] !== true) throw new Error(`${life.name}: @unchanged must be true`);
      } else for (const [k, value] of Object.entries(delta)) {
        if (!Object.hasOwn(EMPTY, k)) throw new Error(`${life.name} step ${i + 1}: ${k} cannot be expressed against EMPTY`);
        if (marker(value, '@append')) {
          if (!Array.isArray(next[k]) || !Array.isArray(value['@append'])) throw new Error(`${life.name}: @append requires arrays at ${k}`);
          next[k].push(...structuredClone(value['@append']));
        } else next[k] = structuredClone(value);
      }
      previous = next;
      return { ...step, holds: next };
    }) };
  });
}
const words = s => s.trim().split(/\s+/).slice(0, 5).join(' ');
function kindName(v) {
  if (Array.isArray(v)) return v[1]?.kind === 'occurrence' ? kindName(v[1])
    : `list:${v[0] && typeof v[0] === 'object' ? kindName(v[0]) : 'values'}`;
  if (typeof v.path === 'string' && typeof v.quote === 'string') return `cite:${v.path.split('/').pop()}:${words(v.quote)}`;
  if (v['@address']) return `address:${kindName(v['@address'])}`;
  if (v['@compacted']) return 'batch';
  if (v['@retired']) return 'retired';
  if (v.record) return `entry:${kindName(v.record)}`;
  if (v.kind === 'occurrence') return `occ:${v.outcome}/${v.participant}/${v.source.run}`;
  if (v.source?.run === 'compacted') return `aggregate:${v.outcome}/${v.participant}/${v.count}`;
  if (v.kind?.includes('link')) return `${v.kind}:${kindName(v.occurrence ?? v.from ?? {})}/${v.evidence ?? v.to ?? v.relation ?? 'target'}`;
  if (v.producer && v.run) return `source:${v.producer}/${v.run}`;
  return v.kind ?? (v['@append'] ? 'tail' : v.emitter ? 'detail' : 'object');
}
export function compress(lives) {
  const tree = encode(changes(lives)), count = new Map(), text = new WeakMap();
  const walk = v => { // every subtree's own text, counted
    if (!v || typeof v !== 'object') return JSON.stringify(v);
    const t = Array.isArray(v) ? `[${v.map(walk).join(',')}]`
      : `{${Object.entries(v).map(([k, x]) => `${JSON.stringify(k)}:${walk(x)}`).join(',')}}`;
    text.set(v, t); count.set(t, (count.get(t) ?? 0) + 1);
    return t;
  };
  walk(tree);
  const ids = new Map(), defs = {}, uses = new Map(), taken = new Set(), plain = new WeakSet();
  // A life's steps, each step's act and an appended entry are always written in place, so a
  // life reads top to bottom; what they contain may be shared.
  for (const life of tree) for (const step of life.steps) {
    plain.add(step); plain.add(step.act); plain.add(step.holds);
    if (step.cite && typeof step.cite === 'object') plain.add(step.cite);
    for (const v of Object.values(step.holds)) if (v && typeof v === 'object') {
      plain.add(v);
      if (v['@append']) plain.add(v['@append']);
    }
    if (step.act.entry) plain.add(step.act.entry);
  }
  const name = v => {
    const base = kindName(v);
    let id = base, k = 1;
    while (taken.has(id)) id = `${base}#${++k}`;
    return id;
  };
  const emit = (v, top = false) => {
    if (!v || typeof v !== 'object') return v;
    const t = text.get(v);
    if (!top && !plain.has(v) && t.length >= MIN && count.get(t) > 1) {
      if (!ids.has(t)) { const id = name(v); taken.add(id); ids.set(t, id); defs[id] = null; defs[id] = body(v); }
      uses.set(ids.get(t), (uses.get(ids.get(t)) ?? 0) + 1);
      return { $: ids.get(t) };
    }
    return body(v);
  };
  const body = v => Array.isArray(v) ? v.map(x => emit(x)) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, emit(x)]));
  const out = tree.map(life => body(life));
  // A definition referred to once (its parent was itself stored once) goes back inline.
  const inline = v => {
    if (!v || typeof v !== 'object') return v;
    if (!Array.isArray(v) && Object.keys(v).length === 1 && typeof v.$ === 'string' && uses.get(v.$) === 1) {
      const d = inline(defs[v.$]); delete defs[v.$]; return d;
    }
    return Array.isArray(v) ? v.map(inline) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, inline(x)]));
  };
  const livesOut = out.map(inline);
  for (const id of Object.keys(defs)) if (id in defs) defs[id] = inline(defs[id]);
  return { form: 'holds: omitted keys stay; @append adds a tail; @unchanged means nothing changed. $ names a repeated value; @address, @compacted and @retired encode addresses.', defs, lives: livesOut };
}
export function expand(file) {
  const done = new Map(), open = [];
  const resolve = v => {
    if (Array.isArray(v)) return v.map(resolve);
    if (v && typeof v === 'object') {
      if (Object.keys(v).length === 1 && typeof v.$ === 'string') {
        if (!done.has(v.$)) {
          if (!(v.$ in file.defs)) throw new Error(`lives.json: no definition ${v.$}`);
          if (open.includes(v.$)) throw new Error(`lives.json: definition ${v.$} refers to itself through ${open.slice(open.indexOf(v.$)).join(' -> ')}`);
          open.push(v.$);
          done.set(v.$, resolve(file.defs[v.$]));
          open.pop();
        }
        return structuredClone(done.get(v.$));
      }
      return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, resolve(x)]));
    }
    return v;
  };
  return readings(withoutLines(decode(file.lives.map(resolve))));
}
// A reference is written on one line, so a list of them reads as a list of names.
export const write = lives => JSON.stringify(compress(lives), null, 1)
  .replace(/\{\n\s*("\$": "(?:[^"\\]|\\.)*")\n\s*\}/g, '{$1}') + '\n';

// The two commands. Nothing above this line reads a file or imports anything.
if (process.argv[1] && import.meta.url === (await import('node:url')).pathToFileURL(process.argv[1]).href) {
  const { readFileSync, writeFileSync } = await import('node:fs');
  const path = new URL('../docs/superpowers/sprints/2026-11-27-feedback-contract/fc11/lives.json', import.meta.url);
  const lives = expand(JSON.parse(readFileSync(path, 'utf8')));
  const [command, name] = process.argv.slice(2);
  if (command === 'write') {
    writeFileSync(path, write(lives));
    console.log(`wrote ${lives.length} lives in the short form`);
  } else if (command === 'show' && name) {
    const life = lives.find(l => l.name === name);
    if (!life) { console.error(`no life named ${name}`); process.exit(1); }
    const currentLines = v => {
      if (Array.isArray(v)) return v.map(currentLines);
      if (!v || typeof v !== 'object') return v;
      const out = Object.fromEntries(Object.entries(v).map(([k, x]) => [k, currentLines(x)]));
      if (typeof v.path === 'string' && typeof v.quote === 'string') {
        const source = readFileSync(new URL('../../' + v.path, import.meta.url), 'utf8'), lines = [];
        if (v.quote) for (let at = source.indexOf(v.quote); at >= 0; at = source.indexOf(v.quote, at + 1))
          lines.push(source.slice(0, at).split('\n').length);
        out.line = lines.length === 1 ? lines[0] : lines.length ? lines : 'quote not found';
      }
      return out;
    };
    console.log(JSON.stringify(currentLines(life), null, 2));
  } else if (command === 'show') {
    for (const l of lives) console.log(`${l.name}  (${l.steps.length} steps)  ${l.about}`);
  } else {
    console.error('usage: node genesis/orchestrator/feedback-store-lives-form.mjs show [<life name>] | write');
    process.exit(2);
  }
}
