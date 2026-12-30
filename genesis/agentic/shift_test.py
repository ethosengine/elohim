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

    def test_permission_notice_is_neither_a_tool_result_nor_a_terminal_event(self):
        log = self.directory / 'denial.jsonl'
        notice = {'type': 'system', 'subtype': 'permission_denied', 'message': 'SHIFT_CANARY_OK'}
        result = {'type': 'result', 'is_error': False, 'result': 'SHIFT_CANARY_OK'}
        call = {'type': 'tool_use', 'name': 'Bash', 'id': 'pwd-1', 'input': {'command': 'pwd'}}
        reply = {'type': 'tool_result', 'tool_use_id': 'pwd-1', 'content': str(self.root)}
        def record(*events):
            log.write_text(''.join(json.dumps(event) + '\n' for event in events))
        record(notice)
        self.assertFalse(runtime.completed('claude', log))
        record(notice, result)
        self.assertTrue(runtime.completed('claude', log))
        self.assertFalse(runtime.completed('claude', log, canary_root=self.root))
        record(notice, dict(result, is_error=True))
        self.assertFalse(runtime.completed('claude', log))
        record({'message': {'content': [call]}}, notice, {'message': {'content': [reply]}}, result)
        self.assertTrue(runtime.completed('claude', log, canary_root=self.root))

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


class LauncherDied(BaseException):
    """A launcher killed between a step's end and its drain."""


