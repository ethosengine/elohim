// Runs the real scripts/fetch-fonts.sh in a made-up app directory with a small node_modules.
// curl and wget are stubbed to fail and to leave a mark, so any download shows. The font bytes
// are invented; the CSS has the shape of the @fontsource-variable packages.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, relative } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('../fetch-fonts.sh', import.meta.url));
const FA = '@fortawesome/fontawesome-free';
const ICONS = '@fontsource/material-icons';
const FAMILIES = [
  { slug: 'noto-sans', family: 'Noto Sans', weight: '100 900' },
  { slug: 'source-sans-3', family: 'Source Sans 3', weight: '200 900' },
];
const RANGES = {
  cyrillic: 'U+0301,U+0400-045F',
  'latin-ext': 'U+0100-02BA,U+0304',
  latin: 'U+0000-00FF,U+0304',
  vietnamese: 'U+0102-0103,U+20AB',
};
const OUTPUT_SUBSETS = ['vietnamese', 'latin-ext', 'latin'];
const FA_FONTS = ['fa-brands-400', 'fa-regular-400', 'fa-solid-900', 'fa-v4compatibility'].flatMap(
  name => [`${name}.ttf`, `${name}.woff2`]
);
// The licence of Material Icons is in the app's own assets; the others are in their packages.
const ICONS_LICENSE = 'src/assets/licenses/material-icons.txt';
const LICENSES = {
  'fontawesome/LICENSE.txt': `${FA}/LICENSE.txt`,
  'google/noto-sans-LICENSE.txt': '@fontsource-variable/noto-sans/LICENSE',
  'google/source-sans-3-LICENSE.txt': '@fontsource-variable/source-sans-3/LICENSE',
};

function packageFiles() {
  const files = {
    [`${ICONS}/files/material-icons-latin-400-normal.woff2`]: 'icons',
    [`${FA}/css/all.min.css`]: '.fa{src:url(../webfonts/fa-solid-900.woff2)}',
  };
  for (const path of Object.values(LICENSES)) files[path] = `licence in ${path}`;
  for (const font of FA_FONTS) files[`${FA}/webfonts/${font}`] = `bytes of ${font}`;
  for (const { slug, family, weight } of FAMILIES) {
    for (const [style, sheet] of [
      ['normal', 'wght.css'],
      ['italic', 'wght-italic.css'],
    ]) {
      const blocks = Object.entries(RANGES).map(([subset, range]) => {
        const name = `${slug}-${subset}-wght-${style}`;
        files[`@fontsource-variable/${slug}/files/${name}.woff2`] = `bytes of ${name}`;
        return [
          `/* ${name} */`,
          '@font-face {',
          `  font-family: '${family} Variable';`,
          `  font-style: ${style};`,
          '  font-display: swap;',
          `  font-weight: ${weight};`,
          `  src: url(./files/${name}.woff2) format('woff2-variations');`,
          `  unicode-range: ${range};`,
          '}',
        ].join('\n');
      });
      files[`@fontsource-variable/${slug}/${sheet}`] = blocks.join('\n\n');
    }
  }
  return files;
}

function put(path, text) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
}

const page = (...links) =>
  links.map(path => `<link rel="stylesheet" href="assets/fonts/${path}" />`).join('\n');

function fixture(t, { modules = 'app/elohim-app/node_modules' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'fetch-fonts-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const app = join(root, 'app/elohim-app');
  mkdirSync(join(app, 'scripts'), { recursive: true });
  copyFileSync(script, join(app, 'scripts/fetch-fonts.sh'));
  for (const [path, text] of Object.entries(packageFiles())) put(join(root, modules, path), text);
  put(join(app, ICONS_LICENSE), 'licence of the icons');
  put(
    join(app, 'src/index.html'),
    page('fontawesome/all.min.css', 'material-icons/material-icons.css', 'google/text-fonts.css')
  );
  for (const tool of ['curl', 'wget']) {
    put(join(root, 'bin', tool), `#!/bin/sh\necho "${tool} $*" >> "${root}/network"\nexit 7\n`);
    chmodSync(join(root, 'bin', tool), 0o755);
  }
  const fonts = join(app, 'src/assets/fonts');
  return {
    root,
    app,
    fonts,
    modules: join(root, modules),
    run() {
      const result = spawnSync('bash', [join(app, 'scripts/fetch-fonts.sh')], {
        cwd: root,
        encoding: 'utf8',
        env: { ...process.env, PATH: join(root, 'bin') + delimiter + process.env.PATH },
      });
      assert.equal(existsSync(join(root, 'network')), false, 'no download is tried');
      assert.deepEqual(
        readdirSync(app).filter(name => name.startsWith('.fonts.')),
        [],
        'no working directory is left'
      );
      return result;
    },
  };
}

/** Every file under `dir`, as { relative path: text }. */
function snapshot(dir) {
  const files = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => join(entry.parentPath, entry.name));
  return Object.fromEntries(
    files.sort().map(path => [relative(dir, path), readFileSync(path, 'utf8')])
  );
}

