'use strict';

// Security: glob <= 14.0.5 (Dependabot #1156) must not stay in the lock, but the
// glob 7 callback/sync/Glob-class API cannot be overridden to glob 14. The only
// consumers of glob 7 that this workspace reaches through @angular-devkit/build-angular
// and @angular/build are their OPTIONAL peers karma and jest (the legacy Karma and
// Jest builders). This workspace tests with vitest, so do not auto-install those peers.
const DROP_PEERS = new Set(['karma', 'jest', 'jest-environment-jsdom']);
const OWNERS = new Set(['@angular-devkit/build-angular', '@angular/build']);

function readPackage(pkg) {
  if (OWNERS.has(pkg.name) && pkg.peerDependencies) {
    for (const peer of DROP_PEERS) {
      delete pkg.peerDependencies[peer];
      if (pkg.peerDependenciesMeta) delete pkg.peerDependenciesMeta[peer];
    }
  }
  // rimraf 3 is patched (patches/rimraf@3.0.2.patch) to remove paths literally, so
  // its glob 7 dependency is dropped.
  if (pkg.name === 'rimraf' && pkg.version === '3.0.2' && pkg.dependencies) {
    delete pkg.dependencies.glob;
  }
  return pkg;
}

module.exports = { hooks: { readPackage } };
