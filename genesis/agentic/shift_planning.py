"""Additional, local-only obligations for planning convergence pilots.

The native resolver owns acceptance. The shift checks its narrower delegation,
the independent reader and the replay against the existing operation receipts.
"""
import hashlib
import json
from pathlib import Path

from shift_runtime import completed, events, session_from
from shift_state import Refused, planning_read_timeout, read, revision, run, under


ROLES = ('implementer', 'reviewer', 'coordinator', 'acceptor', 'reader')


def validate(contract):
    if 'planning' not in contract:
        return
    p = contract['planning']
    if (contract.get('mode') != 'local-delivery' or not isinstance(p, dict)
            or set(p) != {'plan', 'station', 'methodCid', 'authorityCid', 'coordinator', 'reader', 'replay'}
            or not all(isinstance(v, str) and v.strip() for v in p.values())
            or not p['station'].startswith('planning-converges/') or contract.get('habit') != 'planning-converges'
            or not contract.get('baseline_revision') or Path(p['plan']).is_absolute()):
        raise Refused('planning requires one local pilot, frozen source, method and appointment authority')
    under(contract['worktree'], p['plan'])
    steps = contract['steps']
    reader = next((s for s in steps if s['id'] == p['reader']), None)
    replay = steps[-1]
    authors = [s for s in steps if s['kind'] == 'agent' and not s.get('readonly')]
    commits = [s for s in steps if s['kind'] == 'commit']
    native = [s for s in steps if s['kind'] == 'native']
    if (not authors or not commits or not reader or replay['id'] != p['replay']
            or any(s['kind'] != 'agent' or s.get('readonly') is not True for s in (reader, replay))
            or replay['prompt'] != authors[0]['prompt'] or len(native) != 1
            or native[0]['argv'][:3] != ['epr', 'flow', 'fulfill']
            or '--as' in native[0]['argv'] or '--session' not in native[0]['argv']
            or native[0].get('commit_revision') is not True
            or not steps.index(authors[0]) < steps.index(commits[-1]) < steps.index(reader)
            < steps.index(native[0]) < len(steps) - 1):
        raise Refused('planning requires author, commit, independent reader, registered fulfillment and unchanged replay')


def projection(contract, *, selecting=False):
    """Read the current, station-scoped hold. Unrelated product gaps do not veto this repair."""
    root, p = contract['worktree'], contract['planning']
    if selecting:
        grant = read(under(root, contract['authority']['path']))
        if (grant.get('landing') or grant.get('household_lifecycle')
                or any(not contract.get(k) or grant.get(k) != contract[k]
                       for k in ('planning', 'commitment', 'scope_cid', 'baseline_revision', 'deadline'))
                or revision(root) != contract['baseline_revision']):
            raise Refused('planning delegation or baseline differs from this commitment')
    view = json.loads(run(['epr', 'flow', 'planning', '--on', p['plan'], '--perspective', 'focus',
                           '--dependencies', '--station', p['station'], '--json'], root,
                          timeout=planning_read_timeout(contract)))
    if (view.get('perspective') != 'focus' or view.get('pilot') != p['station']
            or view.get('scope') != p['plan'] or view.get('commitment') != contract['commitment']
            or any(view.get(k) != p[k] for k in ('methodCid', 'authorityCid'))):
        raise Refused('planning scope, method, policy or newest commitment changed')
    if view.get('closureHeld') is not False or view.get('truncated') is not False:
        raise Refused(f"planning evidence unavailable or regressed for {p['station']}; inspect --dependencies")
    return view


def claim(root, session):
    if not isinstance(session, str) or not session.strip():
        raise Refused('planning requires a registered session for each seat')
    value = json.loads(run(['epr', 'actor', 'current', '--session', session, '--json'], root)).get('claim')
    if not value or not all(value.get(k) for k in ('recordCid', 'claimed', 'session')):
        raise Refused(f'planning seat lacks a current registered claim: {session}')
    return value


def slot(slots, name):
    prefix = name + ':'
    matches = [s[len(prefix):] for s in slots if s.startswith(prefix)]
    if len(matches) != 1 or not matches[0]:
        raise Refused(f'missing or ambiguous planning evidence: {name}')
    return matches[0]


def acceptance(contract, promise, leaf, report, records):
    """Resolve identities from the event pins, never from a named actor in prose."""
    p, root = contract['planning'], contract['worktree']
    review = report.get('planning', {})
    if (any(review.get(k) != p[k] for k in ('plan', 'station', 'methodCid', 'authorityCid'))
            or any(review.get(k) != contract[k] for k in ('commitment', 'baseline_revision'))
            or review.get('fitness') not in ('retain', 'revise', 'suspend', 'retire')
            or any(not isinstance(review.get(k), list) or not review[k]
                   or not all(isinstance(v, str) and v.strip() for v in review[k]) for k in ('forward', 'reverse'))):
        raise Refused('planning acceptance lacks original scope, two-way comparison or method evaluation')
    by_id = {row['cid']: row['record'].get('classifiedAs', []) for row in records}
    appointment = by_id.get(slot(leaf, 'appointment'), [])
    fulfillment = by_id.get(slot(leaf, 'fulfillment'), [])
    technical = by_id.get(slot(leaf, 'review'), [])
    sessions = review.get('sessions', {})
    seats = {role: claim(root, sessions.get(role)) for role in ROLES}
    if (len({c['session'].split('/generations/')[0] for c in seats.values()}) != len(ROLES)
            or len({c['claimed'] for c in seats.values()}) != len(ROLES)
            or len({c['recordCid'] for c in seats.values()}) != len(ROLES)):
        raise Refused('planning requires five independent actors and native sessions')
    if (slot(appointment, 'actor-claim') != p['coordinator']
            or slot(appointment, 'appoint') != slot(leaf, 'actor-claim')
            or slot(fulfillment, 'commit') != report['revision']
            or slot(technical, 'reason').split()[:2] != ['revision=' + report['revision'],
                                                         'fulfillment=' + slot(leaf, 'fulfillment')]
            or slot(fulfillment, 'actor-claim') != promise['attribution']['actor_claim']
            or any(slot(event, 'actor-claim') != seats[role]['recordCid'] for role, event in (
                ('implementer', fulfillment), ('coordinator', appointment),
                ('reviewer', technical), ('acceptor', leaf)))):
        raise Refused('planning appointment, actor binding or delivered revision differs from accepted evidence')
    return seats['reader']['session'].split('/generations/')[0]