function passes(result) {
  assert.equal(result.status, 0, result.stderr);
}

const googleFiles = FAMILIES.flatMap(({ slug }) =>
  ['italic', 'normal'].flatMap(style =>
    OUTPUT_SUBSETS.map(subset => `google/${slug}-${subset}-wght-${style}.woff2`)
  )
);

test('writes the files index.html links, and the fonts they name', t => {
  const f = fixture(t);
  passes(f.run());
  const files = snapshot(f.fonts);
  assert.deepEqual(
    Object.keys(files).sort(),
    [
      'fontawesome/all.min.css',
      'google/text-fonts.css',
      'material-icons/material-icons.css',
      'material-icons/material-icons.woff2',
      ...Object.keys(LICENSES),
      ...googleFiles,
      ...FA_FONTS.map(font => `webfonts/${font}`),
    ].sort()
  );
  for (const [css, text] of Object.entries(files).filter(([path]) => path.endsWith('.css'))) {
    for (const [, url] of text.matchAll(/url\(([^)]+)\)/g)) {
      assert.ok(join(dirname(css), url) in files, `${css} names ${url}`);
    }
  }
  assert.equal(files['webfonts/fa-solid-900.woff2'], 'bytes of fa-solid-900.woff2');
  assert.match(
    files['material-icons/material-icons.css'],
    /font-family: 'Material Icons';[\s\S]*\.material-icons \{/
  );
});

test('a page that links something other than a font file fails, and keeps the previous fonts', t => {
  const f = fixture(t);
  passes(f.run());
  const before = snapshot(f.fonts);
  for (const [html, message] of [
    [page('google/text-fonts.css?v=2'), /links assets\/fonts\/google\/text-fonts\.css\?v=2, which/],
    [page('google/gone.css'), /links assets\/fonts\/google\/gone\.css, which/],
    ['<html></html>', /links no bundled font/],
  ]) {
    put(join(f.app, 'src/index.html'), html);
    const result = f.run();
    assert.equal(result.status, 1, html);
    assert.match(result.stderr, message);
    assert.deepEqual(snapshot(f.fonts), before);
  }
});

test('each font has its licence beside it, or named in its stylesheet', t => {
  const f = fixture(t);
  passes(f.run());
  const files = snapshot(f.fonts);
  for (const [output, source] of Object.entries(LICENSES)) {
    assert.equal(files[output], `licence in ${source}`);
  }
  const [, named] = files['material-icons/material-icons.css'].match(
    /^\/\* Material Icons\. Copyright 2018 Google, Inc\. Apache License 2\.0: (\S+) \*\/\n/
  );
  assert.equal(join(f.fonts, 'material-icons', named), join(f.app, ICONS_LICENSE));
});

test('a missing licence fails, names it, and leaves no fonts directory', t => {
  for (const path of Object.values(LICENSES)) {
    const f = fixture(t);
    rmSync(join(f.modules, path));
    const result = f.run();
    assert.equal(result.status, 1, path);
    assert.match(result.stderr, /has no LICENSE(\.txt)? \(missing or empty\)/);
    assert.equal(existsSync(f.fonts), false, path);
  }
  const f = fixture(t);
  rmSync(join(f.app, ICONS_LICENSE));
  const result = f.run();
  assert.equal(result.status, 1);
  assert.ok(result.stderr.includes(ICONS_LICENSE), result.stderr);
  assert.equal(existsSync(f.fonts), false);
});

