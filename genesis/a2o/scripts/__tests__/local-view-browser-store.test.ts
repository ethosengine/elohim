import { strict as assert } from 'node:assert';
import {
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';

import { flowStoreRoot } from '../local-view-browser.mjs';

// Placement design 2026-11-23 §2.3: one flow store per repository on a device. The browser
// check compares the device's flow log before and after; from a linked worktree that is the
// main checkout's log.
void describe('the local-view browser check reads the device flow store', () => {
  void it('resolves a linked worktree to its main checkout and keeps a plain root', () => {
    const base = mkdtempSync(join(tmpdir(), 'local-view-store-'));
    try {
      const main = join(base, 'main');
      const privateDir = join(main, '.git/worktrees/wt');
      mkdirSync(privateDir, { recursive: true });
      writeFileSync(join(privateDir, 'commondir'), '../..\n');
      const linked = join(base, 'wt');
      mkdirSync(linked);
      writeFileSync(join(linked, '.git'), `gitdir: ${privateDir}\n`);
      assert.equal(flowStoreRoot(linked), realpathSync(main));
      assert.equal(flowStoreRoot(main), main);
      const plain = join(base, 'plain');
      mkdirSync(plain);
      assert.equal(flowStoreRoot(plain), plain);
      writeFileSync(join(linked, '.git'), 'garbage\n');
      assert.throws(() => flowStoreRoot(linked), /cannot establish the main checkout/);
      // Fails closed as the native resolver does.
      const refused = /cannot establish the main checkout/;
      const dotGit = join(linked, '.git');
      for (const text of ['gitdir:\n', `gitdir: ${join(base, 'nowhere')}\n`]) {
        writeFileSync(dotGit, text);
        assert.throws(() => flowStoreRoot(linked), refused, text);
      }
      writeFileSync(dotGit, `gitdir: ${privateDir}\n`);
      writeFileSync(join(privateDir, 'commondir'), '\n');
      assert.throws(() => flowStoreRoot(linked), refused, 'an empty commondir');
      unlinkSync(join(privateDir, 'commondir'));
      symlinkSync(join(base, 'nowhere'), join(privateDir, 'commondir'));
      assert.throws(() => flowStoreRoot(linked), refused, 'a dangling commondir');
      unlinkSync(join(privateDir, 'commondir'));
      // A common directory that is a regular file named .git (another linked checkout's
      // marker) is no checkout's .git directory.
      const decoy = join(base, 'decoy');
      mkdirSync(decoy);
      writeFileSync(join(decoy, '.git'), `gitdir: ${privateDir}\n`);
      writeFileSync(join(privateDir, 'commondir'), `${join(decoy, '.git')}\n`);
      assert.throws(() => flowStoreRoot(linked), refused, 'a regular file named .git');
      unlinkSync(join(privateDir, 'commondir'));
      assert.equal(flowStoreRoot(linked), linked, 'no commondir is a submodule');
      unlinkSync(dotGit);
      symlinkSync(join(base, 'nowhere'), dotGit);
      assert.throws(() => flowStoreRoot(linked), refused, 'a dangling .git');
      unlinkSync(dotGit);
      symlinkSync(join(main, '.git'), dotGit);
      assert.throws(() => flowStoreRoot(linked), refused, 'a symlinked .git directory');
    } finally {
      rmSync(base, { recursive: true, force: true });
    }
  });
});