def terminal(runtime, log):
    answers = []
    for event in events(log):
        if runtime == 'codex' and event.get('type') == 'item.completed':
            item = event.get('item', {})
            if item.get('type') == 'agent_message':
                answers.append(item.get('text'))
        elif runtime == 'claude' and event.get('type') == 'result':
            answers.append(event.get('result'))
    return answers[-1] if answers else None


def verify_attempt(directory, step, receipt):
    """A receipt cannot substitute another agent's log, session or operation."""
    directory = directory / 'operations' / step['id']
    pending = read(directory / 'pending.json')
    runtime = pending['runtime']
    log = directory / f"{runtime}-{receipt['attempt']}.jsonl"
    marker = 'READER_PASS' if receipt.get('readerPassed') else 'UNCHANGED'
    if (runtime not in ('codex', 'claude') or pending.get('operation') != step['id']
            or pending['attempt'] != receipt['attempt'] or pending['revision'] != receipt['revision']
            or pending['contract_sha256'] != receipt['contract_sha256']
            or receipt.get('kind') != 'agent' or receipt.get('operation') != step['id']
            or not receipt.get('session') or not receipt.get('evidence')
            or log.is_symlink() or log.name != pending.get('log')
            or receipt['evidence'][0]['path'] != str(log.relative_to(directory.parents[4]))
            or not completed(runtime, log) or session_from(runtime, log) != receipt['session']
            or pending.get('session') not in (None, receipt['session'])
            or (terminal(runtime, log) or '').strip().splitlines()[-1:] != [marker]):
        raise Refused('planning operation identity or terminal evidence differs from its host receipt')


def completion(contract, evidence, reader_session, examined):
    p = contract['planning']
    latest = {r['operation']: r for r in evidence}
    reader, replay = latest.get(p['reader'], {}), latest.get(p['replay'], {})
    if not reader_session or reader.get('session') != reader_session or reader.get('readerPassed') is not True:
        raise Refused('independent reader assessment missing for this accepted revision')
    if (replay.get('unchanged') is not True or 'readerPassed' in replay
            or not replay.get('session') or replay['session'] == reader_session):
        raise Refused('unchanged autonomous replay missing for this revision')
    author = next(step for step in contract['steps'] if step['kind'] == 'agent' and not step.get('readonly'))
    directory = under(contract['worktree'], '.claude/shifts/' + contract['id'])
    for receipt in (reader, replay):
        step = next(s for s in contract['steps'] if s['id'] == receipt['operation'])
        verify_attempt(directory, step, receipt)
    from shift_repair import receipt_path
    from shift_ops import receipt_history
    for receipt in evidence:
        if receipt is reader or receipt.get('kind') == 'gate' or receipt.get('objective'):
            path = receipt_path(directory, {'id': receipt['operation']}, receipt['attempt'])
            if str(path) not in examined:
                raise Refused(f'acceptance omitted current verification receipt: {path}')
    if any(r.get('session') == reader_session for r in receipt_history(directory, contract, author)):
        raise Refused('reader session participated in authoring')
    projection(contract)


def flow_snapshot(contract):
    """Compare the scoped native record set across replay. Other shifts may append concurrently."""
    from shift_reconcile import cid_text
    from shift_state import flow_rows
    p = contract['planning']
    targets = {contract['intent'], contract['scope_cid'], contract['commitment']}
    relevant = []
    for row in flow_rows(contract['worktree']):
        record = row['record']
        links = [record.get('inScopeOf'), record.get('resource'), *(record.get('fulfills') or []),
                 *(record.get('satisfies') or [])]
        if (any(cid_text(v) in targets for v in links if isinstance(v, (str, list)))
                or p['station'] in record.get('resourceSpec', {}).get('classifiedAs', [])):
            relevant.append(row['cid'])
            targets.add(row['cid'])
    return hashlib.sha256(json.dumps(relevant).encode()).hexdigest()


def replay_baseline(contract, operation, pending):
    """A retry cannot absorb effects left by an interrupted authoring replay."""
    current = flow_snapshot(contract)
    for path in operation.glob('dispatch-*.json'):
        previous = read(path)
        if (previous.get('operation') != pending['operation']
                or previous.get('contract_sha256') != pending['contract_sha256']
                or previous.get('revision') != pending['revision']
                or previous.get('scopedFlowDigest') != current):
            raise Refused('planning replay inputs changed since dispatch; inspect prior effects')
    return current
