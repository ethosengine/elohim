/**
 * Judges the evidence of one role of the two-machine rehearsal. It only reads:
 *
 *   node --import tsx scripts/f3/two-machines-report.mts <a|b> <evidence.jsonl>
 *
 * The steps below must be found in this order. Each is looked for from the end of the file
 * backwards, so what counts is its last try before the next step, and an old success does not cover
 * a later failure. So do not repeat a step that succeeded. No clause is shown unless every step is
 * there and showed what it had to.
 */
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/* eslint-disable @typescript-eslint/no-explicit-any */
type Line = Record<string, any>;
/** The steps that were found, by name. */
type Chain = Record<string, Line>;
type Test = (x: Line, c: Chain) => boolean;
/** A name, the command as typed, and what it has to show for each clause it is part of. */
type Step = [name: string, command: string, shows: Record<string, Test>];

const RUN = 'one run, from one old commit';
const CUT =
  'cut apart, this role landed on the old commit under an override of its own lease claim';
const CRASH = 'a died after its dev moved, was heard again, and its landing was still open';
// All that b can see of it.
const AGAIN = 'a was heard again after the cut, with its landing still open';
const SETTLED = "a's landing was settled once";
const TIPS = 'both tips survive';
const PIN = "the pinned submodule checks out at each of this role's landings, without its source";
const LACKING = 'a landing without the other is not mirrored';
const MERGE = 'a landed the merge of exactly the two tips';
const CONFLICT = 'a mirror with a commit of its own refuses the merge and keeps that commit';
const MOVED = 'the mirror went from the old commit to the merge';
const RECEIPTS = 'the receipts of all three landings verify, and a copied one does not';

const hash = (x: unknown) => /^[0-9a-f]{40}$/.test(String(x));
const same = (x: string[], y: string[]) => [...x].sort().join() === [...y].sort().join();
const heard: Test = x => x.heard === true;

/** This mirror attempt was for `candidate`, was refused for exactly `why`, and nothing moved. */
const refused = (x: Line, c: Chain, candidate: string, why: string) =>
  hash(candidate) &&
  x.candidate === candidate &&
  x.refusal === why &&
  x.before === c.init.old &&
  x.mirror === c.init.old;

/** This role's own landing, from the old commit, under an override that belongs to its claim. */
const landed: Test = (x, c) =>
  hash(x.tip) &&
  x.parent === c.init.old &&
  x.dev === x.tip &&
  x.hold.overrode === true &&
  x.overrides === c.met.device;

const moved = (x: Line, c: Chain, merge: string) =>
  hash(merge) &&
  x.candidate === merge &&
  x.refusal === null &&
  x.before === c.init.old &&
  x.mirror === merge;

const receipts = (x: Line, a: string, b: string, merge: string) => {
  const all = x.receipts as Line[];
  return (
    all.map(r => `${r.by} ${r.commit}`).join() === `a ${a},b ${b},a ${merge}` &&
    all.every(r => r.state === 'verified' && r.bound === true) &&
    all[0].signer === all[2].signer &&
    all[0].signer !== all[1].signer &&
    x.copied === 'misplaced'
  );
};

// The steps both roles take alike. `land` is this role's landing, `theirs` the other's, imported.
const start = (...imports: string[]): Step[] => [
  ['init', 'init', { [RUN]: x => hash(x.old) && Boolean(x.run) }],
  ...imports.map((file): Step => [file, `import ${file}.txt`, { [RUN]: x => !x.error }]),
  ['serve', 'serve', { [RUN]: x => !x.error }],
  ['met', 'status', { [CUT]: heard }],
  ['cut', 'cut', { [CUT]: x => x.cut === true }],
];
const apart: Step[] = [
  ['apart', 'mirror own', { [CUT]: (x, c) => refused(x, c, c.land.tip, 'sibling not heard') }],
  ['join', 'join', { [CUT]: x => x.dropped > 0 }],
];
const bothTips: Test = (x, c) =>
  x.dev === c.land.tip && c.land.tip !== c.theirs.tip && same(x.landed, [c.land.tip, c.theirs.tip]);
