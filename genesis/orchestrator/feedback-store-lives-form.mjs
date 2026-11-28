// The file form of the store model's lives
// (genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11/lives.json).
//
// The model's addresses are symbolic: the address of a value is the text `address:` and the
// value itself, so an address of addresses nests text inside text, and a life that holds its
// whole store after every step repeats every record. Written out plainly the file doubled
// with each round of lives. So the file is kept short and the test reads it through `expand`:
//
// - a subtree that occurs more than once is stored once in `defs` and referred to as
//   {"$": id} (a cite is named by its file and line, anything else `d<n>`); a life's steps,
//   each step's act and an appended entry are never referred to, so a life reads in place;
// - an address is stored as what it is the address of ({"@address": value}, and
//   {"@compacted": tuple}, {"@retired": tuple} for the two item forms), and `expand` builds
//   the string.
//
// Nothing is derived from the model: every expected value is stated in the file, once.
// `write(expand(file))` is the file, byte for byte; the test requires that, so there is one
// short form and a hand edit that leaves it is caught.
//
// The short file is not meant to be read by eye. Two commands, run from the repository root:
//   node genesis/orchestrator/feedback-store-lives-form.mjs show <life name>
//     prints that life written out in full, as the test reads it (no name: lists the lives);
//   node genesis/orchestrator/feedback-store-lives-form.mjs write
//     rewrites the file in its short form, after a life was added or changed by hand (written
//     plainly or with references). It is a separate act and never part of a test run, so no
//     setting can turn the test that checks the form into one that repairs it.
//
// One thing a hand-written life must not do: an object whose only key is `@address`,
// `@compacted`, `@retired` or `$` is read as this form's own marker, never as data.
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
export function compress(lives) {
  const tree = encode(lives), count = new Map(), text = new WeakMap();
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
    plain.add(step); plain.add(step.act);
    if (step.act.entry) plain.add(step.act.entry);
  }
  let n = 0;
  const name = v => {
    let base = null;
    if (!Array.isArray(v) && typeof v.path === 'string' && Number.isInteger(v.line) && typeof v.quote === 'string')
      base = `${v.path.split('/').pop()}:${v.line}`;
    if (!base) return `d${++n}`;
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
  return { form: 'Each repeated subtree is stored once in `defs` and referred to as {"$": id}; an address is stored as what it is the address of, and the loader builds the string.', defs, lives: livesOut };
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
  return decode(file.lives.map(resolve));
}
export const write = lives => JSON.stringify(compress(lives), null, 1) + '\n';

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
    console.log(JSON.stringify(life, null, 2));
  } else if (command === 'show') {
    for (const l of lives) console.log(`${l.name}  (${l.steps.length} steps)  ${l.about}`);
  } else {
    console.error('usage: node genesis/orchestrator/feedback-store-lives-form.mjs show [<life name>] | write');
    process.exit(2);
  }
}
