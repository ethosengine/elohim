// Compare a runner's archived gate-key reading with a device's, field by field.
//   node genesis/orchestrator/scripts/compare-gate-keys.mjs <runner dir> <device dir>
// Each directory is what runner-gate-keys.mjs writes: reading.json and one <project>.json for each
// key. Make the device side with the same program, in a clean checkout of the same commit.
// Exit 0: every project has the same key on both sides. 1: something differs or is unavailable,
// and each difference is printed. 2: the two readings cannot be compared. It decides nothing.
// "Every project" is at least runner-gate-projects.json, so a reading that stopped early is not equal.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const EXPECTED = JSON.parse(readFileSync(new URL('./runner-gate-projects.json', import.meta.url), 'utf8'));
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);

function parseObject(bytes, what) {
  let value;
  try { value = JSON.parse(bytes); } catch { /* the parser's message would repeat the bytes */ }
  if (!isObject(value)) throw Error(`${what} is not a JSON object`);
  return value;
}

/** One side's reading, with the material of each keyed project checked against its key. */
function loadSide(directory, side) {
  const read = (file, what) => {
    try { return readFileSync(join(directory, file)); }
    catch (error) { throw Error(`${what} cannot be read (${error.code})`); }
  };
  const reading = parseObject(read('reading.json', `${side} reading.json`), `${side} reading.json`);
  if (!/^[a-f0-9]{40}$/.test(reading.commit)) throw Error(`${side} reading.json names no full commit`);
  if (!isObject(reading.projects) || !Object.keys(reading.projects).length) {
    throw Error(`${side} reading.json names no project`);
  }
  const projects = new Map();
  for (const [name, entry] of Object.entries(reading.projects)) {
    // The name becomes a file name, and a downloaded archive is not trusted to choose a path.
    if (!/^[a-z0-9][a-z0-9-]*$/.test(name)) throw Error(`${side} reading.json holds a malformed project name`);
    if (typeof entry?.unavailable === 'string' && entry.unavailable) {
      projects.set(name, { unavailable: entry.unavailable });
      continue;
    }
    if (!/^[a-f0-9]{64}$/.test(entry?.key) || entry.file !== `${name}.json`) {
      throw Error(`${side} ${name} has neither a key with its file nor a reason`);
    }
    const bytes = read(entry.file, `${side} ${entry.file}`);
    if (createHash('sha256').update(bytes).digest('hex') !== entry.key) {
      throw Error(`${side} ${entry.file} does not hash to the key its reading names`);
    }
    const material = parseObject(bytes, `${side} ${entry.file}`);
    if (material.project !== name) throw Error(`${side} ${entry.file} is not the material of ${name}`);
    projects.set(name, { key: entry.key, material });
  }
  return { commit: reading.commit, projects };
}

/** The name that identifies each row of both lists, or null when position is all they have. */
function rowName(lists) {
  return ['path', 'step'].find(name => lists.every(list =>
    list.every(row => isObject(row) && typeof row[name] === 'string')
    && new Set(list.map(row => row[name])).size === list.length)) ?? null;
}

function children(runner, device) {
  if (isObject(runner) && isObject(device)) {
    return { label: name => `.${name}`, sides: [runner, device].map(side => new Map(Object.entries(side))) };
  }
  if (Array.isArray(runner) && Array.isArray(device)) {
    const name = rowName([runner, device]);
    return {
      label: key => `[${key}]`,
      sides: [runner, device].map(list => new Map(list.map((row, index) => [name ? row[name] : String(index), row]))),
    };
  }
  return null;
}

/** Both values, shortened. Long ones that begin alike are shown from where they part. */
function shown(...values) {
  const texts = values.map(value => JSON.stringify(value));
  const [one, other] = texts;
  let from = 0;
  if (one.slice(0, 97) === other.slice(0, 97)) while (one[from] === other[from]) from++;
  return texts.map(text => {
    const rest = (from ? '...' : '') + text.slice(from);
    return rest.length > 100 ? `${rest.slice(0, 97)}...` : rest;
  });
}

/** Every field that only one side has or that holds another value. null is a value, not an absence. */
function differences(runner, device, path = '', hidden = false) {
  if (JSON.stringify(runner) === JSON.stringify(device)) return [];
  const inner = children(runner, device);
  if (!inner) {
    if (hidden) return [`${path}: values differ (not shown)`];
    const [one, other] = shown(runner, device);
    return [`${path}: runner ${one}, device ${other}`];
  }
  const [left, right] = inner.sides;
  const found = [...new Set([...left.keys(), ...right.keys()])].sort().flatMap(name => {
    const at = path ? path + inner.label(name) : name;
    if (!left.has(name)) return [`${at}: absent on runner`];
    if (!right.has(name)) return [`${at}: absent on device`];
    return differences(left.get(name), right.get(name), at, hidden || name === 'env');
  });
  const common = (side, other) => JSON.stringify([...side.keys()].filter(name => other.has(name)));
  if (common(left, right) !== common(right, left)) found.unshift(`${path || 'material'}: in another order`);
  return found;
}

export function compareReadings(runnerDirectory, deviceDirectory) {
  const runner = loadSide(runnerDirectory, 'runner');
  const device = loadSide(deviceDirectory, 'device');
  if (runner.commit !== device.commit) {
    throw Error(`the readings are of two commits: runner ${runner.commit}, device ${device.commit}`);
  }
  const lines = [`commit ${runner.commit}`];
  let same = true;
  for (const name of [...new Set([...EXPECTED, ...runner.projects.keys(), ...device.projects.keys()])].sort()) {
    const sides = { runner: runner.projects.get(name), device: device.projects.get(name) };
    const missing = Object.entries(sides).filter(([, side]) => !side?.key);
    if (!missing.length && sides.runner.key === sides.device.key) {
      lines.push(`${name}: same ${sides.runner.key}`);
      continue;
    }
    same = false;
    if (!missing.length) {
      lines.push(`${name}: differs, runner ${sides.runner.key}, device ${sides.device.key}`);
      const found = differences(sides.runner.material, sides.device.material);
      // Equal values under two keys: only the bytes around them (spacing) can differ.
      lines.push(...(found.length ? found : ['material: same fields in other bytes']).map(line => `  ${line}`));
      continue;
    }
    lines.push(`${name}: ${missing.map(([side, entry]) =>
      `unavailable on ${side}: ${entry ? JSON.stringify(entry.unavailable).slice(1, -1) : 'not in its reading'}`).join('; ')}`);
    for (const [side] of missing) {
      const other = sides[side === 'runner' ? 'device' : 'runner'];
      if (other?.key) lines.push(`  absent on ${side}: ${Object.keys(other.material).sort().join(', ')}`);
    }
  }
  return { same, lines };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const directories = process.argv.slice(2);
  try {
    if (directories.length !== 2) throw Error('usage: node compare-gate-keys.mjs <runner dir> <device dir>');
    const { same, lines } = compareReadings(...directories);
    console.log(lines.join('\n'));
    process.exitCode = same ? 0 : 1;
  } catch (error) {
    console.error(`cannot compare: ${error.message}`);
    process.exitCode = 2;
  }
}