const alone: Test = (x, c) =>
  refused(x, c, c.land.tip, `landed tip not contained: ${c.theirs.tip}`);
const stillOpen = (x: Line, c: Chain, intent: string) =>
  Boolean(intent) && refused(x, c, c.land.tip, `landing not settled: ${intent}`);

const chains: Record<string, Step[]> = {
  a: [
    ...start('b-1', 'b-2'),
    [
      'land',
      'land --die',
      {
        [CUT]: landed,
        [CRASH]: x =>
          x.devBeforeKill === x.tip &&
          x.rivalLost === true &&
          x.hold.seconds === null &&
          x.killedParts.length === 3 &&
          x.left === 0,
      },
    ],
    ...apart,
    ['restart', 'restart', { [CRASH]: x => x.starts > 1 }],
    ['heard', 'status', { [CRASH]: heard }],
    ['open', 'mirror own', { [CRASH]: (x, c) => stillOpen(x, c, c.settle.intent) }],
    [
      'settle',
      'settle',
      {
        [CRASH]: (x, c) => x.tip === c.land.tip && x.before === 'live' && x.settledBefore === 0,
        [SETTLED]: x => x.again === 'refused' && x.settledAfter === 1,
      },
    ],
    ['tips', 'tips 2', { [TIPS]: bothTips }],
    ['alone', 'mirror own', { [LACKING]: alone }],
    [
      'theirs',
      'import b-3.txt',
      { [TIPS]: (x, c) => hash(x.tip) && x.dev === x.tip && x.parents === c.init.old },
    ],
    [
      'their-alone',
      'mirror other',
      {
        [LACKING]: (x, c) => refused(x, c, c.theirs.tip, `landed tip not contained: ${c.land.tip}`),
      },
    ],
    [
      'merge',
      'merge',
      {
        [MERGE]: (x, c) =>
          hash(x.merge) &&
          x.parents === `${c.land.tip} ${c.theirs.tip}` &&
          x.beforeLanding === 'candidate not landed' &&
          x.dev === x.merge &&
          x.hold.overrode === false,
      },
    ],
    [
      'receipt',
      'receipt',
      { [RECEIPTS]: (x, c) => x.tip === c.land.tip && x.merge === c.merge.merge },
    ],
    [
      'all',
      'tips 3',
      {
        [MERGE]: (x, c) =>
          x.dev === c.merge.merge && same(x.landed, [c.land.tip, c.theirs.tip, c.merge.merge]),
        [PIN]: (x, c) => hash(x.pins[c.land.tip]) && hash(x.pins[c.merge.merge]),
      },
    ],
    [
      'conflict',
      'conflict',
      {
        [CONFLICT]: (x, c) =>
          x.candidate === c.merge.merge &&
          hash(x.foreign) &&
          x.refusal === `mirror head not contained: ${x.foreign}` &&
          x.barePush === 'not a fast-forward' &&
          x.mirror === x.foreign,
      },
    ],
    ['moved', 'mirror merge', { [MOVED]: (x, c) => moved(x, c, c.merge.merge) }],
    [
      'receipts',
      'verify-receipt',
      { [RECEIPTS]: (x, c) => receipts(x, c.land.tip, c.theirs.tip, c.merge.merge) },
    ],
  ],
  b: [
    ...start('a-2'),
    ['land', 'land', { [CUT]: (x, c) => landed(x, c) && x.hold.seconds > 0 }],
    ...apart,
    ['heard', 'status', { [AGAIN]: heard }],
    ['open', 'mirror own', { [AGAIN]: (x, c) => stillOpen(x, c, c.theirs.intent) }],
    ['tips', 'tips 2', { [TIPS]: bothTips }],
    ['alone', 'mirror own', { [LACKING]: alone }],
    ['receipt', 'receipt', { [RECEIPTS]: (x, c) => x.tip === c.land.tip }],
    [
      'theirs',
      'import a-3.txt',
      {
        [MERGE]: (x, c) =>
          hash(x.merge) && x.dev === x.merge && x.parents === `${x.tip} ${c.land.tip}`,
      },
    ],
    [
      'all',
      'tips 3',
      {
        [MERGE]: (x, c) =>
          x.dev === c.land.tip && same(x.landed, [c.land.tip, c.theirs.tip, c.theirs.merge]),
        [PIN]: (x, c) => hash(x.pins[c.land.tip]),
      },
    ],
    ['moved', 'mirror merge', { [MOVED]: (x, c) => moved(x, c, c.theirs.merge) }],
    [
      'follow',
      'follow',
      { [MOVED]: (x, c) => x.before === c.land.tip && x.dev === c.theirs.merge },
    ],
    [
      'receipts',
      'verify-receipt',
      { [RECEIPTS]: (x, c) => receipts(x, c.theirs.tip, c.land.tip, c.theirs.merge) },
    ],
  ],
};

