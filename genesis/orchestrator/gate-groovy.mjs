// Run the baseline fixture against the current Jenkinsfile. Only the pinned
// jars reach Java. The installed directory and its wildcard order never do.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';

const here = import.meta.dirname;
const script = 'baseline-recovery-test.groovy';
// Sorted, with no manifest Class-Path entries. Review both when updating Groovy.
const classpath = {
  'ant-1.10.15.jar': '763acda4a69588c9ea8817a952851ff0c2fc4bffa1d081c2565dc407f29d5794',
  'ant-launcher-1.10.15.jar': '5c8551990307a032336d98ddaed549a39a689f07d4d4c6b950601bf22b3d6a1b',
  'commons-cli-1.9.0.jar': 'd3d530d0f28fd0fbbffe2b0b338f70e8cb96f1605579e2e3abd4db29cac24e69',
  'groovy-4.0.26.jar': 'ae3196ed31fa11e8506f9c40a6b34fdaff06a8eeda78a8a6ebaeb1a2a0ad35dc',
  'groovy-ant-4.0.26.jar': '2bbd99b499fc8d161f5b9aed8478dfd5473cebf7cbbd9b0eccf512cab6865367',
  'groovy-cli-commons-4.0.26.jar': '761c76b26e84bd63a9c531f971a2667bade7ba731afb723c28ddc8bc80ba38cc',
  'groovy-dateutil-4.0.26.jar': '50e3f8de896eebff0e8e7ae1986c688c9fd8b2e43eee3a849bb2b145aeb91037',
  'groovy-json-4.0.26.jar': 'e51ee94966ff3e5bced37a16543b3f54cb5b1d8de640ddc673a4f2d07701efff',
  'groovy-templates-4.0.26.jar': 'cb88f85d2d47b4479d10b5f6df6c9491ce3a4057ecd1b1bf475f512e2500c0fc',
  'groovy-xml-4.0.26.jar': '15999fecdac14206c1619e5fccbe210ccf8567faa1ba503a4324a51e4d7a709b'
};
const stage = mkdtempSync(join(tmpdir(), 'gate-groovy-'));
try {
  const jars = Object.entries(classpath).map(([name, pin]) => {
    if (!/^[a-z0-9][a-z0-9.-]*\.jar$/.test(name)) throw new Error('invalid jar name');
    const bytes = readFileSync(join(here, 'node_modules/npm-groovy-lint/lib/java/groovy/lib', name));
    if (createHash('sha256').update(bytes).digest('hex') !== pin) throw new Error('unexpected jar bytes: ' + name);
    writeFileSync(join(stage, name), bytes, { flag: 'wx' });
    return name;
  });
  for (const name of [script, 'Jenkinsfile']) {
    writeFileSync(join(stage, name), readFileSync(join(here, name)), { flag: 'wx' });
  }
  // Java resolves these relative names from the private cwd. Keep the class
  // path independent of the temp directory's spelling and the user's JVM options.
  const result = spawnSync('java', [
    '-Duser.home=.', '-Djava.io.tmpdir=.', '-Dgroovy.grape.enable=false',
    '-cp', jars.join(delimiter), 'groovy.ui.GroovyMain', script,
  ], { cwd: stage, env: { PATH: process.env.PATH, LANG: 'C.UTF-8' }, stdio: 'inherit' });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
} finally {
  rmSync(stage, { recursive: true, force: true });
}
