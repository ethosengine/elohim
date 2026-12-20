"""Execution-contract regressions. Process tests use real PID namespaces and ark."""
import datetime as dt
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import shift_ops as ops
import shift_runtime as runtime
import shift_state as state
import shift_supervisor as supervisor
import shift as launcher


def iso(seconds):
    return dt.datetime.fromtimestamp(seconds, dt.timezone.utc).isoformat()


class ShiftContainment(unittest.TestCase):
    def test_host_uses_fixed_launcher_and_keeps_workload_arguments_literal(self):
        with tempfile.TemporaryDirectory() as tmp:
            launcher = Path(tmp) / 'launch'
            launcher.touch()
            with patch.object(supervisor, 'SHIFT_LAUNCHER', launcher):
                command = supervisor.contained(['tool', '--mount-proc', 'a b'])
                self.assertEqual(command, ['setpriv', '--pdeathsig', 'KILL', str(launcher),
                                           '--shift-init-v2', str(os.getpid()), 'tool', '--mount-proc', 'a b'])
                # A present but unusable installation must fail, never retry without isolation.
                with self.assertRaises(PermissionError):
                    subprocess.run(command[3:], check=True)

    def test_unprovisioned_host_keeps_namespace_flags_and_pid_one(self):
        with patch.object(supervisor, 'SHIFT_LAUNCHER', Path('/dev/null/no-launcher')):
            command = supervisor.contained(['true'])
        self.assertEqual(command[:10], ['setpriv', '--pdeathsig', 'KILL', 'unshare', '--user',
                                        '--map-root-user', '--pid', '--fork', '--kill-child=KILL',
                                        '--mount-proc'])
        self.assertEqual(command[-2:], ['_init', 'true'])

    def test_lost_owner_prevents_dispatch_before_init_starts_work(self):
        from shift_init import namespace_init
        with subprocess.Popen(['true']) as owner:
            fd = os.pidfd_open(owner.pid)
            self.addCleanup(os.close, fd)
            owner.wait()
            with patch('shift_init.subprocess.Popen') as launch:
                self.assertEqual(namespace_init(['true'], (fd,)), 125)
                launch.assert_not_called()

    def test_installed_init_refuses_to_dispatch_outside_pid_one(self):
        with tempfile.TemporaryDirectory() as tmp:
            marker = Path(tmp) / 'ran'
            proc = subprocess.run([sys.executable, '-I', '-S', str(Path(__file__).with_name('shift_init.py')),
                                   'touch', str(marker)], text=True, capture_output=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn('requires PID 1', proc.stderr)
            self.assertFalse(marker.exists())


class ContractFixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='elohim-shift-test-')
        self.root = Path(self.temp.name)
        self.directory = state.home(self.root, 'test-shift')
        self.directory.mkdir(parents=True)
        subprocess.run(['git', 'init', '-q', str(self.root)], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '--allow-empty', '-qm', 'baseline'], check=True)
        (self.root / '.gitignore').write_text('.claude/\n')
        subprocess.run(['git', '-C', str(self.root), 'add', '.gitignore'], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'private state'], check=True)
        self.deadline = time.time() + 60
        grant = {'build': True, 'landing': False, 'source': 'test authorization', 'deadline': iso(self.deadline)}
        state.atomic(self.directory / 'authority.json', grant)
        state.atomic(self.directory / 'revocation.json', {'revoked': False})
        state.atomic(self.directory / 'objective.json', {'scope': {'paths': ['**']}, 'budget': {'iterations': 3}})
        self.contract = {
            'version': 1, 'id': 'test-shift', 'worktree': str(self.root), 'started_at': iso(time.time()-1),
            'deadline': iso(self.deadline), 'mode': 'rehearsal', 'baseline_revision': state.revision(self.root),
            'objective_sha256': state.digest(self.directory / 'objective.json'),
            'objective': state.read(self.directory / 'objective.json'), 'allowed_tools': ['Bash(pwd)'],
            'intent': 'intent-existing', 'commitment': 'promise-existing', 'scope_cid': 'scope-existing', 'habit': 'dataplane-convergence',
            'verification': ['elohim-storage'],
            'authority': {'path': '.claude/shifts/test-shift/authority.json',
                          'sha256': state.digest(self.directory / 'authority.json'),
                          'revocation': '.claude/shifts/test-shift/revocation.json'},
            'steps': [{'id': 'implement', 'kind': 'agent', 'prompt': 'fixture'}],
        }
        self.freeze()

    def freeze(self):
        state.atomic(self.directory / 'contract.json', self.contract)
        self.checkpoint = {'version': 1, 'contract_sha256': state.digest(self.directory / 'contract.json'),
                           'last_wall': time.time()-0.1, 'runtime': 'codex', 'phase': 'ready', 'runs': []}
        state.atomic(self.directory / 'checkpoint.json', self.checkpoint)

    def tearDown(self):
        self.temp.cleanup()

    def test_original_scope_survives_checkpoint_and_runtime_switch(self):
        state.checkpoint(self.directory, runtime='claude')
        contract, checkpoint = state.load(self.directory)
        self.assertEqual(contract['scope_cid'], 'scope-existing')
        self.assertEqual(checkpoint['runtime'], 'claude')

    def test_missing_corrupt_or_changed_execution_authority_refuses(self):
        for path in ['checkpoint.json', 'contract.json', 'objective.json', 'authority.json', 'revocation.json']:
            with self.subTest(path=path):
                target = self.directory / path
                original = target.read_bytes()
                target.write_text('{broken')
                with self.assertRaises((state.Refused, KeyError)):
                    state.load(self.directory)
                target.write_bytes(original)
        grant = state.read(self.directory / 'authority.json')
        grant['build'] = False
        state.atomic(self.directory / 'authority.json', grant)
        with self.assertRaisesRegex(state.Refused, 'authorization.*changed'):
            state.load(self.directory)

    def test_stop_and_revocation_are_not_cleared_by_recovery(self):
        state.atomic(self.directory / 'revocation.json', {'revoked': True})
        with self.assertRaisesRegex(state.Refused, 'revoked'):
            state.load(self.directory)
        state.atomic(self.directory / 'revocation.json', {'revoked': False})
        state.atomic(self.directory / 'stop.json', {'reason': 'operator'})
        with self.assertRaisesRegex(state.Refused, 'stop marker'):
            state.checkpoint(self.directory, phase='running')

    def test_deadline_and_clock_regression_refuse(self):
        with self.assertRaisesRegex(state.Refused, 'deadline expired'):
            state.check_clock(self.contract, self.checkpoint, self.deadline + 1)
        with self.assertRaisesRegex(state.Refused, 'clock regression'):
            state.check_clock(self.contract, self.checkpoint, self.checkpoint['last_wall'] - 1)

    def test_publication_requires_separate_original_authority(self):
        with self.assertRaisesRegex(state.Refused, 'landing/push'):
            state.authority(self.directory, self.contract, self.checkpoint, publication=True)

    def test_exclusive_ownership_and_receipt_immutability(self):
        with state.lock(self.directory / 'execution.lock'):
            with self.assertRaisesRegex(state.Refused, 'already owned'):
                with state.lock(self.directory / 'execution.lock', blocking=False):
                    pass
        target = self.directory / 'fulfillment.json'
        state.atomic(target, {'original': True}, exclusive=True)
        original = target.read_bytes()
        with self.assertRaises(FileExistsError):
            state.atomic(target, {'original': False}, exclusive=True)
        self.assertEqual(target.read_bytes(), original)

    def test_stale_process_incarnation_never_signals(self):
        current = state.incarnation(os.getpid())
        current['start'] = 'impossible'
        self.assertFalse(state.signal_handle(current, signal.SIGKILL))

    def test_split_socket_frame_is_received_as_one_message(self):
        import socket
        import threading
        left, right = socket.socketpair()
        def send():
            with left:
                left.sendall(b'{"token":')
                time.sleep(.02)
                left.sendall(b'"abc"}\n')
        thread = threading.Thread(target=send)
        thread.start()
        with right:
            self.assertEqual(supervisor.read_message(right), {'token': 'abc'})
        thread.join()

    def test_only_unstaged_pinned_observers_can_coexist_with_clean_source(self):
        path = self.root / 'observer.json'
        path.write_text('{}')
        subprocess.run(['git', '-C', str(self.root), 'add', 'observer.json'], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'observer fixture'], check=True)
        path.write_text('{"next":1}')
        self.contract['observer_paths'] = ['observer.json']
        self.assertTrue(ops.clean(self.root, self.contract))
        self.assertNotIn('observer.json', ops.scoped_changes(self.contract))
        subprocess.run(['git', '-C', str(self.root), 'add', 'observer.json'], check=True)
        self.assertFalse(ops.clean(self.root, self.contract))
        with self.assertRaisesRegex(state.Refused, 'observer state is staged'):
            ops.scoped_changes(self.contract)

    def test_canary_requires_successful_tool_and_terminal_runtime_evidence(self):
        log = self.directory / 'canary.jsonl'
        for name in ['codex', 'claude']:
            terminal = {'type': 'turn.completed'} if name == 'codex' else {'type': 'result', 'is_error': False, 'result': 'SHIFT_CANARY_OK'}
            log.write_text(json.dumps(terminal)+'\n')
            self.assertTrue(runtime.completed(name, log))
            self.assertFalse(runtime.completed(name, log, canary_root=self.root))
            log.write_text('{"type":"turn.started"}\n')
            self.assertFalse(runtime.completed(name, log))

    def test_saved_session_recovers_before_checkpoint_for_both_adapters(self):
        session = '11111111-1111-4111-8111-111111111111'
        for name in ['codex', 'claude']:
            with self.subTest(runtime=name):
                operation = ops.op_dir(self.directory, self.contract['steps'][0])
                if operation.exists():
                    import shutil
                    shutil.rmtree(operation)
                self.checkpoint['runtime'] = name
                pending = ops.prepare(self.directory, self.contract, self.checkpoint, self.contract['steps'][0])
                # Real runtimes write their session id before doing work. No checkpoint is updated here.
                event = {'type': 'thread.started', 'thread_id': session} if name == 'codex' else {'type': 'system', 'session_id': pending['session']}
                (operation / pending['log']).write_text(json.dumps(event)+'\n{"partial')
                state.atomic(operation / 'dispatch-1.json', {'started': True})
                resumed = ops.prepare(self.directory, self.contract, self.checkpoint, self.contract['steps'][0])
                expected = session if name == 'codex' else pending['session']
                self.assertEqual(resumed['resume_session'], expected)
                argv = runtime.command(name, session=expected)
                self.assertIn(expected, argv)
                self.assertNotIn('--last', argv)
                self.assertNotIn('--continue', argv)
                self.assertFalse(any('bypass' in arg or 'skip-permissions' in arg for arg in argv))

    def test_runtime_switch_uses_new_conversation_same_task(self):
        step = self.contract['steps'][0]
        pending = ops.prepare(self.directory, self.contract, self.checkpoint, step)
        operation = ops.op_dir(self.directory, step)
        (operation / pending['log']).write_text(json.dumps({'type': 'thread.started', 'thread_id': '11111111-1111-4111-8111-111111111111'}))
        state.atomic(operation / 'dispatch-1.json', {'started': True})
        self.checkpoint['runtime'] = 'claude'
        switched = ops.prepare(self.directory, self.contract, self.checkpoint, step)
        self.assertIsNone(switched['resume_session'])
        self.assertIsNotNone(switched['session'])
        self.assertEqual(self.contract['scope_cid'], 'scope-existing')

    def test_uncertain_dispatch_without_session_is_not_repeated(self):
        step = self.contract['steps'][0]
        ops.prepare(self.directory, self.contract, self.checkpoint, step)
        state.atomic(ops.op_dir(self.directory, step) / 'dispatch-1.json', {'started': True})
        with self.assertRaisesRegex(state.Refused, 'uncertain'):
            ops.prepare(self.directory, self.contract, self.checkpoint, step)

    def test_arbitrary_command_is_not_replayed_after_unknown_side_effect(self):
        step = {'id': 'measure', 'kind': 'measure', 'argv': ['true']}
        ops.prepare(self.directory, self.contract, self.checkpoint, step)
        state.atomic(ops.op_dir(self.directory, step) / 'dispatch-1.json', {'started': True})
        with self.assertRaisesRegex(state.Refused, 'unresolved side effect'):
            ops.prepare(self.directory, self.contract, self.checkpoint, step)

    def test_controller_death_before_dispatch_does_not_resume_nonexistent_session(self):
        for name in ['codex', 'claude']:
            step = {'id': f'prepared-{name}', 'kind': 'agent', 'prompt': 'fixture'}
            self.checkpoint['runtime'] = name
            first = ops.prepare(self.directory, self.contract, self.checkpoint, step)
            second = ops.prepare(self.directory, self.contract, self.checkpoint, step)
            self.assertEqual(second, first)
            self.assertIsNone(second['resume_session'])

    def test_superseded_acceptance_cannot_authorize_an_old_revision(self):
        status_dir = self.root / '.eprfs/status'
        status_dir.mkdir(parents=True)
        for name, revision in [('old', 'revision-a'), ('new', 'revision-b')]:
            state.atomic(self.directory / f'{name}.json', {'intent': self.contract['intent'], 'revision': revision})
        rows = [
            {'cid': 'old', 'record': {'classifiedAs': ['verdict:approved', 'report-path:.claude/shifts/test-shift/old.json']}},
            {'cid': 'new', 'record': {'classifiedAs': ['verdict:approved', 'supersedes:old', 'report-path:.claude/shifts/test-shift/new.json']}},
        ]
        (status_dir / 'flows.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in rows))
        native = ({}, {'acceptance': 'accepted', 'issues': [], 'acceptance_records': ['old', 'new']})
        with patch.object(state, 'native_context', return_value=native):
            with self.assertRaisesRegex(state.Refused, 'exact delivered revision'):
                state.require_acceptance(self.contract, 'revision-a')
            state.require_acceptance(self.contract, 'revision-b')

    def test_a_linked_worktree_reads_acceptance_from_the_main_checkouts_flow_store(self):
        # Placement design 2026-11-23 §2.3: one flow store per repository on a device. The shift
        # runs in a linked worktree; its acceptance records live in the main checkout's store.
        linked = Path(self.temp.name + '-linked')
        subprocess.run(['git', '-C', str(self.root), 'worktree', 'add', '-q', '--detach', str(linked)], check=True)
        self.addCleanup(lambda: subprocess.run(['rm', '-rf', str(linked)], check=False))
        home = state.home(linked, 'test-shift')
        home.mkdir(parents=True)
        state.atomic(home / 'accepted.json', {'intent': self.contract['intent'], 'revision': 'revision-a'})
        status_dir = self.root / '.eprfs/status'
        status_dir.mkdir(parents=True)
        (status_dir / 'flows.jsonl').write_text(json.dumps({'cid': 'accepted', 'record': {
            'classifiedAs': ['verdict:approved', 'report-path:.claude/shifts/test-shift/accepted.json']}}) + '\n')
        self.assertFalse((linked / '.eprfs/status/flows.jsonl').exists())
        self.assertEqual(state.flow_log(linked), (status_dir / 'flows.jsonl').resolve())
        contract = {**self.contract, 'worktree': str(linked)}
        native = ({}, {'acceptance': 'accepted', 'issues': [], 'acceptance_records': ['accepted']})
        with patch.object(state, 'native_context', return_value=native):
            state.require_acceptance(contract, 'revision-a')
        # A worktree's own stranded log is never read in the device store's place.
        (linked / '.eprfs/status').mkdir(parents=True)
        (linked / '.eprfs/status/flows.jsonl').write_text('')
        with patch.object(state, 'native_context', return_value=native):
            state.require_acceptance(contract, 'revision-a')

    def test_the_flow_log_is_the_one_path_admitted_outside_the_worktree(self):
        self.assertEqual(state.flow_log(self.root), (self.root / '.eprfs/status/flows.jsonl').resolve())
        with self.assertRaisesRegex(state.Refused, 'escapes owning worktree'):
            state.under(self.root, '../outside')

    def test_a_symlinked_flow_store_directory_refuses(self):
        elsewhere = Path(self.temp.name + '-elsewhere')
        (elsewhere / 'status').mkdir(parents=True)
        self.addCleanup(lambda: subprocess.run(['rm', '-rf', str(elsewhere)], check=False))
        for relative, target in (('.eprfs', elsewhere), ('.eprfs/status', elsewhere / 'status')):
            with self.subTest(relative=relative):
                link = self.root / relative
                link.parent.mkdir(parents=True, exist_ok=True)
                link.symlink_to(target)
                try:
                    with self.assertRaisesRegex(state.Refused, 'is a symlink'):
                        state.flow_log(self.root)
                finally:
                    link.unlink()

    def test_an_unterminated_last_line_is_not_read(self):
        status_dir = self.root / '.eprfs/status'
        status_dir.mkdir(parents=True)
        whole = json.dumps({'cid': 'whole', 'record': {}})
        (status_dir / 'flows.jsonl').write_text(whole + '\n' + '{"cid": "partial", "rec')
        self.assertEqual([row['cid'] for row in state.flow_rows(self.root)], ['whole'])

    def test_current_native_acceptance_is_required_despite_checkpoint_done(self):
        for verdict in ['acceptance-unestablished', 'revalidation-required', 'contested', 'changes-requested']:
            with self.subTest(verdict=verdict), patch.object(state, 'native_context', return_value=({}, {'acceptance': verdict, 'issues': []})):
                with self.assertRaisesRegex(state.Refused, 'current native acceptance'):
                    state.require_acceptance(self.contract, state.revision(self.root))

    def test_missing_gate_or_household_receipt_cannot_be_accepted(self):
        with patch.object(ops, 'require_acceptance', return_value={}):
            with self.assertRaisesRegex(state.Refused, 'gate receipts'):
                ops.require_delivery_evidence(self.directory, self.contract, state.revision(self.root))

    def test_evidence_changed_after_measurement_refuses(self):
        operation = ops.op_dir(self.directory, self.contract['steps'][0])
        operation.mkdir(parents=True)
        evidence = operation / 'stdout.log'
        evidence.write_text('passed')
        state.atomic(operation / 'receipt.json', {'operation': 'implement',
                     'contract_sha256': state.digest(self.directory / 'contract.json'),
                     'evidence': [{'path': str(evidence.relative_to(self.root)), 'sha256': state.digest(evidence)}]})
        self.assertEqual(len(ops.receipts(self.directory, self.contract)), 1)
        evidence.write_text('failed')
        with self.assertRaisesRegex(state.Refused, 'changed receipt evidence'):
            ops.receipts(self.directory, self.contract)

    def local_delivery_evidence(self):
        # Private native records are excluded just as in an actual checkout.
        (self.root / '.gitignore').write_text('.claude/\n.eprfs/\n')
        subprocess.run(['git', '-C', str(self.root), 'add', '.gitignore'], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'native store'], check=True)
        delivered = state.revision(self.root)
        self.contract['mode'] = 'local-delivery'
        self.contract['steps'] = [
            {'id': 'owner-gate', 'kind': 'gate', 'project': 'elohim-storage'},
            {'id': 'measure-a', 'kind': 'measure', 'objective': True, 'readonly': True},
            {'id': 'measure-b', 'kind': 'measure', 'objective': True, 'readonly': True},
        ]
        self.contract['objective']['target'] = {'predicate': '==', 'value': 1,
                                                'stability': {'consecutive': 2}}
        state.atomic(self.directory / 'objective.json', self.contract['objective'])
        self.contract['objective_sha256'] = state.digest(self.directory / 'objective.json')
        self.freeze()
        for offset, step in enumerate(self.contract['steps']):
            receipt = {'operation': step['id'], 'kind': step['kind'], 'project': step.get('project'),
                       'contract_sha256': state.digest(self.directory / 'contract.json'),
                       'attempt': 1, 'exit': 0, 'revision': delivered, 'clean': True,
                       'finished': time.time() + offset, 'evidence': []}
            if step['kind'] == 'measure':
                receipt.update(objective=True, measurement=1)
            state.atomic(ops.op_dir(self.directory, step) / 'receipt-1.json', receipt)
        state.atomic(self.directory / 'accepted.json', {'intent': self.contract['intent'], 'revision': delivered})
        native = self.root / '.eprfs/status'
        native.mkdir(parents=True)
        (native / 'flows.jsonl').write_text(json.dumps({'cid': 'accepted', 'record': {
            'classifiedAs': ['verdict:approved', 'report-path:.claude/shifts/test-shift/accepted.json']}})+'\n')
        return delivered, ({}, {'acceptance': 'accepted', 'issues': [], 'acceptance_records': ['accepted']})

    def test_local_delivery_completes_without_fleet_and_resume_revalidates_acceptance(self):
        delivered, native = self.local_delivery_evidence()
        with patch.object(state, 'native_context', return_value=native):
            phase = ops.require_completion(self.directory, self.contract, delivered)
            self.assertEqual(phase, 'local-complete')
            state.checkpoint(self.directory, phase=phase)
            self.assertEqual(launcher.resume(self.directory)['phase'], 'local-complete')
        rejected = ({}, {'acceptance': 'contested', 'issues': []})
        with patch.object(state, 'native_context', return_value=rejected):
            with self.assertRaisesRegex(state.Refused, 'current native acceptance'):
                launcher.resume(self.directory)

    def test_local_delivery_requires_current_clean_revision_and_pinned_acceptance(self):
        delivered, native = self.local_delivery_evidence()
        with patch.object(state, 'native_context', return_value=native):
            (self.root / 'uncommitted').write_text('later source')
            with self.assertRaisesRegex(state.Refused, 'exact clean committed revision'):
                ops.require_completion(self.directory, self.contract, delivered)
            (self.root / 'uncommitted').unlink()
            with self.assertRaisesRegex(state.Refused, 'exact clean committed revision'):
                ops.require_completion(self.directory, self.contract, 'another-revision')
            report = self.directory / 'accepted.json'
            state.atomic(report, {'intent': self.contract['intent'], 'revision': 'earlier-revision'})
            with self.assertRaisesRegex(state.Refused, 'exact delivered revision'):
                ops.require_completion(self.directory, self.contract, delivered)

    def test_local_delivery_requires_owner_gates_and_consecutive_current_measurements(self):
        delivered, native = self.local_delivery_evidence()
        with patch.object(state, 'native_context', return_value=native):
            for name, field, value, message in [
                    ('owner-gate', 'revision', 'old', 'gate receipts'),
                    ('owner-gate', 'clean', False, 'gate receipts'),
                    ('owner-gate', 'exit', 1, 'gate receipts'),
                    ('measure-b', 'revision', 'old', 'consecutive measurements'),
                    ('measure-b', 'measurement', 0, 'consecutive measurements'),
                    ('measure-b', 'exit', 1, 'consecutive measurements')]:
                with self.subTest(name=name, field=field):
                    path = self.directory / 'operations' / name / 'receipt-1.json'
                    original = path.read_bytes()
                    receipt = state.read(path)
                    receipt[field] = value
                    state.atomic(path, receipt)
                    with self.assertRaisesRegex(state.Refused, message):
                        ops.require_completion(self.directory, self.contract, delivered)
                    path.write_bytes(original)
            gate = self.directory / 'operations/owner-gate/receipt-1.json'
            gate.unlink()
            with self.assertRaisesRegex(state.Refused, 'gate receipts'):
                ops.require_completion(self.directory, self.contract, delivered)

    def test_local_delivery_refuses_dirty_source_beneath_a_pinned_gitlink(self):
        source = self.directory / 'dependency-source'
        subprocess.run(['git', 'init', '-q', str(source)], check=True)
        (source / 'code.txt').write_text('accepted source')
        subprocess.run(['git', '-C', str(source), 'add', 'code.txt'], check=True)
        subprocess.run(['git', '-C', str(source), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'dependency'], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'protocol.file.allow=always',
                        'submodule', 'add', '-q', str(source), 'dependency'], check=True)
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=Fixture', '-c',
                        'user.email=fixture@example.invalid', 'commit', '-qm', 'pinned dependency'], check=True)
        delivered, native = self.local_delivery_evidence()
        with patch.object(state, 'native_context', return_value=native):
            self.assertEqual(ops.require_completion(self.directory, self.contract, delivered), 'local-complete')
            (self.root / 'dependency/code.txt').write_text('uncommitted dependency source')
            # Preserve the existing operational dirty-submodule allowance elsewhere.
            self.assertTrue(ops.clean(self.root, self.contract))
            with self.assertRaisesRegex(state.Refused, 'exact clean committed revision'):
                ops.require_completion(self.directory, self.contract, delivered)

    def test_local_mode_cannot_claim_publication_or_silently_weaken_delivery(self):
        delivered, native = self.local_delivery_evidence()
        with patch.object(state, 'native_context', return_value=native):
            with self.assertRaisesRegex(state.Refused, 'cannot establish publication'):
                ops.require_delivery_evidence(self.directory, self.contract, delivered, published=True)
            with patch.object(ops, 'receipts', return_value=[{'kind': 'gate', 'exit': 0, 'clean': True,
                                                           'revision': delivered, 'project': 'elohim-storage'}]):
                with self.assertRaisesRegex(state.Refused, 'household receipt'):
                    ops.require_completion(self.directory, {**self.contract, 'mode': 'delivery'}, delivered)

    def test_local_mode_refuses_forbidden_steps_on_recovery_and_dispatch(self):
        self.contract['mode'] = 'local-delivery'
        for kind in ['household', 'lifecycle', 'land', 'push', 'ci']:
            step = {'id': 'forbidden', 'kind': kind, 'argv': ['true']}
            with self.subTest(kind=kind):
                self.contract['steps'] = [step]
                self.freeze()
                with self.assertRaisesRegex(state.Refused, 'cannot publish or touch'):
                    state.load(self.directory)
                self.contract['steps'] = [{'id': 'local', 'kind': 'agent', 'prompt': 'fixture'}]
                self.freeze()
                with self.assertRaisesRegex(state.Refused, 'cannot publish or touch'):
                    ops.prepare(self.directory, self.contract, self.checkpoint, step)
                with self.assertRaisesRegex(state.Refused, 'cannot publish or touch'):
                    ops.host_argv(self.directory, self.contract, self.checkpoint, step)

    def test_missing_unknown_or_mismatched_mode_cannot_resume_as_complete(self):
        for mode in [None, '', 'skip-evidence', [], {}]:
            with self.subTest(mode=mode):
                self.contract['mode'] = mode
                self.freeze()
                with self.assertRaisesRegex(state.Refused, 'declare delivery'):
                    state.load(self.directory)
        self.contract.pop('mode')
        self.freeze()
        with self.assertRaisesRegex(state.Refused, 'declare delivery'):
            state.load(self.directory)
        self.contract['mode'] = 'local-delivery'
        self.freeze()
        checkpoint = state.read(self.directory / 'checkpoint.json')
        checkpoint['phase'] = 'complete'
        state.atomic(self.directory / 'checkpoint.json', checkpoint)
        with self.assertRaisesRegex(state.Refused, 'differs from frozen delivery mode'):
            launcher.resume(self.directory)


if __name__ == '__main__':
    unittest.main()
