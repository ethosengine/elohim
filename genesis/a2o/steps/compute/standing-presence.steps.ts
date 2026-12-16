import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { homedir } from 'node:os';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

// Use the same native contracts as the local gates. No scenario text is a
// command, path or cargo argument. Failure to find a named proof is red.
const placement = ['elohim', 'elohim-placement-core', '--lib'];
const peer = ['elohim/eprfs', 'eprfs-peer', '--test', 'live_room'];
const cli = ['elohim/eprfs', 'elohim-epr-cli', '--lib'];
const proofs = new Map<string, string[]>([
  ['reader_scope', [...peer, 'a_roster_device_outside_the_room_cannot_read_or_publish']],
  ['surviving_relay', [...peer, 'surviving_relay_then_direct_then_restored']],
  ['delivery_evidence', [...cli, 'service_evidence_only_counts_new_receipts']],
  [
    'standing_consent',
    [
      'elohim/eprfs',
      'elohim-epr-cli',
      '--test',
      'peer',
      'standing_host_consent_is_specific_and_adjustable',
    ],
  ],
  ['idle_demand_and_withdrawal', [...placement, 'idle_demand_and_withdrawal']],
  ['shared_capacity_and_refusal', [...placement, 'shared_capacity_and_refusal']],
  ['credential_day_boundary', [...cli, 'credential_day_boundary']],
  ['excluded_reader', [...peer, 'direct_focus_respects_roster_and_disappears_on_withdrawal']],
  ['host_loss_and_restoration', [...placement, 'host_loss_and_restoration']],
  ['legacy_grant_expiry', [...cli, 'legacy_grant_expiry']],
  [
    'unbounded_host',
    [...peer, 'a_host_without_an_envelope_declines_and_the_origin_falls_back_to_direct'],
  ],
  ['verified_relay', [...peer, 'a_reader_host_relays_the_original_join_and_leave']],
  ['membership_withdrawal', [...peer, 'membership_withdrawal']],
  [
    'unauthorized_workload',
    [...placement, 'scope_requirements_cannot_be_widened_by_a_task_or_an_ordinary_offer'],
  ],
  [
    'private_custody',
    [
      'elohim/elohim-storage',
      'elohim-storage',
      '--lib',
      'reader_with_envelope_recovers_custodian_cannot',
    ],
  ],
  [
    'contribution_evidence',
    [
      'elohim/eprfs',
      'elohim-epr-cli',
      '--test',
      'flow_station_identity',
      'the_claimant_fulfilling_its_own_claim_reads_fulfilled',
    ],
  ],
]);

const passed = new WeakMap<object, string>();
Given('an isolated station placement fixture', function () {
  passed.delete(this);
});
function run(name: string) {
  const proof = proofs.get(name);
  assert.ok(proof);
  const [workspace, pkg, ...args] = proof;
  const cwd = resolve(process.cwd(), '../..', workspace);
  const pool = execFileSync(resolve(process.cwd(), '../agentic/bin/cargo-pool'), ['key'], {
    cwd,
    encoding: 'utf8',
  });
  const target = /^slot_dev=(.+)$/m.exec(pool)?.[1];
  assert.ok(target);
  const result = execFileSync(
    resolve(process.env.CARGO_HOME ?? resolve(homedir(), '.cargo'), 'bin/cargo'),
    ['test', '--locked', '-p', pkg, ...args],
    {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'inherit'],
      env: {
        ...process.env,
        CARGO_TARGET_DIR: target,
        CARGO_BUILD_JOBS: workspace.endsWith('storage') ? '1' : '5',
        RUSTFLAGS: workspace.endsWith('storage') ? '--cfg getrandom_backend="custom"' : '',
      },
    }
  );
  assert.match(result, /test result: ok\. 1 passed;/);
}

const cases = [
  [
    'reader_scope',
    'a roster device connects without permission to join the station room',
    'it cannot send or receive station signals through the relay or a direct connection',
  ],
  [
    'standing_consent',
    'a steward adjusts an offer and the issuer later raises its ceiling',
    'the new agreement offers zero slots until the steward consents again',
  ],
  [
    'idle_demand_and_withdrawal',
    'a station goes from idle to two senders and back to idle',
    'the relay reserves two slots on demand and returns both on withdrawal',
  ],
  [
    'shared_capacity_and_refusal',
    'two spaces each request two slots from a device offering three',
    'the second request is refused and the first reservation survives',
  ],
  [
    'unauthorized_workload',
    'another workload tries to use the live session grant',
    'placement refuses the unrelated work',
  ],
  [
    'unbounded_host',
    'a host cannot enforce its resource limits',
    'the sender delivers directly and the host reserves nothing',
  ],
  [
    'verified_relay',
    'a sender can reach a reader only through a relay',
    'the reader sees the signed station and its withdrawal and the host releases its slot',
  ],
  [
    'delivery_evidence',
    'the host records the same delivery count twice',
    'only new deliveries count and no station is marked complete',
  ],
  [
    'excluded_reader',
    'an outsider knows the room address',
    'the outsider cannot join or read the station',
  ],
  [
    'membership_withdrawal',
    'a reader removes a sender from its admitted set',
    'the station signal disappears immediately and replay cannot restore it',
  ],
  [
    'host_loss_and_restoration',
    'hosts disconnect one at a time and return together',
    'placement selects two hosts then one then none then two',
  ],
  [
    'surviving_relay',
    'one host disconnects and the other loses and regains permission',
    'the reader sees updates through the survivor then directly then through the relay again',
  ],
  [
    'legacy_grant_expiry',
    'a one day pilot grant reaches its deadline',
    'the original credential stops working',
  ],
  [
    'credential_day_boundary',
    'the issuer key goes offline at renewal, returns, then the steward withdraws the offer',
    'renewal fails without the key, succeeds on return and stops on withdrawal or expiry',
  ],
  [
    'private_custody',
    'a custodian holds all encrypted shards and a reader loses one shard',
    'the reader recovers the private file while the custodian sees only ciphertext',
  ],
  [
    'contribution_evidence',
    'the claimant supplies an explicit fulfilment for the station',
    'the station records the contribution as fulfilled',
  ],
] as const;
for (const [name, change, outcome] of cases) {
  When(change, { timeout: 3600000 }, function () {
    run(name);
    passed.set(this, name);
  });
  Then(outcome, function () {
    assert.equal(passed.get(this), name);
  });
}