class NoteRelay(unittest.TestCase):
    """Contract flow-note-relay@1: a sandboxed agent step's `epr flow note` reaches the device
    store through the launcher, which records each deferred request after the step."""

    AGENT = '''import json,os,sys,uuid
from pathlib import Path
args=sys.argv[1:]; name=Path(sys.argv[0]).name
session=args[args.index('resume')+1] if 'resume' in args else (args[args.index('--resume')+1] if '--resume' in args else (args[args.index('--session-id')+1] if '--session-id' in args else str(uuid.uuid4())))
print(json.dumps({'type':'thread.started','thread_id':session} if name=='codex' else {'type':'system','session_id':session}),flush=True)
sys.stdin.read()
relay=os.environ.get('EPR_FLOW_NOTE_RELAY')
Path(os.environ['RELAY_SEEN']).write_text(json.dumps({'relay':relay,'cwd':os.getcwd()}))
only=os.environ.get('RELAY_ONLY_ATTEMPT')
for i,request in enumerate(json.loads(os.environ.get('RELAY_REQUESTS','[]')) if only in (None,os.environ['SHIFT_ATTEMPT']) else []):
 request['session']=session if request.get('session')=='SELF' else request.get('session')
 Path(relay,'%020d-1.json'%i).write_text(json.dumps(request))
print(json.dumps({'type':'turn.completed'} if name=='codex' else {'type':'result','session_id':session,'is_error':False}),flush=True)
sys.exit(int(os.environ.get('RELAY_AGENT_EXIT','0')))
'''
    EPR = '''import json,os,sys
from pathlib import Path
with open(os.environ['RELAY_EPR_LOG'],'a') as log:
 log.write(json.dumps({'argv':sys.argv[1:],'cwd':os.getcwd(),'relay':os.environ.get('EPR_FLOW_NOTE_RELAY')})+'\\n')
if sys.argv[1:3]!=['flow','note']:
 sys.exit(2)
if os.environ.get('RELAY_EPR_FAIL'):
 print('epr flow: refused', file=sys.stderr); sys.exit(1)
print(json.dumps({'record_cid':'bafyfixturenote','appended':True}))
'''

    def setUp(self):
        self.fixture = ContractFixture(methodName='runTest')
        self.fixture.setUp()
        self.addCleanup(self.fixture.tearDown)
        self.root, self.directory, self.contract = self.fixture.root, self.fixture.directory, self.fixture.contract
        self.bin = self.directory / 'bin'
        self.bin.mkdir()
        for name, source in [('codex', self.AGENT), ('claude', self.AGENT), ('epr', self.EPR)]:
            path = self.bin / name
            path.write_text(f'#!{sys.executable}\n' + source)
            path.chmod(0o700)
        self.seen = self.directory / 'seen.json'
        self.epr_log = self.directory / 'epr.jsonl'
        self.enterContext(patch.dict(os.environ, PATH=str(self.bin) + os.pathsep + os.environ['PATH'],
                                     RELAY_SEEN=str(self.seen), RELAY_EPR_LOG=str(self.epr_log)))
        os.environ.pop('EPR_FLOW_NOTE_RELAY', None)
        os.environ.pop('RELAY_EPR_FAIL', None)

    def request(self, **changes):
        value = {'contract': 'flow-note-relay@1',
                 'args': ['--on', 'agents-arrive-briefed/One-note-store', '--kind', 'observation',
                          '--reason', 'RELAY-PROBE fixture'],
                 'session': 'codex-1-2', 'worktree': str(self.root), 'requestedAt': '2026-12-20T00:00:00Z'}
        value.update(changes)
        return value

    def run_agent(self, requests, runtime='codex', agent_exit=0):
        self.fixture.checkpoint['runtime'] = runtime
        state.atomic(self.directory / 'checkpoint.json', self.fixture.checkpoint)
        step = self.contract['steps'][0]
        with patch.dict(os.environ, RELAY_REQUESTS=json.dumps(requests), RELAY_AGENT_EXIT=str(agent_exit)):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            ops.execute(self.directory, step['id'])
        operation = self.directory / 'operations' / step['id']
        return operation, pending, state.read(operation / 'receipt.json')

    def test_planning_author_receipt_binds_exact_session_and_reader_stays_isolated(self):
        self.contract.update(mode='local-delivery', planning={'reader': 'blind', 'replay': 'again'})
        commit = {'id': 'commit', 'kind': 'commit', 'message': 'scoped repair'}
        reader = {'id': 'blind', 'kind': 'agent', 'readonly': True, 'prompt': 'inspect'}
        self.contract['steps'].extend([commit, reader, {'kind': 'native', 'id': 'finish',
            'argv': ['epr', 'flow', 'fulfill', '--session', self.THREAD]}])
        self.fixture.freeze()
        _, pending, receipt = self.run_agent([])
        self.assertEqual(pending['resume_session'], self.THREAD)
        self.assertEqual(receipt['runtime'], 'codex')
        self.assertEqual(receipt['session'], self.THREAD)
        ops.shift_planning.check_writers(self.directory, self.contract)
        ops.prepare(self.directory, self.contract, self.fixture.checkpoint, commit)
        with patch.object(ops.shift_planning, 'projection', return_value={}):
            ops.execute(self.directory, commit['id'])
        saved, = ops.receipt_history(self.directory, self.contract, commit)
        self.assertTrue(saved['unchanged'])
        self.assertEqual(saved['revision'], self.contract['baseline_revision'])
        read = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, reader)
        self.assertEqual(read['runtime'], 'claude')
        self.assertIsNone(read['resume_session'])
        self.assertNotEqual(read['session'], self.THREAD)
        self.assertEqual(self.fixture.checkpoint['runtime'], 'codex')

    def crash_before_drain(self, requests):
        """The step ends and leaves its requests; the launcher dies before it drains them."""
        self.fixture.checkpoint['runtime'] = 'codex'
        state.atomic(self.directory / 'checkpoint.json', self.fixture.checkpoint)
        step = self.contract['steps'][0]
        with patch.dict(os.environ, RELAY_REQUESTS=json.dumps(requests), RELAY_ONLY_ATTEMPT='1'):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            with patch.object(ops, 'drain_note_relay', side_effect=LauncherDied), \
                    self.assertRaises(LauncherDied):
                ops.execute(self.directory, step['id'])
        operation = self.directory / 'operations' / step['id']
        self.assertFalse((operation / 'receipt.json').exists(), 'the crash left no receipt')
        return operation, operation / f"note-relay-{pending['attempt']}"

    def recover(self):
        """The real recovery path: select, prepare the next attempt, execute it."""
        step = ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        self.assertEqual(step['id'], 'implement')
        with patch.dict(os.environ, RELAY_ONLY_ATTEMPT='1'):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            ops.execute(self.directory, step['id'])
        operation = self.directory / 'operations' / step['id']
        return pending, state.read(operation / 'receipt.json')

    def next_attempt(self, requests=()):
        """The ordinary retry path after a finished attempt: select, prepare, execute."""
        step = ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        self.assertEqual(step['id'], 'implement')
        with patch.dict(os.environ, RELAY_REQUESTS=json.dumps(list(requests))):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            ops.execute(self.directory, step['id'])
        return pending, ops.receipt_history(self.directory, self.contract, step)[-1]

    def budget(self, iterations):
        objective = {'scope': {'paths': ['**']}, 'budget': {'iterations': iterations}}
        state.atomic(self.directory / 'objective.json', objective)
        self.contract.update(objective=objective, objective_sha256=state.digest(self.directory / 'objective.json'))
        self.fixture.freeze()

    def relay(self, name):
        """A relay directory where the launcher makes one: inside the step's operation directory."""
        relay = self.directory / 'operations' / 'implement' / f'note-relay-{name}'
        relay.mkdir(parents=True)
        return relay

    THREAD = '0199a1b2-0000-7000-8000-000000000001'

    def drain(self, relay, runtime='codex', expected=None, observed=THREAD, **options):
        return ops.drain_note_relay(self.contract, relay.parent, relay, runtime=runtime,
                                    expected=expected, observed=observed, **options)

    def check(self, request, runtime='codex', expected=None, observed=THREAD):
        return ops.check_note_request(self.contract, request, runtime=runtime, expected=expected, observed=observed)

    def epr_calls(self):
        if not self.epr_log.exists():
            return []
        return [json.loads(line) for line in self.epr_log.read_text().splitlines()]

    def assert_empty_relay(self, runtime):
        operation, pending, receipt = self.run_agent([], runtime=runtime)
        seen = json.loads(self.seen.read_text())
        relay = operation / f"note-relay-{pending['attempt']}"
        self.assertEqual(seen['relay'], str(relay))
        self.assertTrue(relay.is_dir())
        self.assertTrue(relay.resolve().is_relative_to(self.root.resolve()))
        self.assertEqual(list(relay.iterdir()), [])
        self.assertEqual(receipt['exit'], 0)
        self.assertEqual(self.epr_calls(), [], 'nothing to relay runs nothing')

    def test_a_codex_step_gets_an_empty_relay_inside_its_operation(self):
        self.assert_empty_relay('codex')

    def test_a_claude_step_gets_the_relay_too(self):
        self.assert_empty_relay('claude')

    def test_a_deferred_note_is_recorded_after_the_step_and_kept_in_the_receipt(self):
        operation, pending, receipt = self.run_agent([self.request()])
        calls = self.epr_calls()
        self.assertEqual(len(calls), 1)
        # The request said codex-1-2; the note is recorded under the thread the launcher observed.
        thread = ops.session_from('codex', operation / pending['log'])
        self.assertTrue(thread)
        self.assertEqual(calls[0]['argv'], ['flow', 'note', *self.request()['args'],
                                            '--session', thread, '--json'])
        self.assertNotIn('codex-1-2', calls[0]['argv'])
        self.assertEqual(Path(calls[0]['cwd']).resolve(), self.root.resolve())
        self.assertIsNone(calls[0]['relay'], 'the launcher runs the real verb outside the relay')
        self.assertEqual(receipt['exit'], 0, receipt)
        relay = operation / f"note-relay-{pending['attempt']}"
        request, outcome = relay / f'{0:020d}-1.json', relay / f'{0:020d}-1.outcome.json'
        paths = [row['path'] for row in receipt['evidence']]
        self.assertIn(str(request.relative_to(self.root)), paths)
        self.assertIn(str(outcome.relative_to(self.root)), paths)
        recorded = state.read(outcome)
        self.assertEqual((recorded['exit'], recorded['record_cid']), (0, 'bafyfixturenote'))
        # The evidence is digest-bound like any other receipt evidence.
        ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])

    def test_requests_drain_in_name_order_even_after_a_failed_step(self):
        first = self.request(args=['--on', 'a', '--kind', 'observation', '--reason', 'first'])
        second = self.request(args=['--on', 'b', '--kind', 'observation', '--reason', 'second'])
        _, _, receipt = self.run_agent([first, second], agent_exit=3)
        self.assertEqual([call['argv'][3] for call in self.epr_calls()], ['a', 'b'])
        self.assertEqual(receipt['exit'], 3, 'a failed step keeps its own exit')

    def test_a_request_that_fails_a_check_runs_nothing_and_refuses_the_operation(self):
        _, _, receipt = self.run_agent([self.request(worktree='/elsewhere')])
        self.assertEqual(self.epr_calls(), [], 'a refused request never runs epr')
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn(f'note relay request {0:020d}-1.json', receipt['refusal'])
        self.assertIn("not this contract's worktree", receipt['refusal'])
        cases = {
            'contract': self.request(contract='flow-note-relay@0'),
            'session': self.request(session=''),
            'unreadable': '{broken',
        }
        for name, bad in cases.items():
            with self.subTest(case=name):
                relay = self.relay(name)
                (relay / 'r.json').write_text(bad if isinstance(bad, str) else json.dumps(bad))
                sources, refusal = self.drain(relay)
                self.assertIn('note relay request r.json', refusal)
                self.assertEqual([p.name for p in sources], ['r.json', 'r.outcome.json'])
                self.assertIsNone(state.read(relay / 'r.outcome.json')['exit'])
        self.assertEqual(self.epr_calls(), [])

    def test_a_relayed_request_asks_only_for_a_finding_or_a_correction(self):
        note = ['--on', 'a', '--kind', 'observation', '--reason', 'why']
        cases = {
            'ruling kind': ['--on', 'a', '--kind', 'ruling', '--reason', 'why'],
            'verdict kind': ['--on', 'a', '--kind', 'verdict', '--reason', 'why', '--verdict', 'approved'],
            'acceptance': [*note, '--purpose', 'acceptance', '--appointment', 'bafyappointment'],
            'bind actor': [*note, '--bind-actor', 'bafyclaim'],
            'wording': [*note, '--wording', 'w'],
            'session in args': [*note, '--session', 'another-session'],
            'as': [*note, '--as', 'human:matthew'],
            'report': [*note, '--report', '/etc/passwd'],
            'root': ['--root', '/elsewhere', *note],
            'json': [*note, '--json'],
            'measure': ['--kind', 'observation', '--measure', 'm@1', '--subject', '.', '--value', '1', '--reason', 'r'],
            'flag=value': ['--on=a', '--kind', 'observation', '--reason', 'why'],
            'unknown flag': [*note, '--dated-by', 'HEAD'],
            'duplicate flag': [*note, '--on', 'b'],
            'positional': [*note, 'extra'],
            'missing reason': ['--on', 'a', '--kind', 'observation'],
            'missing value': ['--on', 'a', '--kind', 'observation', '--reason'],
            'closes': [*note, '--closes', 'bafyold'],
            'closes alone': ['--closes', 'bafyold', '--on', 'a', '--kind', 'correction', '--reason', 'why'],
            'flag as target': ['--on', '--root', '--kind', 'observation', '--reason', 'why'],
            'flag as kind': ['--on', 'a', '--kind', '--json', '--reason', 'why'],
            'flag as reason': ['--on', 'a', '--kind', 'observation', '--reason', '--root'],
        }
        for name, args in cases.items():
            with self.subTest(case=name):
                relay = self.relay(name.replace(' ', '-').replace('=', '-'))
                (relay / 'r.json').write_text(json.dumps(self.request(args=args)))
                sources, refusal = self.drain(relay)
                self.assertIn('note relay request r.json', refusal or '')
                self.assertEqual(self.epr_calls(), [], f'{name}: nothing runs')
                with self.assertRaises(state.Refused):
                    self.check(self.request(args=args))
        argv = self.check(self.request(args=['--reason', 'why', '--kind', 'correction', '--on', 'docs/a.md']))
        self.assertEqual(argv, ['epr', 'flow', 'note', '--on', 'docs/a.md', '--kind', 'correction', '--reason', 'why',
                                '--session', self.THREAD, '--json'],
                         'the launcher builds the argv itself, in its own order')

    def test_the_session_is_the_launchers_where_it_knows_it(self):
        # Claude: the launcher assigned the session; the request must carry exactly it.
        self.assertIn('--session', self.check(self.request(session='assigned'), runtime='claude', expected='assigned'))
        for session in ['another', 'claude-code-1-2', 'codex-1-2']:
            with self.subTest(runtime='claude', session=session), self.assertRaisesRegex(state.Refused, 'session'):
                self.check(self.request(session=session), runtime='claude', expected='assigned')
        # Codex: the note is always recorded under the thread the launcher observed. The request's
        # session is checked for form only (that thread, or epr's own fallback form) and never used.
        thread = self.THREAD
        for session in ['codex-1-2', 'codex-4242-89364067', thread]:
            with self.subTest(runtime='codex', session=session):
                argv = self.check(self.request(session=session), runtime='codex', observed=thread)
                self.assertEqual(argv[-3:], ['--session', thread, '--json'])
                self.assertNotIn(session, argv[:-3] if session != thread else [])
        with self.assertRaisesRegex(state.Refused, 'no Codex thread was observed'):
            self.check(self.request(session='codex-1-2'), runtime='codex', observed=None)
        for session in ['another-uuid-0000', 'codex-1', 'codex-x-2', 'codex-1-2-3', 'claude-code-1-2', 'human:matthew',
                        '0199a1b2-0000-7000-8000-000000000002']:
            with self.subTest(runtime='codex', session=session), self.assertRaisesRegex(state.Refused, 'session'):
                self.check(self.request(session=session), runtime='codex', observed=thread)
        with self.assertRaisesRegex(state.Refused, 'session'):
            self.check(self.request(), runtime='gemini')

    def test_a_claude_step_relays_under_its_assigned_session_only(self):
        _, pending, receipt = self.run_agent([self.request(session='SELF')], runtime='claude')
        self.assertEqual(receipt['exit'], 0, receipt)
        self.assertEqual(self.epr_calls()[0]['argv'][-3:], ['--session', pending['session'], '--json'])

    def test_a_claude_step_naming_another_session_is_refused(self):
        _, _, receipt = self.run_agent([self.request(session='codex-1-2')], runtime='claude')
        self.assertEqual(self.epr_calls(), [])
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn('session', receipt['refusal'])

    def test_a_relay_drains_at_most_its_bound_of_requests(self):
        relay = self.relay('many')
        total = ops.NOTE_RELAY_MAX_REQUESTS + 2
        for i in range(total):
            (relay / f'{i:020d}-1.json').write_text(json.dumps(self.request()))
        sources, refusal = self.drain(relay)
        self.assertEqual(len(self.epr_calls()), ops.NOTE_RELAY_MAX_REQUESTS)
        for i in range(ops.NOTE_RELAY_MAX_REQUESTS, total):
            self.assertIn(f'{i:020d}-1.json', refusal)
            self.assertFalse((relay / f'{i:020d}-1.outcome.json').exists())
        self.assertNotIn(f'{0:020d}-1.json', refusal)

    def test_a_request_or_reason_over_its_bound_is_refused(self):
        relay = self.relay('sizes')
        (relay / 'big.json').write_text(json.dumps(self.request(filler='x' * ops.NOTE_RELAY_MAX_REQUEST_BYTES)))
        reason = 'r' * (ops.NOTE_RELAY_MAX_REASON_BYTES + 1)
        (relay / 'long.json').write_text(json.dumps(self.request(
            args=['--on', 'a', '--kind', 'observation', '--reason', reason])))
        sources, refusal = self.drain(relay)
        self.assertIn('note relay request big.json', refusal)
        self.assertIn('note relay request long.json', refusal)
        self.assertEqual(self.epr_calls(), [])
        self.check(self.request(args=['--on', 'a', '--kind', 'observation',
                                      '--reason', 'r' * ops.NOTE_RELAY_MAX_REASON_BYTES]))

    def test_a_relay_replaced_by_a_link_out_of_the_operation_runs_and_writes_nothing(self):
        outside = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (outside / 'r.json').write_text(json.dumps(self.request()))
        relay = self.directory / 'operations' / 'implement' / 'note-relay-linked'
        relay.parent.mkdir(parents=True, exist_ok=True)
        relay.symlink_to(outside, target_is_directory=True)
        sources, refusal = self.drain(relay)
        self.assertEqual(sources, [])
        self.assertIn('relay', refusal)
        self.assertEqual(self.epr_calls(), [])
        self.assertEqual(sorted(p.name for p in outside.iterdir()), ['r.json'], 'nothing written at the target')
        # A real directory elsewhere in the worktree is not this operation's relay either.
        stray = self.root / 'stray-relay'
        stray.mkdir()
        (stray / 'r.json').write_text(json.dumps(self.request()))
        sources, refusal = self.drain(stray)
        self.assertIn('relay', refusal)
        self.assertEqual(self.epr_calls(), [])
        self.assertEqual([p.name for p in stray.iterdir()], ['r.json'])
        # Nor is a relay whose operation directory was replaced by a link.
        real = self.directory / 'operations' / 'elsewhere'
        (real / 'note-relay-1').mkdir(parents=True)
        ((real / 'note-relay-1') / 'r.json').write_text(json.dumps(self.request()))
        linked = self.directory / 'operations' / 'linked-op'
        linked.symlink_to(real, target_is_directory=True)
        sources, refusal = self.drain(linked / 'note-relay-1')
        self.assertIn('relay', refusal)
        self.assertEqual(self.epr_calls(), [])
        self.assertEqual([p.name for p in (real / 'note-relay-1').iterdir()], ['r.json'])

    def test_a_request_that_is_not_a_regular_file_is_refused_without_reading_it(self):
        outside = Path(self.enterContext(tempfile.TemporaryDirectory())) / 'secret.json'
        outside.write_text(json.dumps(self.request()))
        relay = self.relay('kinds')
        (relay / 'link.json').symlink_to(outside)
        os.mkfifo(relay / 'fifo.json')
        (relay / 'dir.json').mkdir()
        sources, refusal = self.drain(relay)  # a FIFO opened for reading would block here
        for name in ['link.json', 'fifo.json', 'dir.json']:
            self.assertIn(f'note relay request {name}', refusal)
        self.assertEqual(self.epr_calls(), [])
        self.assertEqual(json.loads(outside.read_text()), self.request(), 'the link target is untouched')
        self.assertNotIn(relay / 'link.json', sources, 'a link is never digested as evidence')
        self.assertNotIn(relay / 'fifo.json', sources)
        # An outcome name the step planted as a link is never written through.
        relay = self.relay('planted')
        (relay / 'r.json').write_text(json.dumps(self.request()))
        target = outside.with_name('planted-outcome.json')
        (relay / 'r.outcome.json').symlink_to(target)
        sources, refusal = self.drain(relay)
        self.assertIn('note relay request r.json', refusal)
        self.assertFalse(target.exists())
        self.assertEqual(self.epr_calls(), [])

    def test_a_note_the_real_verb_refuses_makes_the_operation_a_refusal(self):
        with patch.dict(os.environ, RELAY_EPR_FAIL='1'):
            operation, pending, receipt = self.run_agent([self.request()])
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn('epr flow note exited 1', receipt['refusal'])
        outcome = state.read(operation / f"note-relay-{pending['attempt']}" / f'{0:020d}-1.outcome.json')
        self.assertIn('refused', outcome['stderr'])
        # A drained request is never run again. Its attempt's own drain names the refusal; any
        # other drain lists it as evidence and names nothing.
        sources, refusal = self.drain(operation / f"note-relay-{pending['attempt']}")
        self.assertEqual(len(self.epr_calls()), 1)
        self.assertEqual(len(sources), 2)
        self.assertIsNotNone(refusal)
        sources, refusal = self.drain(operation / f"note-relay-{pending['attempt']}", own=False)
        self.assertEqual(len(self.epr_calls()), 1)
        self.assertEqual(len(sources), 2)
        self.assertIsNone(refusal)

    def test_recovery_drains_a_request_the_dead_launcher_left(self):
        operation, relay = self.crash_before_drain([self.request()])
        request = relay / f'{0:020d}-1.json'
        self.assertTrue(request.exists())
        self.assertEqual(self.epr_calls(), [], 'the dead launcher drained nothing')
        pending, receipt = self.recover()
        self.assertEqual(pending['attempt'], 2)
        calls = self.epr_calls()
        self.assertEqual(len(calls), 1, calls)
        thread = ops.session_from('codex', relay.parent / 'codex-1.jsonl')
        self.assertTrue(thread, 'the dead attempt\'s thread is observed from its transcript')
        self.assertEqual(calls[0]['argv'][-3:], ['--session', thread, '--json'])
        outcome = request.with_name(request.stem + '.outcome.json')
        self.assertEqual(state.read(outcome)['record_cid'], 'bafyfixturenote')
        self.assertEqual(receipt['attempt'], 2)
        self.assertEqual(receipt['exit'], 0, receipt)
        paths = [row['path'] for row in receipt['evidence']]
        self.assertIn(str(request.relative_to(self.root)), paths)
        self.assertIn(str(outcome.relative_to(self.root)), paths)
        ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])

    def test_recovery_never_relays_a_request_twice(self):
        first = self.request(args=['--on', 'a', '--kind', 'observation', '--reason', 'first'])
        second = self.request(args=['--on', 'b', '--kind', 'observation', '--reason', 'second'])
        operation, relay = self.crash_before_drain([first, second])
        # The launcher died after recording the first request and before the second.
        done = relay / f'{0:020d}-1.outcome.json'
        state.atomic(done, {'contract': 'flow-note-relay@1', 'request': f'{0:020d}-1.json', 'exit': 0,
                            'record_cid': 'bafyalreadyrecorded', 'stdout': '', 'stderr': ''}, exclusive=True)
        _, receipt = self.recover()
        self.assertEqual([call['argv'][3] for call in self.epr_calls()], ['b'], 'only the waiting request runs')
        self.assertEqual(state.read(done)['record_cid'], 'bafyalreadyrecorded')
        self.assertEqual(receipt['exit'], 0, receipt)
        paths = [row['path'] for row in receipt['evidence']]
        for name in [f'{0:020d}-1.json', f'{0:020d}-1.outcome.json', f'{1:020d}-1.json', f'{1:020d}-1.outcome.json']:
            self.assertIn(str((relay / name).relative_to(self.root)), paths)
        # A later recovery or reconcile runs nothing again.
        self.drain(relay)
        self.assertEqual(len(self.epr_calls()), 1)

    def test_a_request_that_fails_on_recovery_names_the_refusal_once(self):
        operation, relay = self.crash_before_drain([self.request()])
        with patch.dict(os.environ, RELAY_EPR_FAIL='1'), \
                self.assertRaisesRegex(state.Refused, f'note relay request {0:020d}-1.json: epr flow note exited 1'):
            ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        self.assertEqual(len(self.epr_calls()), 1)
        # The dead attempt is now a refusal of its own, with the request and outcome as evidence.
        history = ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])
        self.assertEqual([(row['attempt'], row['exit']) for row in history], [(1, 125)])
        self.assertIn(f'note relay request {0:020d}-1.json', history[0]['refusal'])
        self.assertTrue(history[0]['recovered'])
        paths = [row['path'] for row in history[0]['evidence']]
        self.assertIn(str((relay / f'{0:020d}-1.outcome.json').relative_to(self.root)), paths)
        # Not twice: the next recovery retries, and the request is never relayed again.
        pending, receipt = self.next_attempt()
        self.assertEqual((pending['attempt'], receipt['attempt'], receipt['exit']), (2, 2, 0))
        self.assertEqual(len(self.epr_calls()), 1)

    def test_a_refused_request_makes_its_attempt_a_refusal_and_the_next_attempt_runs(self):
        ruling = self.request(args=['--on', 'a', '--kind', 'ruling', '--reason', 'r'])
        operation, pending, receipt = self.run_agent([ruling])
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn('note relay request', receipt['refusal'])
        pending, receipt = self.next_attempt()
        self.assertEqual((pending['attempt'], receipt['exit']), (2, 0), receipt)
        self.assertNotIn('refusal', receipt)
        self.assertEqual(self.epr_calls(), [], 'the refused request never runs')
        paths = [row['path'] for row in receipt['evidence']]
        self.assertIn(str((operation / 'note-relay-1' / f'{0:020d}-1.outcome.json').relative_to(self.root)), paths,
                      "the earlier attempt's outcome is carried as evidence")

    def test_an_honest_finding_the_real_verb_fails_does_not_block_the_next_attempt(self):
        with patch.dict(os.environ, RELAY_EPR_FAIL='1'):
            _, _, receipt = self.run_agent([self.request()])
        self.assertEqual(receipt['exit'], 125, receipt)
        # The retried step may ask again, in its own relay; the failed request is not run again.
        pending, receipt = self.next_attempt([self.request()])
        self.assertEqual((pending['attempt'], receipt['exit']), (2, 0), receipt)
        calls = self.epr_calls()
        self.assertEqual(len(calls), 2, calls)
        relay_one = self.directory / 'operations' / 'implement' / 'note-relay-1'
        self.assertEqual(state.read(relay_one / f'{0:020d}-1.outcome.json')['exit'], 1,
                         "the first attempt's outcome stands as it was")

    def test_a_request_that_cannot_be_parsed_is_refused_and_the_drain_goes_on(self):
        deep = '[' * 60000  # under the request bound; json.loads raises RecursionError on it
        self.assertLess(len(deep), ops.NOTE_RELAY_MAX_REQUEST_BYTES)
        relay = self.relay('deep')
        (relay / 'a.json').write_text(deep)
        (relay / 'b.json').write_text(json.dumps(self.request()))
        sources, refusal = self.drain(relay)
        self.assertIn('note relay request a.json', refusal)
        self.assertNotIn('note relay request b.json', refusal)
        self.assertEqual(len(self.epr_calls()), 1, 'the request after it still runs')
        self.assertIsNone(state.read(relay / 'a.outcome.json')['exit'])
        # An outcome the step planted as deep JSON is refused too, and its request never runs.
        relay = self.relay('deep-outcome')
        (relay / 'r.json').write_text(json.dumps(self.request()))
        (relay / 'r.outcome.json').write_text(deep)
        sources, refusal = self.drain(relay)
        self.assertIn('note relay request r.json', refusal)
        self.assertEqual(len(self.epr_calls()), 1)

    def test_a_request_that_cannot_be_parsed_never_takes_down_execute_or_recovery(self):
        deep = '[' * 60000
        step = self.contract['steps'][0]
        with patch.dict(os.environ, RELAY_REQUESTS='[]'):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            relay = self.directory / 'operations' / 'implement' / f"note-relay-{pending['attempt']}"
            relay.mkdir(mode=0o700)
            (relay / 'r.json').write_text(deep)
            ops.execute(self.directory, step['id'])
        receipt = state.read(self.directory / 'operations' / 'implement' / 'receipt.json')
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn('note relay request r.json', receipt['refusal'])
        pending, receipt = self.next_attempt()
        self.assertEqual(receipt['exit'], 0, receipt)
        self.assertEqual(self.epr_calls(), [])

    def test_a_request_that_cannot_be_parsed_never_takes_down_recovery(self):
        deep = '[' * 60000
        # The launcher died before its drain; the deep request is named, once.
        operation, relay = self.crash_before_drain([])
        (relay / 'r.json').write_text(deep)
        with self.assertRaisesRegex(state.Refused, 'note relay request r.json'):
            ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        pending, receipt = self.next_attempt()
        self.assertEqual(receipt['exit'], 0, receipt)
        self.assertEqual(self.epr_calls(), [])

    def test_recovery_drains_the_last_attempt_in_the_budget_before_refusing_on_it(self):
        self.budget(1)
        operation, relay = self.crash_before_drain([self.request()])
        with self.assertRaisesRegex(state.Refused, 'budget'):
            ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        self.assertEqual(len(self.epr_calls()), 1, 'the waiting request was recorded first')
        self.assertEqual(state.read(relay / f'{0:020d}-1.outcome.json')['record_cid'], 'bafyfixturenote')

    def test_a_request_whose_target_is_not_a_small_regular_file_never_runs(self):
        (self.root / 'small.md').write_text('a small document\n')
        os.mkfifo(self.root / 'pipe')
        (self.root / 'linked.md').symlink_to(self.root / 'small.md')
        with open(self.root / 'big.md', 'wb') as big:
            big.truncate(ops.NOTE_RELAY_MAX_TARGET_BYTES + 1)  # sparse: no real bytes written
        with open(self.root / 'edge.md', 'wb') as edge:
            edge.truncate(ops.NOTE_RELAY_MAX_TARGET_BYTES)
        refused = {'fifo.json': 'pipe', 'link.json': 'linked.md', 'big.json': 'big.md',
                   'absolute.json': str(self.root / 'pipe'), 'directory.json': '.'}
        allowed = {'small.json': 'small.md', 'edge.json': 'edge.md',
                   'address.json': 'agents-arrive-briefed/One-note-store'}
        relay = self.relay('targets')
        for name, target in {**refused, **allowed}.items():
            (relay / name).write_text(json.dumps(self.request(
                args=['--on', target, '--kind', 'observation', '--reason', name])))
        sources, refusal = self.drain(relay)  # a FIFO target handed to epr would block it
        for name in refused:
            self.assertIn(f'note relay request {name}', refusal)
            outcome = state.read(relay / name.replace('.json', '.outcome.json'))
            self.assertIsNone(outcome['exit'])
            self.assertIn('--on', outcome['refusal'])
        for name in allowed:
            self.assertNotIn(f'note relay request {name}', refusal)
        self.assertEqual(sorted(call['argv'][3] for call in self.epr_calls()), sorted(allowed.values()),
                         'epr runs only for a small regular file or an address that is no path')

    def test_a_drain_stops_at_its_time_budget(self):
        relay = self.relay('budget')
        for name in ['a.json', 'b.json', 'c.json']:
            (relay / name).write_text(json.dumps(self.request()))
        ticks = [0.0, 0.0, ops.NOTE_RELAY_DRAIN_BUDGET + 1.0]

        def clock():
            return ticks.pop(0) if len(ticks) > 1 else ticks[0]
        sources, refusal = self.drain(relay, clock=clock)
        self.assertEqual(len(self.epr_calls()), 1, 'only the request reached within the budget runs')
        self.assertNotIn('note relay request a.json', refusal)
        for name in ['b.json', 'c.json']:
            self.assertIn(f'note relay request {name}', refusal)
            outcome = state.read(relay / name.replace('.json', '.outcome.json'))
            self.assertIn('time budget', outcome['refusal'])
            self.assertIsNone(outcome['exit'])
        # A request is never given more time than the budget has left.
        relay = self.relay('budget-left')
        (relay / 'r.json').write_text(json.dumps(self.request()))
        ticks = [0.0, ops.NOTE_RELAY_DRAIN_BUDGET - 100.0]
        with patch.object(ops.subprocess, 'run', wraps=subprocess.run) as run:
            self.drain(relay, clock=clock)
        self.assertEqual(run.call_args.kwargs['timeout'], min(ops.NOTE_RELAY_TIMEOUT, 100.0))

    def test_relay_evidence_swapped_for_a_fifo_never_blocks_the_receipt_history(self):
        import threading
        operation, pending, receipt = self.run_agent([self.request()])
        self.assertEqual(receipt['exit'], 0, receipt)
        request = operation / f"note-relay-{pending['attempt']}" / f'{0:020d}-1.json'
        request.unlink()
        os.mkfifo(request)
        outcome = {}

        def read_history():
            try:
                ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])
                outcome['result'] = 'read'
            except state.Refused as error:
                outcome['result'] = str(error)
        reader = threading.Thread(target=read_history, daemon=True)
        reader.start()
        reader.join(10)
        blocked = reader.is_alive()
        if blocked:  # release the old blocking open so the test can end
            os.close(os.open(request, os.O_WRONLY | os.O_NONBLOCK))
            reader.join(10)
        self.assertFalse(blocked, 'receipt_history blocked on a FIFO in the relay')
        self.assertIn('changed receipt evidence', outcome['result'])

    LONG = 'a' * 250 + '.json'

    def test_a_request_name_over_its_bound_is_refused_unrun_and_the_drain_goes_on(self):
        relay = self.relay('long')
        (relay / self.LONG).write_text(json.dumps(self.request()))
        (relay / 'b.json').write_text(json.dumps(self.request()))
        sources, refusal = self.drain(relay)
        self.assertIn(f'longer than {ops.NOTE_RELAY_MAX_NAME_BYTES} bytes', refusal)
        self.assertIn('a' * 40, refusal)
        self.assertEqual(len(self.epr_calls()), 1, 'only the request with a short name runs')
        self.assertEqual(sorted(p.name for p in relay.iterdir()), sorted([self.LONG, 'b.json', 'b.outcome.json']))
        self.assertEqual(self.drain(relay, own=False), ([relay / 'b.json', relay / 'b.outcome.json'], None),
                         'a later drain lists the evidence and names nothing')

    def test_a_request_name_over_its_bound_never_takes_down_execute(self):
        step = self.contract['steps'][0]
        self.fixture.checkpoint['runtime'] = 'codex'
        state.atomic(self.directory / 'checkpoint.json', self.fixture.checkpoint)
        with patch.dict(os.environ, RELAY_REQUESTS='[]'):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            relay = self.directory / 'operations' / step['id'] / f"note-relay-{pending['attempt']}"
            relay.mkdir(mode=0o700)  # the launcher reuses it, as for a re-dispatched attempt
            (relay / self.LONG).write_text(json.dumps(self.request()))  # as the step would
            ops.execute(self.directory, step['id'])
        receipt = ops.receipt_history(self.directory, self.contract, step)[-1]
        self.assertEqual(receipt['exit'], 125, receipt)
        self.assertIn('longer than', receipt['refusal'])
        _, last = self.next_attempt()
        self.assertEqual((last['attempt'], last['exit']), (2, 0), 'the next attempt runs')
        self.assertEqual(self.epr_calls(), [])

    def test_a_request_name_over_its_bound_never_takes_down_recovery(self):
        _, relay = self.crash_before_drain([])
        (relay / self.LONG).write_text(json.dumps(self.request()))
        with self.assertRaisesRegex(state.Refused, 'longer than'):
            ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        _, last = self.next_attempt()
        self.assertEqual((last['attempt'], last['exit']), (2, 0))
        self.assertEqual(self.epr_calls(), [])

    def test_an_outcome_that_cannot_be_written_is_named_and_the_drain_goes_on(self):
        import errno
        relay = self.relay('full')
        for name in ['a.json', 'b.json']:
            (relay / name).write_text(json.dumps(self.request()))
        write = ops.write_relay_outcome

        def disk_full(directory_fd, name, value):
            if name == 'a.outcome.json':
                raise OSError(errno.ENOSPC, os.strerror(errno.ENOSPC))
            return write(directory_fd, name, value)
        with patch.object(ops, 'write_relay_outcome', side_effect=disk_full):
            sources, refusal = self.drain(relay)
        self.assertIn('note relay request a.json', refusal)
        self.assertIn('could not be written', refusal)
        self.assertNotIn('note relay request b.json', refusal)
        self.assertEqual(len(self.epr_calls()), 2)
        self.assertFalse((relay / 'a.outcome.json').exists())
        self.assertEqual(sources, [relay / 'b.json', relay / 'b.outcome.json'])
        # The next drain finds it without an outcome. A later attempt's drain refuses it unrun.
        _, refusal = self.drain(relay, own=False)
        self.assertIn("note relay request a.json: has no outcome from its attempt's own drain and is not run "
                      'by this drain', refusal)
        self.assertEqual(len(self.epr_calls()), 2)

    def test_a_late_request_in_an_earlier_relay_never_runs_under_that_attempts_session(self):
        operation, pending1, receipt1 = self.run_agent([], runtime='claude', agent_exit=3)
        self.assertEqual(receipt1['exit'], 3)
        s1 = pending1['session']
        self.fixture.checkpoint['runtime'] = 'codex'
        state.atomic(self.directory / 'checkpoint.json', self.fixture.checkpoint)
        step = ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        with patch.dict(os.environ, RELAY_REQUESTS='[]'):
            ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            late = operation / 'note-relay-1' / 'late.json'
            late.write_text(json.dumps(self.request(session=s1)))  # as the attempt-2 step would
            ops.execute(self.directory, step['id'])
        self.assertEqual(self.epr_calls(), [], 'only an attempt\'s own drain runs requests')
        last = ops.receipt_history(self.directory, self.contract, step)[-1]
        self.assertEqual((last['attempt'], last['exit']), (2, 125), last)
        self.assertIn("note relay request late.json: has no outcome from its attempt's own drain", last['refusal'])
        outcome = state.read(operation / 'note-relay-1' / 'late.outcome.json')
        self.assertIsNone(outcome['exit'])
        self.assertIn('is not run by this drain', outcome['refusal'])
        self.assertNotIn('was not run', outcome['refusal'], 'it may have run if its outcome write failed')
        _, third = self.next_attempt()
        self.assertEqual((third['attempt'], third['exit']), (3, 0), 'named once, against attempt 2')

    def test_recovery_runs_its_own_requests_and_refuses_a_late_one_in_an_earlier_relay(self):
        operation, _, receipt1 = self.run_agent([], agent_exit=3)
        step = ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        with patch.dict(os.environ, RELAY_REQUESTS=json.dumps([self.request()])):
            pending = ops.prepare(self.directory, self.contract, self.fixture.checkpoint, step)
            (operation / 'note-relay-1' / 'late.json').write_text(json.dumps(self.request()))
            with patch.object(ops, 'drain_note_relay', side_effect=LauncherDied), self.assertRaises(LauncherDied):
                ops.execute(self.directory, step['id'])
        with self.assertRaisesRegex(state.Refused, "late.json: has no outcome from its attempt's own drain"):
            ops.next_operation(self.directory, self.contract, self.fixture.checkpoint)
        self.assertEqual(len(self.epr_calls()), 1, 'the dead attempt\'s own honest request still ran')
        own = state.read(operation / f"note-relay-{pending['attempt']}" / f'{0:020d}-1.outcome.json')
        self.assertEqual(own['record_cid'], 'bafyfixturenote')
        history = ops.receipt_history(self.directory, self.contract, step)
        self.assertEqual([(row['attempt'], row['exit']) for row in history], [(1, 3), (2, 125)])

    def test_the_target_check_never_looks_outside_the_worktree(self):
        outside = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__('shutil').rmtree(outside))
        os.mkfifo(outside / 'pipe')
        (outside / 'file.md').write_text('outside')
        (self.root / 'sub').mkdir()
        (self.root / 'sub' / 'real.md').write_text('inside')
        (self.root / 'out').symlink_to(outside)
        (self.root / 'inside-link').symlink_to(self.root / 'sub')
        targets = {'abs-pipe': str(outside / 'pipe'), 'abs-file': str(outside / 'file.md'),
                   'abs-missing': str(outside / 'missing'), 'up': '../x', 'up-deep': 'sub/../../x',
                   'via-out': 'out/pipe', 'via-out-file': 'out/file.md', 'via-inside-link': 'inside-link/real.md'}
        stats = []
        real_stat = os.stat

        def watch(path, *args, **kwargs):
            stats.append((path, kwargs.get('dir_fd')))
            return real_stat(path, *args, **kwargs)
        for name, on in targets.items():
            with patch.object(ops.os, 'stat', side_effect=watch), patch.object(ops.os, 'lstat', side_effect=AssertionError):
                with self.assertRaises(state.Refused, msg=name) as refused:
                    ops.check_note_target(str(self.root), on)
            self.assertIn('--on', str(refused.exception))
        for path, dir_fd in stats:
            self.assertIsNotNone(dir_fd, f'{path} was looked up by name, not below the worktree')
            self.assertNotIn('/', str(path), 'one component at a time')
        messages = set()
        for on in [targets['abs-pipe'], targets['abs-file'], targets['abs-missing']]:
            try:
                ops.check_note_target(str(self.root), on)
            except state.Refused as error:
                messages.add(str(error).replace(on[:200], '<on>'))
        self.assertEqual(len(messages), 1, 'an outcome tells nothing about a path outside the worktree')
        ops.check_note_target(str(self.root), 'sub/real.md')
        ops.check_note_target(str(self.root), 'sub/../sub/real.md')
        ops.check_note_target(str(self.root), 'agents-arrive-briefed/One-note-store')

    def test_an_absolute_target_inside_the_worktree_records_in_its_relative_form(self):
        (self.root / 'docs').mkdir()
        (self.root / 'docs' / 'a.md').write_text('a document')
        relay = self.relay('absolute')
        for name, on in [('plain.json', str(self.root / 'docs' / 'a.md')),
                         ('dotted.json', str(self.root) + '/docs/./x/../a.md'),
                         ('doubled.json', str(self.root) + '//docs//a.md')]:
            (relay / name).write_text(json.dumps(self.request(args=['--on', on, '--kind', 'observation',
                                                                    '--reason', name])))
        sources, refusal = self.drain(relay)
        self.assertIsNone(refusal)
        self.assertEqual([call['argv'][2:4] for call in self.epr_calls()], [['--on', 'docs/a.md']] * 3,
                         'epr gets the worktree-relative form')
        for name in ['plain', 'dotted', 'doubled']:
            self.assertEqual(state.read(relay / f'{name}.outcome.json')['argv'][4], 'docs/a.md')

    def test_an_absolute_target_that_is_not_strictly_under_the_worktree_is_refused_unlooked(self):
        (self.root / 'sub').mkdir()
        (self.root / 'sub' / 'real.md').write_text('inside')
        (self.root / 'inside-link').symlink_to(self.root / 'sub')
        sibling = Path(str(self.root) + 'X')
        refused = {'parent': str(self.root) + '/../x', 'prefix': str(sibling) + '/y', 'nul': str(self.root) + '/a\0b',
                   'itself': str(self.root), 'itself-slash': str(self.root) + '/', 'itself-dot': str(self.root) + '/.',
                   'elsewhere': '/etc/hostname'}
        for name, on in refused.items():
            with patch.object(ops.os, 'stat', side_effect=AssertionError(f'{name} was looked up')), \
                    patch.object(ops.os, 'lstat', side_effect=AssertionError(f'{name} was looked up')), \
                    patch.object(ops.os, 'open', side_effect=AssertionError(f'{name} was looked up')):
                with self.assertRaises(state.Refused, msg=name) as caught:
                    ops.note_target(str(self.root), on)
            self.assertIn('--on', str(caught.exception))
        # Under the worktree but through an in-tree link: reduced, then refused by the walk.
        on = ops.note_target(str(self.root), str(self.root / 'inside-link' / 'real.md'))
        self.assertEqual(on, 'inside-link/real.md')
        with self.assertRaisesRegex(state.Refused, 'through a link'):
            ops.check_note_target(str(self.root), on)
        relay = self.relay('absolute-refused')
        (relay / 'link.json').write_text(json.dumps(self.request(
            args=['--on', str(self.root / 'inside-link' / 'real.md'), '--kind', 'observation', '--reason', 'r'])))
        _, refusal = self.drain(relay)
        self.assertIn('through a link', refusal)
        self.assertEqual(self.epr_calls(), [])

    def test_relay_evidence_over_its_bound_reads_as_changed_without_reading_it_whole(self):
        operation, pending, receipt = self.run_agent([self.request()])
        relay = operation / f"note-relay-{pending['attempt']}"
        for name, limit in [(f'{0:020d}-1.json', ops.NOTE_RELAY_MAX_REQUEST_BYTES),
                            (f'{0:020d}-1.outcome.json', ops.NOTE_RELAY_MAX_OUTCOME_BYTES)]:
            path = relay / name
            original = path.read_bytes()
            with open(path, 'r+b') as grown:
                grown.truncate(1024 ** 3)  # sparse
            reads = []
            real_read = os.read
            with patch.object(ops.os, 'read', side_effect=lambda fd, n: reads.append(n) or real_read(fd, n)):
                with self.assertRaisesRegex(state.Refused, 'changed receipt evidence'):
                    ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])
            self.assertLessEqual(sum(reads), limit + 1 + 1024 * 1024)
            path.write_bytes(original)
        ops.receipt_history(self.directory, self.contract, self.contract['steps'][0])

    def test_an_outcome_the_launcher_writes_always_reads_back(self):
        relay = self.relay('loud')
        (relay / 'r.json').write_text(json.dumps(self.request()))
        loud = ops.subprocess.CompletedProcess([], 0, stdout='\u2603' * (512 * 1024), stderr='\x01' * (512 * 1024))
        with patch.object(ops.subprocess, 'run', return_value=loud):
            sources, refusal = self.drain(relay)
        size = (relay / 'r.outcome.json').stat().st_size
        self.assertLessEqual(size, ops.NOTE_RELAY_MAX_OUTCOME_BYTES)
        outcome = state.read(relay / 'r.outcome.json')
        self.assertTrue(outcome['truncated'])
        self.assertIn('note relay request r.json', refusal, 'no CID was read, so it is named')

    def test_only_epr_flow_note_is_ever_built_from_a_request(self):
        argv = self.check(self.request())
        self.assertEqual(argv[:3], ['epr', 'flow', 'note'])
        self.assertEqual(argv.count('--session'), 1)
        for bad in [None, [], 'string', {'contract': 'flow-note-relay@1', 'args': [1], 'session': 's',
                                         'worktree': str(self.root)}]:
            with self.subTest(bad=bad), self.assertRaises(state.Refused):
                self.check(bad if bad != [] else self.request(args=[]))


if __name__ == '__main__':
    unittest.main()
