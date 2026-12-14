#!/usr/bin/env node
// Station push-gate-pays-once/CD-always-run: every pre-push leg either has a key, or a change test
// in front of it that the hook still holds, or a written reason, an owner and a retire-when for
// running on every push. always-run-legs.json is the declaration; this reads it against the hook.
// It decides nothing for a push: it is read by always-run-legs.test.mjs and printed by hand.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const GUARD_WINDOW_LINES = 150;
const CLASSES = new Set(['path', 'selection', 'always']);
const ALWAYS_FIELDS = ['reason', 'owner', 'retire_when'];

// GATE_READING_LEGS=$'<name>\t<policy>\t<reads>\n…' — the hook's one table of its non-project legs.
export function readingLegs(hookText) {
  const match = /^GATE_READING_LEGS=\$'(.*)'\s*$/m.exec(hookText);
  if (!match) return null;
  return match[1].split('\\n').filter(Boolean).map(row => {
    const [name, policy = '', reads = ''] = row.split('\\t');
    return { name, policy, reads };
  });
}

// Every `gate_step_reading` invocation in the hook text, wherever it stands on its line (after a
// `[ … ] ||` guard, `true &&`, `;`, `if …; then`, …). Its leg must be a literal name: bare,
// 'single' or "double" quoted. A backslash-continued call is joined to one logical line first and
// reported at the line where it starts. These shapes alone are not call sites: a comment line; the
// function definition (`gate_step_reading() {`); a call with no arguments, that is the word at the
// end of its line, before `; & | ) }` or `#`, or as the closing word of a quoted string (the EXIT
// fill and the string that installs it); and the helper's own dynamic fill
// `<status> "$reading_name" skipped` documented above the function. Anything else is `unparsed`.
const READING_WORD = /(?:^|[\s;&|(){`])gate_step_reading(?=[\s;&|)}"'`]|$)/g;
const LEG_TOKEN = /^(?:([a-z][a-z0-9-]*)|'([a-z][a-z0-9-]*)'|"([a-z][a-z0-9-]*)")(?=\s|$)/;

export function scanReadingCalls(hookText) {
  const calls = [];
  const unparsed = [];
  const physical = hookText.split('\n');
  for (let index = 0; index < physical.length; index += 1) {
    const start = index + 1;
    let line = physical[index];
    if (/^\s*#/.test(line)) continue;
    while (/(?<!\\)(?:\\\\)*\\$/.test(line) && index + 1 < physical.length) {
      index += 1;
      line = `${line.slice(0, -1)} ${physical[index]}`;
    }
    for (const hit of line.matchAll(READING_WORD)) {
      const rest = line.slice(hit.index + hit[0].length).trimStart();
      if (rest === '' || /^(?:[;&|)}#]|["'`]\s*(?:$|[;&|)}]))/.test(rest)) continue;
      const parts = /^(\S+)\s+(.*)$/.exec(rest);
      const leg = parts ? LEG_TOKEN.exec(parts[2]) : null;
      const outcome = leg ? /^\s*(\S+)/.exec(parts[2].slice(leg[0].length)) : null;
      if (leg && outcome) {
        calls.push({ name: leg[1] || leg[2] || leg[3], outcome: outcome[1], line: start });
      } else if (!/^\S+\s+"\$reading_name"\s+skipped(?:\s|$)/.test(rest)) {
        unparsed.push({ line: start, text: line.trim() });
      }
    }
  }
  return { calls, unparsed };
}

// Each `gate_step_reading <status> <leg> <outcome> …` call whose leg is a literal name, with its
// 1-based line.
export function readingCalls(hookText) {
  return scanReadingCalls(hookText).calls;
}

export function habitIds(habitsYaml) {
  return new Set([...habitsYaml.matchAll(/^\s*- id:\s*(\S+)\s*$/gm)].map(match => match[1]));
}

// The guard stands within GUARD_WINDOW_LINES before the leg's first call that is not a fill of
// `skipped`, so a guard deleted, or moved away from its leg, no longer covers it.
function guardHolds(lines, guard, callLine) {
  for (let line = callLine - 1; line >= Math.max(1, callLine - GUARD_WINDOW_LINES); line -= 1) {
    if (lines[line - 1].includes(guard)) return true;
  }
  return false;
}

export function checkAlwaysRunLegs({ hookText, registry, habits }) {
  const findings = [];
  const table = readingLegs(hookText);
  if (!table) return { findings: ['the hook has no GATE_READING_LEGS table'], legs: [] };
  const rows = registry?.legs && typeof registry.legs === 'object' ? registry.legs : {};
  const { calls, unparsed } = scanReadingCalls(hookText);
  for (const bad of unparsed) {
    findings.push(`unparsed gate_step_reading invocation at line ${bad.line}: ${bad.text}`);
  }
  const lines = hookText.split('\n');
  const tabled = new Map(table.map(leg => [leg.name, leg]));

  for (const call of calls) {
    if (!tabled.has(call.name)) {
      findings.push(`${call.name} (line ${call.line}): a leg the hook reads that GATE_READING_LEGS does not name has neither a key nor a reason`);
      tabled.set(call.name, { name: call.name, policy: 'none', reads: '' });
    }
  }

  const legs = [];
  for (const leg of tabled.values()) {
    const keyed = leg.policy !== '' && leg.policy !== 'none';
    const row = rows[leg.name];
    const first = calls.find(call => call.name === leg.name && call.outcome !== 'skipped')
      || calls.find(call => call.name === leg.name);
    if (keyed) {
      if (row) findings.push(`${leg.name}: has a key (policy ${leg.policy}); retire its row`);
      legs.push({ name: leg.name, class: 'keyed' });
      continue;
    }
    if (!row) {
      findings.push(`${leg.name}: neither a key nor a reason — add a row to always-run-legs.json`);
      continue;
    }
    if (!CLASSES.has(row.class)) {
      findings.push(`${leg.name}: class ${JSON.stringify(row.class)} is not path, selection or always`);
      continue;
    }
    if (row.class === 'always') {
      for (const field of ALWAYS_FIELDS) {
        const value = row[field];
        if (typeof value !== 'string' || value.trim() === '' || value !== value.trim() || /[\r\n]/.test(value)) {
          findings.push(`${leg.name}: runs with no change test in front of it and has no one-line ${field}`);
        }
      }
      if (typeof row.owner === 'string' && row.owner.trim()) {
        const id = /^habit:([a-z0-9-]+)$/.exec(row.owner)?.[1];
        if (!id) findings.push(`${leg.name}: owner ${row.owner} is not habit:<id>`);
        else if (habits && !habits.has(id)) findings.push(`${leg.name}: owner ${row.owner} names no habit in the register`);
      }
      if ('guard' in row) findings.push(`${leg.name}: an always row carries no guard; class it path or selection`);
    } else {
      if (typeof row.guard !== 'string' || row.guard === '') {
        findings.push(`${leg.name}: a ${row.class} row names the guard that stands in front of it`);
      } else if (!first) {
        findings.push(`${leg.name}: the hook writes no reading for it, so its guard cannot be placed`);
      } else if (!guardHolds(lines, row.guard, first.line)) {
        findings.push(`${leg.name}: its ${row.class} guard is not within ${GUARD_WINDOW_LINES} lines before line ${first.line}; it runs with no change test, so give it a reason, an owner and a retire-when`);
      }
      for (const field of ALWAYS_FIELDS) {
        if (field in row) findings.push(`${leg.name}: a ${row.class} row carries no ${field}`);
      }
    }
    legs.push({ name: leg.name, class: row.class, line: first?.line ?? null, ...row });
  }

  for (const name of Object.keys(rows)) {
    if (!tabled.has(name)) findings.push(`${name}: a row that names no leg of the hook; retire it`);
  }
  return { findings, legs };
}

export function loadRepository(root) {
  const registry = JSON.parse(readFileSync(resolve(root, 'genesis/orchestrator/always-run-legs.json'), 'utf8'));
  return {
    registry,
    hookText: readFileSync(resolve(root, registry.hook || '.husky/pre-push.bash'), 'utf8'),
    habits: habitIds(readFileSync(resolve(root, 'genesis/manifests/habits.yaml'), 'utf8')),
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(fileURLToPath(new URL('../..', import.meta.url)));
  const { findings, legs } = checkAlwaysRunLegs(loadRepository(root));
  for (const leg of legs.filter(entry => entry.class === 'always')) {
    console.log(`${leg.name}\t${leg.owner}\t${leg.reason}\tretire: ${leg.retire_when}`);
  }
  const counts = ['always', 'path', 'selection', 'keyed']
    .map(kind => `${legs.filter(entry => entry.class === kind).length} ${kind}`).join(', ');
  console.error(`[always-run-legs] ${legs.length} legs: ${counts}; ${findings.length} findings`);
  for (const finding of findings) console.error(`[always-run-legs] ${finding}`);
  process.exitCode = findings.length ? 1 : 0;
}