test('keeps the family names, weights, styles, subsets and unicode ranges', t => {
  const f = fixture(t);
  passes(f.run());
  const css = readFileSync(join(f.fonts, 'google/text-fonts.css'), 'utf8');
  const faces = [...css.matchAll(/\/\* (\S+) \*\/\n@font-face \{\n([^}]*)\}/g)].map(
    ([, subset, body]) => ({
      subset,
      ...Object.fromEntries(
        body
          .trim()
          .split('\n')
          .map(line =>
            line
              .trim()
              .replace(/;$/, '')
              .split(/: (.*)/s)
          )
      ),
    })
  );
  const expected = FAMILIES.flatMap(({ slug, family, weight }) =>
    ['italic', 'normal'].flatMap(style =>
      OUTPUT_SUBSETS.map(subset => ({
        subset,
        'font-family': `'${family}'`,
        'font-style': style,
        'font-display': 'swap',
        'font-weight': weight,
        src: `url(${slug}-${subset}-wght-${style}.woff2) format('woff2')`,
        'unicode-range': RANGES[subset],
      }))
    )
  );
  assert.deepEqual(
    faces.map(({ '': _, ...face }) => face),
    expected
  );
});

test('finds packages in the workspace node_modules too', t => {
  const f = fixture(t, { modules: 'node_modules' });
  passes(f.run());
  assert.equal(Object.keys(snapshot(f.fonts)).length, 27);
});

for (const name of [FA, ICONS, ...FAMILIES.map(({ slug }) => `@fontsource-variable/${slug}`)]) {
  test(`a missing ${name} fails, names it, and keeps the previous fonts`, t => {
    const f = fixture(t);
    passes(f.run());
    const before = snapshot(f.fonts);
    rmSync(join(f.modules, name), { recursive: true });
    const result = f.run();
    assert.equal(result.status, 1);
    assert.ok(
      result.stderr.includes(`package ${name} is not installed. Run: pnpm install`),
      result.stderr
    );
    assert.deepEqual(snapshot(f.fonts), before);
  });
}

test('a missing, empty or unreadable package file fails and leaves no fonts directory', t => {
  const noto = '@fontsource-variable/noto-sans';
  const cases = [
    [
      `${FA}/webfonts/fa-solid-900.ttf`,
      null,
      /fontawesome-free has no webfonts\/fa-solid-900\.ttf .*Run: pnpm install/,
    ],
    [
      `${noto}/files/noto-sans-latin-wght-normal.woff2`,
      '',
      /noto-sans has no files\/noto-sans-latin-wght-normal\.woff2 .*Run: pnpm install/,
    ],
    [`${noto}/wght-italic.css`, null, /noto-sans has no wght-italic\.css .*Run: pnpm install/],
    [
      `${noto}/wght.css`,
      '@font-face{}',
      /noto-sans: wght\.css has no usable block for noto-sans-vietnamese-wght-normal/,
    ],
  ];
  for (const [path, text, message] of cases) {
    const f = fixture(t);
    if (text === null) rmSync(join(f.modules, path));
    else writeFileSync(join(f.modules, path), text);
    const result = f.run();
    assert.equal(result.status, 1, path);
    assert.match(result.stderr, message);
    assert.equal(existsSync(f.fonts), false, path);
  }
});

test('a second run gives the same files, and an earlier download is replaced', t => {
  const f = fixture(t);
  passes(f.run());
  const first = snapshot(f.fonts);
  passes(f.run());
  assert.deepEqual(snapshot(f.fonts), first);
  // What the downloading script left behind: hashed names, and files under names still in use.
  put(join(f.fonts, 'google/o-0bIpQlx3QUlC5A4PNB6Ryti20.woff2'), 'old');
  put(join(f.fonts, 'google/text-fonts.css'), 'old');
  put(join(f.fonts, 'webfonts/fa-solid-900.woff2'), 'old');
  passes(f.run());
  assert.deepEqual(snapshot(f.fonts), first);
});

test('runs at the same time leave one complete set of fonts', async t => {
  const f = fixture(t);
  passes(f.run());
  const first = snapshot(f.fonts);
  const run = () =>
    new Promise(done =>
      spawn('bash', [join(f.app, 'scripts/fetch-fonts.sh')], { stdio: 'ignore' }).on('close', done)
    );
  for (let round = 0; round < 5; round++) {
    assert.deepEqual(await Promise.all([run(), run(), run(), run()]), [0, 0, 0, 0]);
    assert.deepEqual(snapshot(f.fonts), first);
  }
});

test('no outside address in the script or its output', t => {
  const f = fixture(t);
  passes(f.run());
  assert.doesNotMatch(readFileSync(script, 'utf8'), /https?:|\bcurl\b|\bwget\b/);
  for (const [path, text] of Object.entries(snapshot(f.fonts)))
    assert.doesNotMatch(text, /(https?:)?\/\/\w/, path);
});