export function judge(role: string, text: string) {
  const lines = text
    .trim()
    .split('\n')
    .map(line => JSON.parse(line) as Line);
  const typed = lines.map(x => [x.step, ...(x.args ?? [])].join(' '));
  const c: Chain = {};
  const at: Record<string, number> = {};
  let end = lines.length;
  for (const [name, command] of [...chains[role]].reverse()) {
    let i = end - 1;
    // b types `init` with a file.
    while (i >= 0 && typed[i] !== command && !(command === 'init' && lines[i].step === 'init')) {
      i -= 1;
    }
    if (i < 0) continue; // Missing: the search for the steps before it goes on from the same place.
    c[name] = lines[i];
    at[name] = end = i;
  }

  const wrong: Record<string, string[]> = {};
  const check = (clause: string, what: string, test: () => boolean) => {
    wrong[clause] ??= [];
    let ok = false;
    try {
      ok = test();
    } catch {
      // A step it is compared with, or a fact, is missing.
    }
    if (!ok) wrong[clause].push(what);
  };
  for (const [name, command, shows] of chains[role]) {
    for (const [clause, test] of Object.entries(shows)) {
      const what = `${name} (${command})${c[name] ? '' : ' is not in its place'}`;
      check(clause, what, () => c[name].role === role && !c[name].error && test(c[name], c));
    }
  }
  check(RUN, 'lines of another run', () => lines.slice(at.init).every(x => x.run === c.init.run));
  check(CUT, 'the link was joined or cut again in between', () =>
    lines.slice(at.cut + 1, at.join).every(x => x.error || !['cut', 'join'].includes(x.step))
  );

  const complete = Object.values(wrong).every(x => x.length === 0);
  const [a, b] = role === 'a' ? [c.land, c.theirs] : [c.theirs, c.land];
  return {
    // These two are the same in both reports, or the reports are not of one rehearsal.
    run: c.init?.run,
    commits: { old: c.init?.old, a: a?.tip, b: b?.tip, merge: (c.merge ?? c.theirs)?.merge },
    complete,
    verify: Object.fromEntries(
      Object.entries(wrong).map(([clause, why]) => [
        clause,
        complete ? 'shown' : `NOT SHOWN: ${why.join('; ') || 'another step of the chain is wrong'}`,
      ])
    ),
    failed: lines.flatMap((x, i) =>
      x.error ? [`${x.at} ${typed[i]}: ${x.error.split('\n')[0]}`] : []
    ),
  };
}
/* eslint-enable @typescript-eslint/no-explicit-any */

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [role, file] = process.argv.slice(2);
  const found = judge(role, readFileSync(file, 'utf8'));
  process.stdout.write(`${JSON.stringify(found, null, 1)}\n`);
  process.exitCode = found.complete ? 0 : 1;
}
