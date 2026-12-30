"""Native attribution eligibility refuses before paid readiness or new execution."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import shift as launcher
import shift_state as state


class AttributionReadiness(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix='shift-attribution-')
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / '.git').touch()
        (self.root / 'ark').touch()
        self.spec = {'id': 'fixture', 'worktree': str(self.root), 'ark': str(self.root / 'ark'),
                     'allowed_tools': [], 'verification': ['fixture'], 'scope_cid': 'scope',
                     'intent': 'intent', 'commitment': 'commitment',
                     'steps': [{'id': 'gate', 'kind': 'gate', 'project': 'fixture'}]}
        self.promise = {'commitment': 'commitment', 'attribution': {
            'eligible': True, 'actor_claim': 'exact-registered-claim', 'witness': None, 'issues': []}}

    def payload(self):
        return json.dumps({'reconciliation': {'scope_cid': 'scope', 'assertions': [
            {'intent': 'intent', 'commitments': [self.promise]}]}})

    def test_exact_native_direct_or_witnessed_eligibility_is_returned_without_inference(self):
        for witness in [None, 'exact-recorded-binding']:
            self.promise['attribution']['witness'] = witness
            with self.subTest(witness=witness), patch.object(state, 'run', return_value=self.payload()):
                _, observed = state.native_context(self.spec)
                self.assertEqual(observed, self.promise)

    def test_missing_old_native_field_and_invalid_eligibility_refuse(self):
        candidates = [None, {}, {'eligible': True},
                      {'eligible': False, 'actor_claim': None, 'witness': None,
                       'issues': ['implementer has no exact registered actor claim']},
                      {'eligible': True, 'actor_claim': 'actor', 'witness': 'witness',
                       'issues': ['conflicting attribution witness']},
                      {'eligible': 'true', 'actor_claim': 'actor', 'witness': None, 'issues': []},
                      {'eligible': True, 'actor_claim': None, 'witness': None, 'issues': []}]
        for attribution in candidates:
            with self.subTest(attribution=attribution):
                if attribution is None:
                    self.promise.pop('attribution', None)
                else:
                    self.promise['attribution'] = attribution
                with patch.object(state, 'run', return_value=self.payload()):
                    with self.assertRaisesRegex(state.Refused, 'native .*attribution'):
                        state.native_context(self.spec)

    def test_ineligible_commitment_stops_before_canaries_leases_and_baseline(self):
        self.promise['attribution'] = {'eligible': False, 'actor_claim': None, 'witness': None,
                                      'issues': ['implementer has no exact registered actor claim']}
        with patch.object(launcher.shutil, 'which', return_value='/fixture/tool'), \
                patch.object(launcher, 'initialization_remaining', return_value=100), \
                patch.object(state, 'run', return_value=self.payload()), \
                patch.object(launcher, 'bounded') as execute, \
                patch.object(launcher, 'lease') as claim:
            with self.assertRaisesRegex(state.Refused, 'not acceptance-eligible'):
                launcher.preflight(self.spec, self.root / '.claude/shifts/fixture')
            execute.assert_not_called()
            claim.assert_not_called()
        self.assertFalse((self.root / '.claude').exists())


class PlanningDelegation(unittest.TestCase):
    def setUp(self):
        import shift_planning
        self.host = shift_planning
        self.policy = {'plan': 'plan.md', 'station': 'planning-converges/Lenses', 'coordinator': 'coordinator',
                       'authorityCid': 'two-pilots', 'methodCid': 'focus', 'reader': 'read', 'replay': 'again'}
        self.contract = {'id': 'plan-pilot', 'planning': self.policy, 'mode': 'local-delivery', 'worktree': str(Path.cwd()),
                         'authority': {'path': 'authorized.json'}, 'deadline': '2099-01-01T00:00:00Z',
                         'habit': 'planning-converges', 'baseline_revision': 'original',
                         'commitment': 'current', 'scope_cid': 'scope', 'intent': 'intent',
                         'steps': [{'kind': 'agent', 'id': 'author', 'prompt': 'reconcile'},
                                   {'kind': 'commit', 'id': 'commit'},
                                   {'kind': 'agent', 'id': 'read', 'prompt': 'read plan', 'readonly': True},
                                   {'kind': 'native', 'id': 'fulfill', 'commit_revision': True,
                                    'argv': ['epr', 'flow', 'fulfill', '--session', 'implementer']},
                                   {'kind': 'agent', 'id': 'again', 'prompt': 'reconcile', 'readonly': True}]}
        self.view = {**self.policy, 'scope': 'plan.md', 'commitment': 'current', 'closureHeld': False,
                     'truncated': False, 'pilot': self.policy['station'], 'perspective': 'focus',
                     'cid': 'doc', 'issues': {'total': 0}, 'stations': {'omitted': 0, 'items': [
                         {'address': self.policy['station'], 'intent': 'intent'},
                         {'address': 'other/Storage', 'intent': 'product'}]},
                     'identity': {'cid': 'doc', 'path': 'plan.md'}, 'seals': {'edges': []}}
        self.report = {'revision': 'delivered', 'planning': {
            **self.policy, 'commitment': 'current', 'baseline_revision': 'original',
            'sessions': {key: key for key in self.host.ROLES}, 'fitness': 'revise',
            'forward': ['holder concern preserved'], 'reverse': ['numeric check reused']}}
        self.leaf = ['actor-claim:acceptor', 'review:technical', 'appointment:appointment', 'fulfillment:made']
        self.rows = [{'cid': name, 'record': {'classifiedAs': slots}} for name, slots in [
            ('technical', ['actor-claim:reviewer', 'reason:revision=delivered fulfillment=made reviewed']), ('appointment', ['actor-claim:coordinator', 'appoint:acceptor']),
            ('made', ['commit:delivered', 'actor-claim:implementer'])]]
        self.promise = {'attribution': {'actor_claim': 'implementer'}}

    def test_expensive_reads_share_the_original_deadline_and_leave_other_shifts_alone(self):
        promise = {'commitment': 'current', 'attribution': {
            'eligible': True, 'actor_claim': 'implementer', 'witness': None, 'issues': []}}
        context = {'reconciliation': {'scope_cid': 'scope', 'assertions': [
            {'intent': 'intent', 'commitments': [promise]}]}}
        finish = state.timestamp(self.contract['deadline'])
        with patch.object(state, 'run', return_value=json.dumps(context)) as run, \
                patch.object(self.host, 'run', return_value=json.dumps(self.view)) as project, \
                patch.object(state.time, 'time', return_value=finish-900) as now:
            state.native_context(self.contract)
            self.assertEqual(run.call_args.kwargs['timeout'], 300)
            now.return_value = finish - 12
            self.host.projection(self.contract)
            self.assertEqual(project.call_args.kwargs['timeout'], 12)
            now.return_value = finish
            with self.assertRaisesRegex(state.Refused, 'deadline expired'):
                state.native_context(self.contract)
            with self.assertRaisesRegex(state.Refused, 'deadline expired'):
                self.host.projection(self.contract)
            state.native_context({k: v for k, v in self.contract.items() if k != 'planning'})
            self.assertEqual(run.call_args.kwargs, {})

    def test_convergence_advises_without_replacing_the_shift_decision(self):
        reading = {'authority': 'advisory', 'advice': ['insufficient evidence', 'decision needed']}
        with patch.object(self.host, 'run', return_value=json.dumps({**self.view, 'convergence': reading})) as run:
            self.assertEqual(self.host.projection(self.contract)['convergence'], reading)
            self.assertIn('--convergence', run.call_args_list[0].args[0])
        with patch.object(self.host, 'run', return_value=json.dumps({
                **self.view, 'closureHeld': True, 'convergence': {'advice': ['ready for review']}})):
            with self.assertRaisesRegex(state.Refused, 'unavailable or regressed'):
                self.host.projection(self.contract)

    def test_only_local_scoped_authority_and_same_replay_procedure(self):
        self.host.validate(self.contract)
        for update in [{'mode': 'delivery'}, {'planning': {**self.policy, 'station': 'other/Product'}},
                       {'steps': self.contract['steps'][:-1]}]:
            with self.assertRaises(state.Refused):
                self.host.validate({**self.contract, **update})
        self.contract['steps'][-1]['prompt'] = 'say done'
        with self.assertRaises(state.Refused):
            self.host.validate(self.contract)

    def test_successor_replays_the_pre_repair_source_without_priming_the_reader(self):
        source = 'a' * 40
        self.policy['sourceRevision'] = source
        with tempfile.TemporaryDirectory() as root, patch.object(self.host, 'run', return_value='legacy ask') as run:
            self.contract['worktree'] = root
            Path(root, 'plan.md').write_text('repaired plan')
            self.view['convergence'] = {'meaning': {'proposalCid': 'scope-specific-reading'}}
            self.host.validate(self.contract)
            self.assertEqual(run.call_args_list[0].args[0],
                             ['brit', 'merge-base', '--is-ancestor', source, 'original'])
            step = self.contract['steps'][-1]
            _, replay = self.host.assessment(self.contract, {'runtime': 'claude'}, step, self.view, False)
            self.assertEqual(run.call_args.args[0], ['brit', 'show', source + ':plan.md'])
            self.assertIn('legacy ask', replay)
            self.assertIn('scope-specific-reading', replay)
            self.assertIn('Peer history is advisory', replay)
            self.assertIn('repaired plan', replay)
            run.reset_mock()
            _, reader = self.host.assessment(self.contract, {'runtime': 'claude'}, step, self.view, True)
            self.assertNotIn('legacy ask', reader)
            self.assertNotIn('scope-specific-reading', reader)
            run.assert_not_called()
            with self.assertRaisesRegex(state.Refused, 'original scope'):
                self.host.acceptance(self.contract, self.promise, self.leaf, self.report, self.rows)
            self.policy.pop('sourceRevision')
            self.host.original_plan(self.contract)
            self.assertEqual(run.call_args.args[0], ['brit', 'show', 'original:plan.md'])

    def test_replay_requires_located_sources_and_predicate_dispositions(self):
        m = {key: {'items': [], 'total': 0, 'omitted': 0}
             for key in ('shared', 'leftOnly', 'rightOnly', 'conflicts', 'counterexamples', 'evidence')}
        m.update(proposalCid='proposal', left={'sourceCid': 'plan'}, right={'sourceCid': 'scenario'},
                 sourcesLocated=[True, True])
        m['rightOnly'].update(items=[{'predicate': 'custody', 'required': True}], total=1)
        m['shared'].update(items=[{'predicate': 'excluded', 'required': False}], total=1)
        self.view['convergence'] = {'meaning': m}
        rows = [row['address'] + ' pending' for row in self.view['stations']['items']]
        answer = '\n'.join([*rows, 'MEANING proposal plan scenario', 'custody evidence absent',
                            'excluded out of scope', 'UNCHANGED'])
        def passes(text):
            return self.host.assessment_passed(text, False, self.view)
        self.assertTrue(passes(answer))
        for remove in ('custody', 'excluded', 'proposal', 'scenario'):
            self.assertFalse(passes(answer.replace(remove, 'other')))
        m['rightOnly']['omitted'] = 1
        self.assertFalse(passes(answer))
        m['rightOnly']['omitted'] = 0
        m['sourcesLocated'][1] = False
        self.assertFalse(passes(answer))
        self.assertTrue(self.host.assessment_passed('Next action and limits\nREADER_PASS', True, self.view))

    def test_feature_drift_changes_replay_even_when_the_plan_is_unchanged(self):
        meaning = {'proposalCid': 'proposal', 'sourcesLocated': [True, True]}
        self.view['convergence'] = {'meaning': meaning}
        with patch.object(state, 'flow_rows', return_value=[]):
            before = self.host.flow_snapshot(self.contract, self.view)
            meaning['peerHistory'] = {'directQualificationDevices': 1}
            self.assertEqual(before, self.host.flow_snapshot(self.contract, self.view))
            meaning['sourcesLocated'][1] = False
            self.assertNotEqual(before, self.host.flow_snapshot(self.contract, self.view))

    def test_source_revision_must_be_pinned_and_reachable(self):
        self.host.require_source({})
        with self.assertRaisesRegex(state.Refused, 'original plan'):
            self.host.require_source(self.contract)
        for value in ('HEAD', 'abc123', '--help', 'a' * 41):
            self.policy['sourceRevision'] = value
            with self.assertRaisesRegex(state.Refused, 'full commit'):
                self.host.validate(self.contract)
        self.policy['sourceRevision'] = 'a' * 40
        self.host.require_source(self.contract)
        with patch.object(self.host, 'run', side_effect=state.Refused('unrelated history')):
            with self.assertRaisesRegex(state.Refused, 'unrelated history'):
                self.host.validate(self.contract)

    def test_unchanged_method_and_current_station_rechecked_on_recovery(self):
        with patch.object(self.host, 'run') as run, patch.object(self.host, 'revision', return_value='original'), \
                patch.object(self.host, 'read', return_value=self.contract) as grant:
            run.return_value = json.dumps(self.view)
            self.host.projection(self.contract, selecting=True)
            self.assertIn('--station', run.call_args_list[0].args[0])
            grant.return_value = {**self.contract, 'commitment': 'superseded'}
            with self.assertRaisesRegex(state.Refused, 'delegation'):
                self.host.projection(self.contract, selecting=True)
            for update in [{'methodCid': 'retired'}, {'authorityCid': 'expired'}, {'commitment': 'other'},
                           {'pilot': 'planning-converges/Resiliency'}, {'truncated': True},
                           {'closureHeld': None}, {'closureHeld': True}, {'issues': {'total': 1}},
                           {'identity': {'cid': 'old', 'path': 'plan.md'}}, {'seals': None},
                           {'seals': {'edges': [{'verdict': 'stale'}]}}]:
                run.return_value = json.dumps({**self.view, **update})
                with self.assertRaises(state.Refused):
                    self.host.projection(self.contract)
            run.return_value = json.dumps(self.view)
            self.host.projection(self.contract)

    def test_advisory_peer_gap_neither_holds_local_work_nor_clears_a_required_hold(self):
        view = dict(self.view, peerWarnings={'total': 1, 'items': ['stale or incomplete disclosure']})
        with patch.object(self.host, 'run') as run:
            run.return_value = json.dumps(view)
            self.assertEqual(self.host.projection(self.contract)['peerWarnings'], view['peerWarnings'])
            for change in [{'closureHeld': True}, {'issues': {'total': 1}}]:
                run.return_value = json.dumps({**view, **change})
                with self.assertRaises(state.Refused):
                    self.host.projection(self.contract)

    def test_incomplete_projection_preserves_the_reason_for_refusal(self):
        view = dict(self.view, issues={'total': 1, 'items': ['peer support disabled']})
        with patch.object(self.host, 'run', return_value=json.dumps(view)):
            with self.assertRaisesRegex(state.Refused, '0 stations omitted, 1 issues .*peer support disabled'):
                self.host.projection(self.contract)

    def test_actor_claims_must_match_all_five_independent_sessions_and_revision(self):
        def actor(argv, root):
            session = argv[argv.index('--session') + 1]
            return json.dumps({'claim': {'session': session, 'recordCid': session, 'claimed': 'agent:' + session}})

        def accept():
            return self.host.acceptance(self.contract, self.promise, self.leaf, self.report, self.rows)

        with patch.object(self.host, 'run', side_effect=actor):
            self.assertEqual(accept(), 'reader')
            sessions = self.report['planning']['sessions']
            for role, conflict in [('reviewer', 'implementer'), ('coordinator', 'acceptor'),
                                   ('reader', 'implementer/generations/2'), ('acceptor', 'unappointed')]:
                sessions[role] = conflict
                with self.assertRaises(state.Refused):
                    accept()
                sessions[role] = role
            self.rows[0]['record']['classifiedAs'][1] = 'reason:revision=old fulfillment=made'
            with self.assertRaises(state.Refused):
                accept()
            self.rows[0]['record']['classifiedAs'][1] = 'reason:revision=delivered fulfillment=made'
            self.report['revision'] = 'newer'
            with self.assertRaises(state.Refused):
                accept()
            self.report['revision'] = 'delivered'
            self.report['planning']['reverse'] = []
            with self.assertRaisesRegex(state.Refused, 'two-way'):
                accept()

    def test_fresh_reader_and_replay_are_both_required_at_closure(self):
        evidence = [{'operation': 'read', 'session': 'reader', 'readerPassed': True, 'attempt': 1},
                    {'operation': 'again', 'session': 'independent', 'unchanged': True}]
        for receipt in evidence:
            receipt.update(runtime='claude', evidence=[{'path': 'log'}])
        with patch.object(self.host, 'projection', return_value=self.view) as project, patch.object(self.host, 'verify_attempt'), \
                patch.object(self.host, 'check_writers'), patch.object(self.host, 'verify_replay_inputs'), patch.object(self.host, 'terminal', side_effect=[
                    'Verify the next check.\nREADER_PASS',
                    'planning-converges/Lenses preserved\nother/Storage pending\nUNCHANGED']), \
                patch('shift_repair.receipt_path', return_value='reader.json'):
            self.host.completion(self.contract, evidence, 'reader', {'reader.json'}, 'approval')
            project.assert_called_once()
            with self.assertRaisesRegex(state.Refused, 'omitted current verification'):
                self.host.completion(self.contract, evidence, 'reader', set(), 'approval')
            for missing in [evidence[:1], evidence[1:], [evidence[0], {**evidence[1], 'unchanged': False}]]:
                with self.assertRaises(state.Refused):
                    self.host.completion(self.contract, missing, 'reader', {'reader.json'}, 'approval')

    def test_registered_fulfillment_pins_provider_and_refuses_a_named_override(self):
        import shift_reconcile as reconcile
        step = self.contract['steps'][3]
        argv = step['argv'] + ['--on', 'current', '--status', 'DONE', '--report', 'delivered.md', '--commit', 'new']
        with patch.object(self.host, 'claim', return_value={'recordCid': 'implementer', 'claimed': 'original'}), \
                patch.object(reconcile, 'native_context', return_value=({}, self.promise)), \
                patch.object(reconcile, 'report_identity', return_value={}):
            self.assertEqual(reconcile.dispatch_binding(self.contract, step, argv)['actor'], 'original')
            with self.assertRaisesRegex(state.Refused, 'session alone'):
                reconcile.dispatch_binding(self.contract, step, argv + ['--as', 'original'])

    def test_agent_receipt_must_match_observed_session_operation_and_transcript(self):
        session = '11111111-1111-4111-8111-111111111111'
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp) / '.claude/shifts/plan-pilot'
            op = directory / 'operations/read'
            op.mkdir(parents=True)
            log = op / 'codex-1.jsonl'
            log.write_text('\n'.join(json.dumps(e) for e in [
                {'type': 'thread.started', 'thread_id': session},
                {'type': 'item.completed', 'item': {'type': 'agent_message', 'text': 'limits\nREADER_PASS'}},
                {'type': 'turn.completed'}]))
            receipt = {'operation': 'read', 'kind': 'agent', 'session': session, 'readerPassed': True, 'runtime': 'codex',
                       'attempt': 1, 'contract_sha256': 'hash', 'revision': 'delivered',
                       'evidence': [{'path': str(log.relative_to(tmp))}]}
            state.atomic(op / 'pending.json', {**receipt, 'runtime': 'codex', 'log': log.name})
            step = {'id': 'read'}
            self.host.verify_attempt(directory, step, receipt)
            for update in [{'runtime': 'claude'}, {'session': 'spoofed'}, {'operation': 'alias'}, {'revision': 'stale'}, {'evidence': []}]:
                with self.assertRaises(state.Refused):
                    self.host.verify_attempt(directory, step, {**receipt, **update})

    def test_all_writing_attempts_must_belong_to_the_claimant(self):
        step = self.contract['steps'][0]
        self.assertEqual(self.host.writer_session(self.contract, step), 'implementer')
        with self.assertRaisesRegex(state.Refused, 'author or repair'):
            self.host.writer_session(self.contract, step, 'reviewer')
        record = {'exit': 0, 'runtime': 'claude', 'session': 'implementer', 'evidence': [{'path': 'log'}]}
        with patch('shift_ops.receipt_history', return_value=[record]), patch.object(self.host, 'session_from') as observed:
            observed.return_value = 'implementer'
            self.host.check_writers(Path.cwd(), self.contract)
            observed.return_value = 'acceptor'
            with self.assertRaisesRegex(state.Refused, 'transcript'):
                self.host.check_writers(Path.cwd(), self.contract)

    def test_isolated_reader_and_replay_cannot_inherit_write_tools_or_echo_markers(self):
        pending = {'runtime': 'claude'}
        self.contract['allowed_tools'] = ['Edit', 'Write', 'Bash(epr flow *)']
        with patch.object(Path, 'read_text', return_value='the plan'), patch.object(self.host, 'run', return_value='earlier'):
            for reader in [True, False]:
                argv, text = self.host.assessment(self.contract, pending, self.contract['steps'][-1], self.view, reader)
                self.assertNotIn('--allowedTools', argv)
                self.assertEqual(argv[argv.index('--tools') + 1], '' if reader else 'Read,Glob,Grep')
                self.assertIn('the plan', text)
                self.assertEqual('earlier' in text, not reader)
                self.assertFalse(self.host.assessment_passed('READER_PASS' if reader else 'UNCHANGED', reader, self.view))
            self.assertFalse(self.host.assessment_passed('planning-converges/Lenses fine\nUNCHANGED', False, self.view))

    def test_defer_tick_only_for_planning_and_recover_identical_command(self):
        import shift_reconcile as reconcile
        step = self.contract['steps'][3]
        ordinary = reconcile.native_argv(step, 'delivered')
        self.assertNotIn('--defer-planning-tick', ordinary)
        self.assertEqual(reconcile.native_argv(step, 'delivered', planning=True), ordinary + ['--defer-planning-tick'])

    def test_interrupted_replay_cannot_reset_its_native_baseline(self):
        pending = {'operation': 'again', 'contract_sha256': 'hash', 'revision': 'delivered'}
        with tempfile.TemporaryDirectory() as tmp, patch.object(self.host, 'flow_snapshot', return_value='original') as snapshot:
            operation = Path(tmp)
            initial = self.host.replay_baseline(self.contract, operation, pending, self.view, 'approval')
            state.atomic(operation / 'dispatch-1.json', {**pending, 'scopedFlowDigest': initial, 'acceptanceCid': 'approval'})
            self.assertEqual(self.host.replay_baseline(self.contract, operation, pending, self.view, 'approval'), initial)
            snapshot.return_value = 'extra effect'
            with self.assertRaisesRegex(state.Refused, 'inspect prior effects'):
                self.host.replay_baseline(self.contract, operation, pending, self.view, 'approval')

    def test_replay_refreshes_after_superseding_approval_or_scenario_dismissal(self):
        replay = {'operation': 'again', 'attempt': 1}
        self.view['validators'] = [{'commitment': 'scenario'}]
        rows = [{'cid': 'first', 'record': {'action': 'produce', 'resource': 'body', 'fulfills': ['scenario']}}]
        with tempfile.TemporaryDirectory() as tmp, patch.object(state, 'flow_rows', return_value=rows):
            directory = Path(tmp)
            initial = self.host.flow_snapshot(self.contract, self.view)
            state.atomic(directory / 'operations/again/dispatch-1.json',
                         {'scopedFlowDigest': initial, 'acceptanceCid': 'approval'})
            inspect = self.host.verify_replay_inputs
            inspect(directory, self.contract, replay, self.view, 'approval')
            with self.assertRaisesRegex(state.Refused, 'predates'):
                inspect(directory, self.contract, replay, self.view, 'successor')
            rows.append({'cid': 'red', 'record': {'action': 'dismiss', 'resource': 'body'}})
            with self.assertRaisesRegex(state.Refused, 'predates'):
                inspect(directory, self.contract, replay, self.view, 'approval')

    def test_extra_readonly_writer_is_refused(self):
        self.contract['steps'].insert(1, {'kind': 'agent', 'id': 'extra', 'readonly': True, 'prompt': 'extra'})
        with self.assertRaises(state.Refused):
            self.host.validate(self.contract)

    def test_replay_compares_validator_evidence_independently_of_presentation_order(self):
        with patch.object(state, 'flow_rows', return_value=[]):
            validators = [{'commitment': 'b'}, {'commitment': 'a', 'status': 'green'}]
            view = dict(self.view, validators=validators)
            initial = self.host.flow_snapshot(self.contract, view)
            validators.reverse()
            self.assertEqual(initial, self.host.flow_snapshot(self.contract, view))
            validators[0]['status'] = 'red'
            self.assertNotEqual(initial, self.host.flow_snapshot(self.contract, view))

    def test_replay_observes_new_scoped_evidence_but_ignores_unrelated_work(self):
        rows = [{'cid': 'event', 'record': {'inScopeOf': 'scope', 'fulfills': ['current']}}]
        with patch.object(state, 'flow_rows', return_value=rows):
            initial = self.host.flow_snapshot(self.contract, self.view)
            rows.append({'cid': 'unrelated', 'record': {'inScopeOf': 'scope', 'satisfies': ['other-pilot']}})
            self.assertEqual(initial, self.host.flow_snapshot(self.contract, self.view))
            rows.append({'cid': 'other-product', 'record': {'inScopeOf': 'other', 'satisfies': ['product']}})
            self.assertNotEqual(initial, self.host.flow_snapshot(self.contract, self.view))
            rows.pop()
            rows.append({'cid': 'duplicate', 'record': {'resource': 'event'}})
            self.assertNotEqual(initial, self.host.flow_snapshot(self.contract, self.view))


if __name__ == '__main__':
    unittest.main()
