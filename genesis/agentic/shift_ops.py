"""Deterministic host operations and immutable evidence; arbitrary effects are not exactly-once."""
import fnmatch
import hashlib
import json
import os
import posixpath
from pathlib import Path
import re
import stat
import subprocess
import time
import uuid

import shift_planning
from shift_runtime import command, completed, prompt, session_from
from shift_lease import lease_budget, resources
from shift_evidence import oracle_proof, require_binary_evidence, require_measurements, satisfies
from shift_reconcile import commit_argv, commit_identity, dispatch_binding, native_argv, native_effect, observe_effect
from shift_repair import (eligible as repair_eligible, fingerprint, next_repair, validate_pending,
                          validate_reference, validate_spec)
from shift_state import (Refused, atomic, authority, ci_policy, digest, finite_number, load, lock, native_context,
                         read, require_acceptance, revision, run, under, completion_phase, validate_mode)


KINDS = {'agent', 'measure', 'gate', 'household', 'lifecycle', 'native', 'commit', 'land', 'push', 'ci'}

# Contract flow-note-relay@1 (SHIFT.md "Notes from a sandboxed step"): an agent step's sandbox admits
# its worktree, not the device flow store, so `epr flow note` there leaves a request in this
# directory and the launcher records it after the step. Only `epr flow note` is ever run from one.
NOTE_RELAY_ENV = 'EPR_FLOW_NOTE_RELAY'
NOTE_RELAY_CONTRACT = 'flow-note-relay@1'
NOTE_RELAY_TIMEOUT = 300
# A relayed request asks for one finding or correction; these bound what one step can make the
# launcher read and run.
NOTE_RELAY_MAX_REQUESTS = 32
NOTE_RELAY_MAX_REQUEST_BYTES = 64 * 1024
NOTE_RELAY_MAX_REASON_BYTES = 16 * 1024
# The longest request file name the launcher touches; a longer one is refused by name, unrun.
NOTE_RELAY_MAX_NAME_BYTES = 128
# The largest outcome the launcher writes or reads back; its output is cut to keep under it.
NOTE_RELAY_MAX_OUTCOME_BYTES = 4 * NOTE_RELAY_MAX_REQUEST_BYTES
NOTE_RELAY_MAX_OUTPUT_BYTES = 16 * 1024
# The largest file a relayed note's --on may name (the verb reads it whole, outside the sandbox).
NOTE_RELAY_MAX_TARGET_BYTES = 16 * 1024 * 1024
# The time one drain may take in all; requests not reached when it is spent are refused.
NOTE_RELAY_DRAIN_BUDGET = 600
# What a relayed request may ask, and nothing else (SHIFT.md "Notes from a sandboxed step").
# No --closes: closing a note is a disposition a step states in its report, recorded from outside.
NOTE_RELAY_FLAGS = ('--on', '--kind', '--reason')
NOTE_RELAY_REQUIRED = ('--on', '--kind', '--reason')
NOTE_RELAY_KINDS = ('observation', 'correction')
# epr's own session for a Codex step it cannot read from the runtime's environment:
# `<runtime id>-<pid>-<start ticks>` (elohim/eprfs/device-runtime/src/session.rs).
CODEX_FALLBACK_SESSION = re.compile(r'codex-[1-9][0-9]*-[0-9]+')


def validate_steps(spec):
    ci_policy(spec)
    validate_spec(spec)
    resources(spec.get('measurement_resource'))
    env = spec.get('workload_env', {})
    if (not isinstance(env, dict) or not set(env) <= {'MESH_DIR', 'MESH_TRANSPORT_BACKEND', 'CARGO_TARGET_POOL_FAMILY'}
            or not all(isinstance(v, str) for v in env.values())):
        raise Refused('workload environment may only pin mesh root/transport and cargo family')
    seen = set()
    for step in spec['steps']:
        resources(step.get('resource'))
        ident = step.get('id', '')
        if not ident or not ident.replace('-', '').isalnum() or ident in seen:
            raise Refused('step ids must be unique alphanumeric/hyphen identifiers')
        seen.add(ident)
        kind = step.get('kind')
        if kind not in KINDS:
            raise Refused(f'unknown operation kind: {kind}')
        if kind == 'agent':
            if not isinstance(step.get('prompt'), str) or not step['prompt'].strip():
                raise Refused('agent step requires a frozen prompt')
        elif kind in {'measure', 'household', 'lifecycle', 'native', 'ci'}:
            if kind == 'measure' and step.get('objective') is True:
                continue
            argv = step.get('argv')
            if not isinstance(argv, list) or not argv or not all(isinstance(v, str) for v in argv):
                raise Refused('host operation requires a frozen argv array')
            if kind == 'native' and argv[:2] != ['epr', 'flow']:
                raise Refused('native operation must use epr flow')
            if kind == 'native':
                native_argv(step, 'revision-read-at-dispatch')
            if kind == 'lifecycle' and not (argv[:3] == ['just', 'mesh', 'storage-restart']
                                            and len(argv) > 3
                                            and set(argv[3:]) <= {'matthew', 'jessica', 'james'}):
                raise Refused('host lifecycle permits only declared household storage restarts')
        elif kind == 'gate' and step.get('project') not in spec['verification']:
            raise Refused('gate must name a manifest-selected verification project')
        if kind in {'household', 'ci'} and not isinstance(step.get('proof'), str):
            raise Refused('household/CI operations require a declared structured oracle proof')
        if kind == 'household' and (not step.get('oracle') or not step.get('binary')):
            raise Refused('household operation requires an oracle and built/running binary binding')
    if not spec['steps']:
        raise Refused('no operations declared')
    shift_planning.validate(spec)


def op_dir(directory, step):
    return directory / 'operations' / step['id']


def receipt_history(directory, contract, step):
    operation = op_dir(directory, step)
    paths = list(operation.glob('receipt-*.json'))
    if (operation / 'receipt.json').exists():
        paths.append(operation / 'receipt.json')
    values = {}
    for path in paths:
        value = read(path)
        if value['operation'] != step['id'] or value['contract_sha256'] != digest(directory / 'contract.json'):
            raise Refused('operation receipt belongs to another contract')
        budget = lease_budget(step.get('resource'))
        if value.get('exit') == 0 and budget is not None:
            if (not finite_number(value.get('started')) or not finite_number(value.get('finished'))
                    or not 0 <= value['finished'] - value['started'] < budget):
                raise Refused('successful operation receipt exceeded or lacks its original lease budget')
        for source in value['evidence']:
            evidence = under(contract['worktree'], source['path'])
            # A relay stays writable by later steps: its files are read as the drain reads them,
            # so a request swapped for a FIFO reads as changed and never blocks.
            relayed = any(part.startswith('note-relay-') for part in Path(source['path']).parts[:-1])
            found = digest_regular(evidence, relay_file_limit(evidence.name)) if relayed else digest(evidence)
            if found != source['sha256']:
                raise Refused(f"changed receipt evidence: {source['path']}")
        if value.get('repair_for') is not None:
            validate_reference(directory, contract, value['repair_for'])
        attempt = value.get('attempt')
        if attempt is None:
            # Read the original receipt format, without rewriting its bytes.
            logs = [re.search(r'(?:host|claude|codex)-(\d+)\.(?:log|jsonl)$', source['path'])
                    for source in value['evidence']]
            ids = {int(match[1]) for match in logs if match}
            attempt = ids.pop() if len(ids) == 1 else 1
        if type(attempt) is not int or attempt < 1 or attempt in values:
            raise Refused('ambiguous operation receipt attempt')
        if path.name != 'receipt.json' and path.name != f'receipt-{attempt}.json':
            raise Refused('receipt filename differs from its attempt')
        values[attempt] = {**value, 'attempt': attempt}
    return [values[attempt] for attempt in sorted(values)]


def receipts(directory, contract):
    # Validate all history, but only the latest attempt can authorize a next step.
    values = []
    for step in contract['steps']:
        history = receipt_history(directory, contract, step)
        if history:
            values.append(history[-1])
    return values


def save_receipt(operation, result):
    path = operation / 'receipt.json'
    if path.exists():
        path = operation / f"receipt-{result['attempt']}.json"
    atomic(path, result, exclusive=True)


def retryable(step):
    return step['kind'] in {'agent', 'gate'} or (step['kind'] == 'measure' and step.get('readonly') is True)


def retry_budget(contract, attempt):
    limit = contract['objective'].get('budget', {}).get('iterations')
    if type(limit) is not int or limit < 1 or attempt > limit:
        raise Refused('frozen objective iteration budget exhausted or missing')


def objective_history(directory, contract):
    return [{**row, 'objective': True} for step in contract['steps'] if step.get('objective') is True
            for row in receipt_history(directory, contract, step)]


def needs_stability(directory, contract, delivered):
    try:
        require_measurements(contract, objective_history(directory, contract), delivered)
        return False
    except Refused:
        return True


def stability_retry(directory, contract, delivered):
    candidates = []
    for step in contract['steps']:
        if step.get('objective') is True and step.get('readonly') is True:
            history = receipt_history(directory, contract, step)
            if history and history[-1]['exit'] == 0:
                candidates.append((history[-1], step))
    if not candidates or not needs_stability(directory, contract, delivered):
        return None
    latest, step = min(candidates, key=lambda pair: pair[0]['finished'])
    retry_budget(contract, latest['attempt'] + 1)
    return step


def next_operation(directory, contract, checkpoint):
    """Select only a new operation, proven completion, or bounded safe retry."""
    authority(directory, contract, checkpoint)
    repair = next_repair(directory, contract, checkpoint)
    if repair:
        return repair
    current = revision(contract['worktree'])
    for step in contract['steps']:
        if step['kind'] in {'land', 'push'}:
            repeat = stability_retry(directory, contract, current)
            if repeat:
                return repeat
        history = receipt_history(directory, contract, step)
        latest = history[-1] if history else None
        operation = op_dir(directory, step)
        pending = read(operation / 'pending.json') if (operation / 'pending.json').exists() else None
        if latest and pending is None:
            raise Refused('operation receipt has no durable pending identity')
        if latest and pending and latest['attempt'] > pending['attempt']:
            raise Refused('receipt is newer than durable operation identity')
        if pending and (latest is None or pending['attempt'] > latest['attempt']):
            if not (operation / f"dispatch-{pending['attempt']}.json").exists():
                return step
            if step['kind'] == 'agent':
                # Drain what the dead attempt left before judging the budget, so the last attempt
                # in it still has its requests recorded.
                reconcile_operation(directory, contract, step, checkpoint)
                retry_budget(contract, pending['attempt'] + 1)
                return step
            reconcile_operation(directory, contract, step, checkpoint)
            latest = receipt_history(directory, contract, step)[-1]
        if latest is None:
            return step
        stale = latest['revision'] != current and (step['kind'] == 'gate' or
                                                 (step['kind'] == 'measure' and step.get('readonly') is True))
        if latest['exit'] != 0 or stale:
            if not retryable(step):
                raise Refused(f"operation failed: {step['id']}; side effects require independent inspection")
            retry_budget(contract, latest['attempt'] + 1)
            return step
    return stability_retry(directory, contract, current)


def require_delivery_evidence(directory, contract, delivered, *, published=False):
    validate_mode(contract)
    local = contract['mode'] == 'local-delivery'
    if local:
        if published:
            raise Refused('local-delivery cannot establish publication')
        if (revision(contract['worktree']) != delivered
                or not clean(contract['worktree'], contract, include_submodules=True)):
            raise Refused('local delivery requires the exact clean committed revision')
        if not contract['verification']:
            raise Refused('local delivery requires declared owner gates')
    context = require_acceptance(contract, delivered)
    evidence = [r for r in receipts(directory, contract)
                if r['exit'] == 0 and r['revision'] == delivered and r['clean']]
    if 'planning' in contract:
        shift_planning.completion(contract, evidence, context['readerSession'], context['examined'], context['acceptanceCid'])
    projects = {r.get('project') for r in evidence if r['kind'] == 'gate'}
    if not set(contract['verification']) <= projects:
        raise Refused('required gate receipts missing for exact delivered revision')
    kinds = {r['kind'] for r in evidence}
    if not local and 'household' not in kinds:
        raise Refused('matching household receipt missing')
    require_measurements(contract, objective_history(directory, contract), delivered)
    for step in contract['steps']:
        if step['kind'] == 'household':
            require_binary_evidence(directory, step, delivered)
    if published and not {'land', 'push', 'ci'} <= kinds:
        raise Refused('authorized publication or downstream CI receipt missing')


def require_completion(directory, contract, delivered):
    """Revalidate the frozen delivery boundary both at completion and on resume."""
    validate_mode(contract)
    if contract['mode'] != 'rehearsal':
        require_delivery_evidence(directory, contract, delivered,
                                  published=contract['mode'] == 'delivery')
    return completion_phase(contract)


def observer_paths(contract):
    return contract.get('observer_paths', [])


def clean(root, contract=None, *, include_submodules=False):
    allowed = observer_paths(contract or {})
    submodules = '--ignore-submodules=none' if include_submodules else '--ignore-submodules=dirty'
    result = subprocess.run(['git', 'status', '--porcelain', submodules],
                            cwd=root, text=True, capture_output=True, check=True)
    return all(row.startswith(' M ') and row[3:] in allowed for row in result.stdout.splitlines())


def scoped_changes(contract):
    root = contract['worktree']
    paths = run(['git', 'diff', '--name-only', contract['baseline_revision']], root).splitlines()
    paths += run(['git', 'ls-files', '--others', '--exclude-standard'], root).splitlines()
    observers = set(observer_paths(contract))
    staged = run(['git', 'diff', '--cached', '--name-only'], root).splitlines()
    if observers.intersection(staged):
        raise Refused('generated observer state is staged; preserve it outside the product commit')
    paths = [p for p in paths if p not in observers]
    scopes = contract['objective']['scope']['paths']
    outside = [p for p in paths if not any(fnmatch.fnmatchcase(p, scope) for scope in scopes)]
    if outside:
        raise Refused(f'changes outside frozen scope: {outside}')
    return sorted(set(paths))


def host_argv(directory, contract, state, step):
    validate_mode(contract, step)
    kind, root = step['kind'], contract['worktree']
    authority(directory, contract, state, publication=kind in {'land', 'push'})
    if kind == 'lifecycle':
        grant = read(under(root, contract['authority']['path']))
        if grant.get('household_lifecycle') is not True:
            raise Refused('household lifecycle authorization absent')
    if kind == 'gate':
        return ['just', 'gate', step['project']]
    if kind == 'measure' and step.get('objective') is True:
        return ['sh', '-c', contract['objective']['measure']['run']]
    if kind == 'native':
        return native_argv(step, revision(root), planning='planning' in contract)
    if kind == 'commit':
        paths = scoped_changes(contract)
        if not paths:
            raise Refused('commit operation has no scoped changes')
        staged = set(run(['git', 'diff', '--cached', '--name-only'], root).splitlines())
        if not staged <= set(paths):
            raise Refused('index contains paths outside this scoped commit')
        run(['git', 'add', '--', *paths], root)
        pending = read(op_dir(directory, step) / 'pending.json')
        return commit_argv(contract, step, pending['attempt'])
    if kind in {'land', 'push'}:
        delivered = revision(root)
        scoped_changes(contract)
        if not clean(root, contract):
            raise Refused('publication requires a clean scoped revision')
        require_delivery_evidence(directory, contract, delivered)
        # Normal ff-only update in the owning target checkout; never reset another session's WIP.
        landing = Path(contract['landing_worktree']).resolve()
        if not clean(landing):
            raise Refused('landing checkout has existing edits; preserve them')
        if run(['git', 'branch', '--show-current'], landing) != 'dev':
            raise Refused('landing checkout is not on dev')
        if kind == 'land':
            return ['git', '-C', str(landing), 'merge', '--ff-only', delivered]
        if revision(landing) != delivered:
            raise Refused('dev does not name the accepted delivered revision')
        return ['git', '-C', str(landing), 'push', 'origin', 'dev:dev']
    return step['argv']


def reconcile_operation(directory, contract, step, checkpoint=None):
    """Recognize narrowly inspectable side effects. Never re-run arbitrary shell on a guess."""
    operation = op_dir(directory, step)
    pending = read(operation / 'pending.json')
    checkpoint = checkpoint or load(directory)[1]
    validate_mode(contract, step)
    authority(directory, contract, checkpoint, publication=step['kind'] in {'land', 'push'})
    if pending['contract_sha256'] != digest(directory / 'contract.json'):
        raise Refused('pending operation contract changed')
    validate_pending(directory, contract, checkpoint, step, pending)
    if step['kind'] == 'agent':
        # Its dispatch is durable and its launcher is gone, so the step has ended: every child is
        # spawned to die with the launcher (spawn_owned, pdeathsig), and recovery runs only after
        # that. Record what the step left waiting for the drain the dead launcher never reached.
        # An attempt with no finished receipt is settled here, by its own drain: every refusal
        # beside its requests is named, once, by writing that attempt's own failed receipt, and so
        # is a late request its step left in an earlier relay (that drain runs nothing). A finished
        # attempt's relays are left to the next attempt's drain, which names a late request
        # against that attempt.
        finished = any(row['attempt'] == pending['attempt']
                       for row in receipt_history(directory, contract, step))
        sources, refusals = [], []
        for attempt in ([] if finished else range(1, pending['attempt'] + 1)):
            runtime, expected, observed = relay_sessions(operation, pending, attempt)
            found, refused = drain_note_relay(contract, operation, note_relay_dir(operation, attempt),
                                              runtime=runtime, expected=expected, observed=observed,
                                              own=attempt == pending['attempt'])
            sources += found
            refusals += [refused] if refused else []
        refusal = '; '.join(refusals) or None
        runtime = pending['runtime']
        session = session_from(runtime, operation / pending['log']) or pending.get('resume_session')
        if refusal:
            if not finished:
                settle_refused_attempt(directory, contract, step, pending, sources, refusal, session)
            raise Refused(f'{refusal}; the outcome beside each request is kept for inspection')
        if session and pending.get('session') and session != pending['session']:
            raise Refused('agent session evidence conflicts with saved exact session')
        if session:
            return session
        raise Refused('agent dispatch uncertain with no durable session id; inspect runtime records')
    dispatch_path = operation / f"dispatch-{pending['attempt']}.json"
    dispatch = read(dispatch_path)
    if (step['kind'] == 'native' and 'planning' in contract and dispatch.get('writerHandoff')
            and not (operation / f"host-{pending['attempt']}.log").exists()):
        raise Refused(f"registered implementer must run just dev shift fulfill {contract['id']} in its own session")
    if dispatch.get('repair_for') != pending.get('repair_for'):
        raise Refused('repair dispatch identity conflicts with its prepared failure reference')
    if step['kind'] not in {'commit', 'land', 'push'} and not (
            step['kind'] == 'native' and dispatch.get('argv', [])[:3] == ['epr', 'flow', 'fulfill']):
        raise Refused(f"unresolved side effect: {step['id']}; inspect evidence before any retry")
    if step['kind'] in {'land', 'push'}:
        if revision(contract['worktree']) != pending['revision']:
            raise Refused('publication recovery cannot bless a different revision')
        expected = host_argv(directory, contract, checkpoint, step)
        if dispatch.get('argv') != expected:
            raise Refused('publication dispatch changed')
    if step['kind'] == 'commit':
        commit_identity(contract, step, pending, dispatch)
        if not clean(contract['worktree'], contract):
            raise Refused('commit dispatch changed or source tree is dirty')
        scoped_changes(contract)
    witness = observe_effect(directory, contract, checkpoint, step, pending, dispatch)
    sources = [dispatch_path, witness]
    if step['kind'] == 'native':
        report = dispatch['native_binding']['report']
        original = under(contract['worktree'], report['path'])
        if digest(original) != report['sha256']:
            raise Refused('original fulfillment report changed before recovery receipt')
        sources.append(original)
    if (operation / pending['log']).exists():
        sources.append(operation / pending['log'])
    delivered = revision(contract['worktree']) if step['kind'] == 'commit' else pending['revision']
    result = {'operation': step['id'], 'kind': step['kind'], 'project': step.get('project'),
              'contract_sha256': pending['contract_sha256'], 'attempt': pending['attempt'],
              'exit': 0, 'revision': delivered, 'clean': clean(contract['worktree'], contract),
              'started': pending['prepared_at'], 'finished': time.time(), 'session': None,
              'recovered': True, 'evidence': [
                  {'path': str(path.relative_to(contract['worktree'])), 'sha256': digest(path)} for path in sources]}
    if pending.get('repair_for'):
        result['repair_for'] = pending['repair_for']
    save_receipt(operation, result)
    return 'receipt'


def settle_refused_attempt(directory, contract, step, pending, sources, refusal, session):
    """The failed receipt of an attempt whose launcher died before its drain, written when recovery
    finds a refused or failed request beside it: the refusal counts against that attempt alone."""
    operation = op_dir(directory, step)
    paths = ([operation / pending['log']] if (operation / pending['log']).exists() else []) + list(sources)
    result = {'operation': step['id'], 'kind': step['kind'], 'project': step.get('project'),
              'contract_sha256': pending['contract_sha256'], 'attempt': pending['attempt'], 'exit': 125,
              'objective': step.get('objective') is True, 'revision': revision(contract['worktree']),
              'clean': clean(contract['worktree'], contract), 'started': pending['prepared_at'],
              'finished': time.time(), 'session': session, 'recovered': True, 'refusal': refusal,
              'evidence': [{'path': str(path.relative_to(contract['worktree'])), 'sha256': digest(path)}
                           for path in paths]}
    if pending.get('repair_for'):
        result['repair_for'] = pending['repair_for']
        result['changed_source'] = fingerprint(contract) != pending['source_before']
    if repair_eligible(step):
        result['verification_failure'] = True
    save_receipt(operation, result)


def note_relay_dir(operation, attempt):
    return operation / f'note-relay-{attempt}'


def relayed_note_args(args):
    """The argv tail the launcher builds for a request's arguments: a finding or a correction.

    Parsed strictly against NOTE_RELAY_FLAGS: each flag at most once, its value the next
    argument, no `--flag=value`, no positional, no value that reads as a flag. The request's
    list is never passed through; the launcher writes every argument itself.
    """
    if not isinstance(args, list) or not all(isinstance(arg, str) for arg in args):
        raise Refused('request arguments are not a list of strings')
    values, index = {}, 0
    while index < len(args):
        flag = args[index]
        if flag not in NOTE_RELAY_FLAGS:
            raise Refused(f'a relayed note may carry only {", ".join(NOTE_RELAY_FLAGS)}; '
                          f'{flag!r} is made from outside the sandbox')
        if flag in values:
            raise Refused(f'a relayed note names {flag} once')
        if index + 1 >= len(args):
            raise Refused(f'{flag} needs a value')
        value = args[index + 1]
        if value.startswith('--') or not value:
            # epr reads --root and --json wherever they stand, so no value may read as a flag.
            raise Refused(f'{flag} value {value[:40]!r} is empty or reads as a flag')
        values[flag] = value
        index += 2
    missing = [flag for flag in NOTE_RELAY_REQUIRED if flag not in values]
    if missing:
        raise Refused(f'a relayed note needs {", ".join(missing)}')
    if values['--kind'] not in NOTE_RELAY_KINDS:
        raise Refused(f"a relayed note is a finding or a correction (--kind {'|'.join(NOTE_RELAY_KINDS)}), "
                      f"never {values['--kind']!r}")
    if len(values['--reason'].encode()) > NOTE_RELAY_MAX_REASON_BYTES:
        raise Refused(f'--reason exceeds {NOTE_RELAY_MAX_REASON_BYTES} bytes')
    tail = []
    for flag in NOTE_RELAY_FLAGS:
        if flag in values:
            tail += [flag, values[flag]]
    return tail


def relayed_session(runtime, session, *, expected=None, observed=None):
    """The session a relayed note is recorded under: always the launcher's, never the step's word.

    Claude: the launcher assigned it (`--session-id`, or the session it resumes), so the request
    must carry exactly that, and the note is recorded under it. Codex: the note is recorded under
    the thread id the launcher observed for this attempt. The request's own session is checked for
    form only (the observed thread, or epr's fallback `codex-<pid>-<start>` when the runtime
    exported none) and is never passed on; with no observed thread the request is refused. Any
    other runtime refuses.
    """
    if not isinstance(session, str) or not session.strip():
        raise Refused('request carries no session')
    if runtime == 'claude':
        if not expected or session != expected:
            raise Refused(f'request session {session[:96]!r} is not the session the launcher gave this step')
        return expected
    if runtime == 'codex':
        if not observed:
            raise Refused('no Codex thread was observed for this attempt; the launcher records a relayed note '
                          'only under the thread it observed')
        if session != observed and not CODEX_FALLBACK_SESSION.fullmatch(session):
            raise Refused(f'request session {session[:96]!r} is neither the observed thread nor a Codex session of '
                          'the form codex-<pid>-<start>')
        return observed
    raise Refused(f'no relayed session is admitted for runtime {runtime!r}')


def check_note_request(contract, request, *, runtime, expected=None, observed=None):
    """The checks a request passes before the launcher runs anything for it; the argv it runs."""
    if not isinstance(request, dict) or request.get('contract') != NOTE_RELAY_CONTRACT:
        raise Refused(f'not a {NOTE_RELAY_CONTRACT} request')
    worktree = request.get('worktree')
    if not isinstance(worktree, str) or Path(worktree).resolve() != Path(contract['worktree']).resolve():
        raise Refused(f"request root {str(worktree)[:200]!r} is not this contract's worktree")
    tail = relayed_note_args(request.get('args'))
    session = relayed_session(runtime, request.get('session'), expected=expected, observed=observed)
    return ['epr', 'flow', 'note', *tail, '--session', session, '--json']


def open_relay(contract, operation, relay):
    """A descriptor on `relay`, opened one component at a time below the worktree with no link
    followed, after checking that it is the launcher's: a directory directly inside `operation`."""
    worktree = Path(contract['worktree'])
    if Path(relay).parent != Path(operation) or not Path(relay).name.startswith('note-relay-'):
        raise Refused(f'{relay} is not a relay of operation {operation}')
    try:
        parts = Path(relay).relative_to(worktree).parts
    except ValueError:
        raise Refused(f'relay {relay} is outside the worktree') from None
    fd = os.open(worktree, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        for part in parts:
            try:
                child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=fd)
            except OSError as error:
                raise Refused(f'relay {relay} failed its directory check at {part!r}: {error.strerror}') from None
            os.close(fd)
            fd = child
    except BaseException:
        os.close(fd)
        raise
    return fd


def digest_regular(path, limit):
    """The sha256 of a regular file of at most `limit` bytes, opened as the drain opens relay
    files (no link followed at the last component, no blocking on a FIFO), or None when it is
    anything else or larger."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC)
    except OSError:
        return None
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            return None
        value, size = hashlib.sha256(), 0
        while chunk := os.read(fd, min(1024 * 1024, limit + 1 - size)):
            size += len(chunk)
            if size > limit:
                return None
            value.update(chunk)
        return value.hexdigest()
    finally:
        os.close(fd)


def relay_file_limit(name):
    """The bound the drain reads a relay file within: an outcome, or a request."""
    return NOTE_RELAY_MAX_OUTCOME_BYTES if name.endswith('.outcome.json') else NOTE_RELAY_MAX_REQUEST_BYTES


def note_target(worktree, on):
    """The `--on` value the launcher checks and passes to epr. An absolute value strictly under the
    worktree becomes its worktree-relative form; any other value is returned unchanged.

    The reduction is lexical only, with no lookup: after normalising, the value must start with a
    worktree path (`worktree` is one path or several spellings of it) and a separator. The
    worktree itself, a value that only shares a prefix of its name, one that leaves it (`/wt/../x`)
    and any other absolute value are refused, as is a value holding a NUL."""
    shown = repr(on[:200])
    if '\0' in on:
        raise Refused(f'--on {shown} holds a NUL')
    if not posixpath.isabs(on):
        return on
    normal = posixpath.normpath(on)
    for root in ([worktree] if isinstance(worktree, str) else worktree):
        root = posixpath.normpath(root)
        if normal.startswith(root + '/') and normal != root + '/':
            return normal[len(root) + 1:]
    raise Refused(f'--on {shown} is absolute and not a path under the worktree; '
                  'the launcher only looks inside it')


def check_note_target(worktree, on):
    """When `on` names an existing path in the worktree, it must be a regular file of at most
    NOTE_RELAY_MAX_TARGET_BYTES: the verb reads it whole, outside the sandbox. An address that
    names no path (a station, a CID, a gap id) passes; epr resolves it.

    Nothing outside the worktree is looked at: an absolute value, or one that leaves the
    worktree lexically, is refused before any lookup, and an in-worktree path is reached one
    component at a time below the worktree without following a link, so an outcome tells a step
    nothing about a path outside it."""
    shown = repr(on[:200])
    normal = posixpath.normpath(on) if on else '.'
    if posixpath.isabs(on) or normal == '..' or normal.startswith('../'):
        raise Refused(f'--on {shown} is absolute or leaves the worktree; the launcher only looks inside it')
    parts = [] if normal == '.' else normal.split('/')
    fd = os.open(worktree, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        for index, part in enumerate(parts):
            try:
                info = os.stat(part, dir_fd=fd, follow_symlinks=False)
            except (FileNotFoundError, NotADirectoryError):
                return
            except (OSError, ValueError) as error:
                raise Refused(f'--on {shown} cannot be inspected ({type(error).__name__})') from None
            if stat.S_ISLNK(info.st_mode):
                raise Refused(f'--on {shown} is reached through a link; the launcher does not run it')
            if index == len(parts) - 1:
                break
            if not stat.S_ISDIR(info.st_mode):
                return  # names no path; epr resolves or refuses it
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=fd)
            os.close(fd)
            fd = child
        else:
            info = os.fstat(fd)  # the worktree itself
    finally:
        os.close(fd)
    if not stat.S_ISREG(info.st_mode):
        raise Refused(f'--on {shown} names a path that is not a regular file '
                      '(a FIFO, device or directory); the launcher does not run it')
    if info.st_size > NOTE_RELAY_MAX_TARGET_BYTES:
        raise Refused(f'--on {shown} names a file larger than {NOTE_RELAY_MAX_TARGET_BYTES} bytes')


def read_relay_file(directory_fd, name, limit):
    """A regular file in the relay, never a link, FIFO or directory, read within `limit` bytes."""
    status = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
    if not stat.S_ISREG(status.st_mode):
        raise Refused('not a regular file')
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC, dir_fd=directory_fd)
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise Refused('not a regular file')
        data = b''
        while len(data) <= limit:
            chunk = os.read(fd, limit + 1 - len(data))
            if not chunk:
                break
            data += chunk
    finally:
        os.close(fd)
    if len(data) > limit:
        raise Refused(f'larger than {limit} bytes')
    return data


def outcome_bytes(value):
    """An outcome serialized within NOTE_RELAY_MAX_OUTCOME_BYTES, so the drain and the receipt
    history can always read back what the launcher wrote: output is cut first, then the argv."""
    def encode(item):
        return (json.dumps(item, indent=2, sort_keys=True) + '\n').encode()
    data = encode(value)
    if len(data) <= NOTE_RELAY_MAX_OUTCOME_BYTES:
        return data
    value = {**value, 'truncated': True}
    for key in ('stdout', 'stderr'):
        if isinstance(value.get(key), str):
            value[key] = value[key][:NOTE_RELAY_MAX_OUTPUT_BYTES]
    data = encode(value)
    if len(data) <= NOTE_RELAY_MAX_OUTCOME_BYTES:
        return data
    # Still too large: keep only short strings and scalars. Six bytes is the widest a character
    # escapes to, so what is left is always within the bound.
    value.pop('argv', None)
    value = {key: (item[:NOTE_RELAY_MAX_OUTPUT_BYTES // 6] if isinstance(item, str) else item)
             for key, item in value.items() if isinstance(item, (str, int, float, bool, type(None)))}
    return encode(value)


def write_relay_outcome(directory_fd, name, value):
    """Create `name` whole and once in the checked relay: never through a link, never over a file."""
    data = outcome_bytes(value)
    temporary = f'.{name}.{os.getpid()}.tmp'
    fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600,
                 dir_fd=directory_fd)
    try:
        try:
            view = memoryview(data)
            while view:
                view = view[os.write(fd, view):]
            os.fsync(fd)
        finally:
            os.close(fd)
        os.link(temporary, name, src_dir_fd=directory_fd, dst_dir_fd=directory_fd, follow_symlinks=False)
    finally:
        try:
            os.unlink(temporary, dir_fd=directory_fd)
        except FileNotFoundError:
            pass
    os.fsync(directory_fd)


class RelayWriteFailed(Exception):
    """An outcome the launcher could not write; its request has no outcome for the next drain."""


def drain_note_request(contract, directory_fd, name, *, worktree, environment, runtime, expected,
                       observed, own, left):
    """Handle one request of a checked relay. Returns (drained, wrote, entry): whether an outcome
    was already beside it, whether this drain wrote one, and its evidence and refusal (None when
    it was recorded). Only an attempt's own drain (`own`) runs a request; any other drain gives a
    request it finds without an outcome a refusal outcome and runs nothing."""
    outcome_name = name[:-len('.json')] + '.outcome.json'
    try:
        status = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
        regular = stat.S_ISREG(status.st_mode) and status.st_size <= NOTE_RELAY_MAX_REQUEST_BYTES
    except FileNotFoundError:
        regular = False
    try:
        os.stat(outcome_name, dir_fd=directory_fd, follow_symlinks=False)
        drained = True
    except FileNotFoundError:
        drained = False
    wrote = False
    if not drained:
        outcome = {'contract': NOTE_RELAY_CONTRACT, 'request': name}
        if not own:
            outcome.update(exit=None, record_cid=None,
                           refusal='has no outcome from its attempt\'s own drain and is not run by this drain: '
                                   'only an attempt\'s own drain runs its requests')
        else:
            try:
                try:
                    # Any failure to read or parse is a refusal of this request, a
                    # RecursionError from deeply nested JSON included.
                    request = json.loads(read_relay_file(directory_fd, name, NOTE_RELAY_MAX_REQUEST_BYTES))
                    argv = check_note_request(contract, request, runtime=runtime, expected=expected,
                                              observed=observed)
                except Refused:
                    raise
                except Exception as error:  # noqa: BLE001 - the request is untrusted input
                    raise Refused(f'cannot be read as a request ({type(error).__name__}: {error})') from error
                # An absolute target under the worktree is checked and recorded in its relative form.
                index = argv.index('--on') + 1
                argv[index] = note_target((posixpath.normpath(contract['worktree']), str(worktree)), argv[index])
                outcome['argv'] = argv
                remaining = left()
                if remaining <= 0:
                    raise Refused(f"the drain's time budget of {NOTE_RELAY_DRAIN_BUDGET} s was spent "
                                  'before this request was reached')
                check_note_target(worktree, argv[index])
                proc = subprocess.run(argv, cwd=worktree, env=environment, text=True,
                                      capture_output=True, timeout=min(NOTE_RELAY_TIMEOUT, remaining))
                outcome.update(exit=proc.returncode, stdout=proc.stdout, stderr=proc.stderr, record_cid=None)
                if proc.returncode == 0:
                    try:
                        cid = json.loads(proc.stdout).get('record_cid')
                        outcome['record_cid'] = cid if isinstance(cid, str) else None
                    except Exception:  # noqa: BLE001 - no CID read is no CID
                        pass
            except Exception as error:  # noqa: BLE001 - every failure here is this request's refusal
                outcome.update(exit=None, refusal=str(error), record_cid=None)
        try:
            write_relay_outcome(directory_fd, outcome_name, outcome)
            wrote = True
        except FileExistsError:
            pass  # another drain, or the step, made this name first; it is read as found
        except OSError as error:
            raise RelayWriteFailed(f'its outcome could not be written ({error.strerror or error}); '
                                   'the next drain finds it without one') from error
    entry = {'evidence': [], 'refusal': None}
    try:
        outcome = json.loads(read_relay_file(directory_fd, outcome_name, NOTE_RELAY_MAX_OUTCOME_BYTES))
        if not isinstance(outcome, dict):
            raise ValueError('not an object')
    except Exception as error:  # noqa: BLE001 - an outcome the step may have planted
        entry['refusal'] = f'its outcome cannot be read ({type(error).__name__}: {str(error)[:200]})'
        return drained, wrote, entry
    if outcome.get('exit') != 0 or not outcome.get('record_cid'):
        entry['refusal'] = outcome.get('refusal') or f"epr flow note exited {outcome.get('exit')}"
    entry['evidence'] = [name] * regular + [outcome_name]
    return drained, wrote, entry


def drain_note_relay(contract, operation, relay, *, runtime, expected=None, observed=None, own=True,
                     clock=time.monotonic):
    """Record, from outside the sandbox, each note the step deferred; whatever the step's exit.

    Returns the evidence paths (each regular request beside its outcome) and a refusal naming the
    requests that failed a check or whose verb failed, or None. A request is drained at most once:
    its outcome is created whole and exclusively, and a request whose outcome exists is never run
    again, so a launcher that dies mid-drain and a recovery that drains again write no note twice.

    `own` says this drain settles the relay's own attempt (the drain after that attempt's step, or
    the recovery of an attempt with no finished receipt). Only such a drain runs requests. It names
    every refusal beside the requests, a relay that is not the launcher's own directory (nothing
    is then run or written), the request names longer than NOTE_RELAY_MAX_NAME_BYTES and the
    requests past NOTE_RELAY_MAX_REQUESTS (both left unrun, with no outcome). Any other drain, of
    an earlier and finished attempt, runs nothing: a request it finds there without an outcome
    (written later, or one whose outcome write failed) gets a refusal outcome and is named, against the
    attempt now running. Otherwise it names only a refusal it wrote itself: what the earlier
    attempt was refused for counts against that attempt, never a later one. Nothing raised while
    one request is handled leaves the drain (drain_note_request).

    Before a request runs, a `--on` that names an existing path must be a small regular file
    (check_note_target). One drain takes at most NOTE_RELAY_DRAIN_BUDGET seconds by `clock`: a
    request is given no more than what is left, and requests not reached when it is spent get a
    refusal outcome saying so.
    """
    if not os.path.lexists(relay):
        return [], None
    try:
        directory_fd = open_relay(contract, operation, relay)
    except Refused as error:
        return [], (f'note relay {relay}: {error}' if own else None)
    worktree = Path(contract['worktree']).resolve()
    environment = {key: value for key, value in os.environ.items() if key != NOTE_RELAY_ENV}
    evidence, refusals = [], []
    deadline = clock() + NOTE_RELAY_DRAIN_BUDGET
    try:
        names = sorted(name for name in os.listdir(directory_fd)
                       if name.endswith('.json') and not name.startswith('.') and not name.endswith('.outcome.json'))
        # A name the launcher could not give an outcome beside is never touched: refused by name.
        long = [name for name in names if len(os.fsencode(name)) > NOTE_RELAY_MAX_NAME_BYTES]
        names = [name for name in names if name not in long]
        if long and own:
            refusals.append(f'note relay holds request names longer than {NOTE_RELAY_MAX_NAME_BYTES} bytes; unrun: '
                            + ', '.join(f'{name[:40]}…' for name in long[:4])
                            + (f' and {len(long) - 4} more' if len(long) > 4 else ''))
        over = names[NOTE_RELAY_MAX_REQUESTS:]
        if over and own:
            refusals.append(f'note relay holds more than {NOTE_RELAY_MAX_REQUESTS} requests; unrun: '
                            + ', '.join(over[:8]) + (f' and {len(over) - 8} more' if len(over) > 8 else ''))
        for name in names[:NOTE_RELAY_MAX_REQUESTS]:
            # Nothing raised while one request is handled leaves the drain: it is that request's
            # refusal and the drain goes on (an interrupt or exit still propagates).
            try:
                _, wrote, entry = drain_note_request(
                    contract, directory_fd, name, worktree=worktree, environment=environment,
                    runtime=runtime, expected=expected, observed=observed, own=own,
                    left=lambda: deadline - clock())
            except Exception as error:  # noqa: BLE001 - the relay is untrusted input
                # Named by the attempt's own drain, and by any drain that found no outcome beside
                # the request and could not write one. An earlier attempt's request whose state
                # cannot be read stays unnamed, so it can never block every later attempt.
                if own or isinstance(error, RelayWriteFailed):
                    refusals.append(f'note relay request {name}: could not be handled '
                                    f'({type(error).__name__}: {str(error)[:200]})')
                continue
            evidence += [Path(relay) / item for item in entry['evidence']]
            if entry['refusal'] and (own or wrote):
                refusals.append(f"note relay request {name}: {entry['refusal']}")
    finally:
        os.close(directory_fd)
    return evidence, '; '.join(refusals) or None


def relay_sessions(operation, pending, attempt):
    """For `attempt` of this operation: its runtime, the session the launcher gave the step
    (Claude) and the session it observed in that attempt's transcript. An attempt with no
    prepared record left has the current runtime and no known session."""
    record = pending
    if attempt != pending['attempt']:
        prior = operation / f'prior-{attempt}.json'
        record = read(prior) if prior.exists() else None
    if record is None:
        return pending['runtime'], None, None
    log = operation / record['log']
    observed = session_from(record['runtime'], log) if log.exists() else None
    return record['runtime'], record.get('session'), observed or record.get('resume_session')


def fulfill_planning(directory):
    """Run one prepared native step from its registered writer's process tree."""
    with lock(directory / 'execution.lock', blocking=False):
        contract, state = load(directory)
        if 'planning' not in contract or contract['mode'] != 'local-delivery':
            raise Refused('writer handoff requires a local planning shift')
        pins = contract.get('driver', {})
        if not {'shift.py', 'shift_ops.py', 'shift_planning.py'} <= pins.keys() or any(
                digest(directory / 'driver' / name) != pin or digest(Path(__file__).parent / name) != pin
                for name, pin in pins.items()):
            raise Refused('writer handoff requires the original frozen launcher bytes')
        authority(directory, contract, state)
        shift_planning.validate(contract)
        step = next(s for s in contract['steps'] if s['kind'] == 'native')
        operation = op_dir(directory, step)
        pending = read(operation / 'pending.json')
        dispatch = read(operation / f"dispatch-{pending['attempt']}.json")
        root = contract['worktree']
        delivered = revision(root)
        if (dispatch.get('writerHandoff') is not True or pending['operation'] != step['id']
                or pending['contract_sha256'] != digest(directory / 'contract.json')
                or pending['revision'] != delivered or pending.get('repair_for')
                or any(dispatch.get(k) != pending[k] for k in ('operation', 'revision', 'contract_sha256', 'attempt'))
                or receipt_history(directory, contract, step)):
            raise Refused('no current unfulfilled writer dispatch')
        run(['epr', 'session', 'validate', '--session', shift_planning.implementer(contract)], root)
        shift_planning.check_writers(directory, contract)
        shift_planning.projection(contract)
        gates = set()
        for previous in contract['steps']:
            if previous == step:
                break
            history = receipt_history(directory, contract, previous)
            if not history or history[-1]['exit'] != 0:
                raise Refused('writer handoff lacks a successful prerequisite')
            if previous['kind'] == 'gate' or previous['id'] == contract['planning']['reader']:
                if not history[-1]['clean'] or history[-1]['revision'] != delivered:
                    raise Refused('writer handoff has stale verification')
                if previous['kind'] == 'gate':
                    gates.add(previous['project'])
        if not contract['verification'] or not set(contract['verification']) <= gates:
            raise Refused('writer handoff requires all owner gates')
        require_measurements(contract, objective_history(directory, contract), delivered)
        _, promise = native_context(contract)
        if promise.get('fulfillments') != []:
            raise Refused('inspect existing fulfillment before recovery')
        argv = native_argv(step, delivered, planning=True)
        binding = dispatch_binding(contract, step, argv)
        if (dispatch['argv'] != argv or dispatch['native_binding'] != binding
                or not clean(root, contract, include_submodules=True) or revision(root) != delivered
                or digest(under(root, binding['report']['path'])) != binding['report']['sha256']):
            raise Refused('writer handoff changed after verification')
        # Exclusive creation also fences an interrupted attempt. On recovery only
        # the existing native observation path may establish that the effect ran.
        if pending['log'] != f"host-{pending['attempt']}.log":
            raise Refused('writer handoff log does not match this attempt')
        with (operation / pending['log']).open('xb') as log:
            remaining = authority(directory, contract, state)
            subprocess.run(argv, cwd=root, stdout=log, stderr=subprocess.STDOUT,
                           timeout=remaining, check=True)
        reconcile_operation(directory, contract, step, state)
        return {'shift': contract['id'], 'operation': step['id'], 'observed': True}


def execute(directory, step_id):
    """Run as a guardian-owned worker, independent of the controller's lifetime."""
    contract, state = load(directory)
    step = next(s for s in contract['steps'] if s['id'] == step_id)
    operation = op_dir(directory, step)
    pending = read(operation / 'pending.json')
    if pending['contract_sha256'] != digest(directory / 'contract.json'):
        raise Refused('pending operation contract changed')
    validate_pending(directory, contract, state, step, pending)
    if pending.get('repair_for'):
        selected = next_repair(directory, contract, state)
        if selected is None or selected['id'] != step_id or selected.get('repair_for') != pending['repair_for']:
            raise Refused('pending repair is not the current authorized failure response')
    before = revision(contract['worktree'])
    is_clean = clean(contract['worktree'], contract)
    planning = contract.get('planning', {})
    replay = step_id == planning.get('replay')
    reader = step_id == planning.get('reader')
    if planning and (step['kind'] in {'native', 'commit'} or reader or replay):
        view = shift_planning.projection(contract)
        if step['kind'] == 'native':
            shift_planning.check_writers(directory, contract)
            if not is_clean or before != pending['revision']:
                raise Refused('planning fulfillment requires the clean verified revision')
        authority(directory, contract, state)
    if planning and step['kind'] == 'commit' and is_clean and before == pending['revision'] == contract['baseline_revision']:
        # The author may have found the source already reconciled. No mutation
        # is dispatched, so an interruption before save can safely recheck HEAD.
        if not scoped_changes(contract):
            save_receipt(operation, {**pending, 'kind': 'commit', 'clean': True, 'exit': 0,
                                     'unchanged': True, 'started': pending['prepared_at'],
                                     'finished': time.time(), 'evidence': []})
            return
    if replay:
        acceptance_cid = require_acceptance(contract, before)['acceptanceCid']
        if not is_clean or before != pending['revision']:
            raise Refused('planning replay needs the unchanged clean revision')
        ledger = shift_planning.replay_baseline(contract, operation, pending, view, acceptance_cid)
        authority(directory, contract, state)
    if reader or replay:
        argv, text = shift_planning.assessment(contract, pending, step, view, reader)
    elif step['kind'] == 'agent':
        argv = command(pending['runtime'], session=pending.get('resume_session'),
                       fresh_id=pending.get('session'), tools=contract['allowed_tools'],
                       readonly=step.get('readonly', False))
        text = prompt(contract, step, directory)
        if (planning and 'sourceRevision' in contract['planning']
                and step['id'] == next(s['id'] for s in contract['steps']
                                      if s['kind'] == 'agent' and not s.get('readonly'))):
            text += '\nOriginal plan (historical evidence only)\n' + shift_planning.original_plan(contract)
        if pending.get('repair_for'):
            text += '\n\nFrozen repair instruction: ' + contract['repair']['prompt']
            text += '\nInspect this failed verification receipt and its raw evidence: ' + json.dumps(pending['repair_for'])
    else:
        argv = host_argv(directory, contract, state, step)
        text = None
    # Persist dispatch intent BEFORE Popen. A crash in the following window is explicitly uncertain.
    dispatch = {
        'argv': argv, 'operation': step_id, 'revision': before, 'time': time.time(),
        'contract_sha256': pending['contract_sha256'], 'attempt': pending['attempt'],
        'native_binding': dispatch_binding(contract, step, argv),
        'repair_for': pending.get('repair_for'),
    }
    if replay:
        dispatch['scopedFlowDigest'] = ledger
        dispatch['acceptanceCid'] = acceptance_cid
    dispatch_path = operation / f"dispatch-{pending['attempt']}.json"
    if planning and step['kind'] == 'native':
        dispatch['writerHandoff'] = True
    atomic(dispatch_path, dispatch, exclusive=True)
    if dispatch.get('writerHandoff'):
        raise Refused(f"registered implementer must run just dev shift fulfill {contract['id']} in its own session")
    relay = note_relay_dir(operation, pending['attempt'])
    with open(operation / pending['log'], 'ab', buffering=0) as output:
        from shift_supervisor import spawn_owned
        environment = {**os.environ, 'SHIFT_CONTRACT_SHA256': pending['contract_sha256'],
                       'SHIFT_OPERATION': step_id, 'SHIFT_ATTEMPT': str(pending['attempt']),
                       'SHIFT_PREPARED_AT': str(pending['prepared_at']), 'SHIFT_REVISION': before}
        environment.pop(NOTE_RELAY_ENV, None)
        if step['kind'] == 'agent' and not (reader or replay):
            # Each writing runtime gets the relay; only a step the device store refuses uses it. A
            # recovered re-dispatch of the same attempt keeps its earlier requests; none reruns.
            relay.mkdir(mode=0o700, exist_ok=True)
            environment[NOTE_RELAY_ENV] = str(relay)
        if step.get('proof'):
            environment['SHIFT_PROOF_PATH'] = str(under(contract['worktree'], step['proof']))
        process = spawn_owned(argv, cwd=contract['worktree'], stdin=subprocess.PIPE,
                              stdout=output, stderr=subprocess.STDOUT, env=environment)
        process.communicate(text.encode() if text is not None else None)
        os.fsync(output.fileno())
    after = revision(contract['worktree'])
    session = session_from(pending['runtime'], operation / pending['log']) if step['kind'] == 'agent' else None
    exit_code = process.returncode
    if step['kind'] == 'agent' and exit_code == 0 and not completed(pending['runtime'], operation / pending['log']):
        exit_code = 125
    finished = time.time()
    budget = lease_budget(step.get('resource'))
    lease_expired = budget is not None and finished - pending['prepared_at'] >= budget
    if lease_expired:
        exit_code = 125
    result = {
        'operation': step_id, 'kind': step['kind'], 'project': step.get('project'),
        'contract_sha256': pending['contract_sha256'], 'attempt': pending['attempt'], 'exit': exit_code,
        'objective': step.get('objective') is True,
        'revision': after, 'clean': is_clean and clean(contract['worktree'], contract) and before == after,
        'started': pending['prepared_at'], 'finished': finished, 'session': session,
        'evidence': [{'path': str((operation / pending['log']).relative_to(contract['worktree'])),
                      'sha256': digest(operation / pending['log'])}],
    }
    if lease_expired:
        result['refusal'] = 'operation lease expired before completion'
    if step['kind'] == 'agent':
        result['runtime'] = pending['runtime']
        # Only this attempt's own drain runs requests and names every refusal beside them. Draining
        # an earlier relay runs nothing and carries its requests and outcomes into this receipt;
        # what an earlier attempt was refused for counts against that attempt. A request found
        # there without an outcome (written later by this attempt's step, or its outcome write
        # failed) is not run by this drain; it is refused and named against this attempt.
        sources, refusals = [], []
        for earlier in range(1, pending['attempt'] + 1):
            runtime, expected, observed = relay_sessions(operation, pending, earlier)
            found, refused = drain_note_relay(contract, operation, note_relay_dir(operation, earlier),
                                              runtime=runtime, expected=expected, observed=observed,
                                              own=earlier == pending['attempt'])
            sources += found
            refusals += [refused] if refused else []
        refusal = '; '.join(refusals) or None
        for source in sources:
            result['evidence'].append({'path': str(source.relative_to(contract['worktree'])),
                                       'sha256': digest(source)})
        if refusal and result['exit'] == 0:
            result.update(exit=125, refusal=refusal)
        elif refusal:
            result['refusal'] = '; '.join(filter(None, [result.get('refusal'), refusal]))
    if planning and step['kind'] == 'agent' and not step.get('readonly') and session != shift_planning.implementer(contract):
        result.update(exit=125, refusal='planning author did not resume the bound session')
    if (reader or replay) and result['exit'] == 0:
        result['evidence'].append({'path': str(dispatch_path.relative_to(contract['worktree'])),
                                   'sha256': digest(dispatch_path)})
        answer = shift_planning.terminal(pending['runtime'], operation / pending['log'])
        marker = 'UNCHANGED' if replay else 'READER_PASS'
        if (not result['clean'] or not session or not shift_planning.assessment_passed(answer, reader, view)
                or (replay and ledger != shift_planning.flow_snapshot(contract, view))):
            result.update(exit=125, refusal=f'planning {step_id} lacks clean {marker} evidence')
        else:
            result['unchanged' if replay else 'readerPassed'] = True
    if pending.get('repair_for'):
        result['repair_for'] = pending['repair_for']
        if step['kind'] == 'agent':
            result['changed_source'] = fingerprint(contract) != pending['source_before']
    if step.get('artifact') and exit_code == 0:
        result['artifact'] = {'path': step['artifact'], 'sha256': digest(step['artifact'])}
    if dispatch['native_binding'] is not None and exit_code == 0:
        try:
            effect, context = native_effect(contract, dispatch)
            snapshot = operation / f"native-{pending['attempt']}.json"
            atomic(snapshot, {'effect': effect, 'native_context': context}, exclusive=True)
            if digest(under(contract['worktree'], effect['report']['path'])) != effect['report']['sha256']:
                raise Refused('original fulfillment report changed before receipt')
            for source in [dispatch_path, snapshot, under(contract['worktree'], effect['report']['path'])]:
                result['evidence'].append({'path': str(source.relative_to(contract['worktree'])),
                                           'sha256': digest(source)})
        except (Refused, OSError, ValueError, KeyError) as error:
            result.update(exit=125, refusal=str(error))
    if step.get('objective') is True and exit_code == 0:
        try:
            value = float((operation / pending['log']).read_text().strip())
            if not satisfies(value, contract['objective']['baseline']):
                raise ValueError('objective regression floor violated')
            result['measurement'] = value
            if not satisfies(value, contract['objective']['target']):
                raise ValueError('objective target not met')
        except (ValueError, KeyError) as error:
            result.update(exit=126, refusal=str(error))
    if step['kind'] in {'household', 'ci'} and exit_code == 0:
        try:
            proof = oracle_proof(contract, step, after, pending)
            snapshot = operation / f"proof-{pending['attempt']}.json"
            atomic(snapshot, proof, exclusive=True)
            result['evidence'].append({'path': str(snapshot.relative_to(contract['worktree'])), 'sha256': digest(snapshot)})
            result['evidence'].extend(proof['evidence'])
        except (Refused, OSError, ValueError, KeyError) as error:
            result.update(exit=125, refusal=str(error))
    if repair_eligible(step) and result['exit'] != 0:
        result['verification_failure'] = True
    result['finished'] = time.time()
    if budget is not None and result['finished'] - pending['prepared_at'] >= budget:
        result.update(exit=125, refusal='operation lease expired before completion')
    save_receipt(operation, result)


def prepare(directory, contract, state, step):
    validate_mode(contract, step)
    authority(directory, contract, state)
    repair_target = step.get('repair_for')
    if repair_target is not None:
        validate_pending(directory, contract, state, step, {'repair_for': repair_target}, prepared=False)
        expected = next_repair(directory, contract, state)
        if expected is None or expected['id'] != step['id'] or expected.get('repair_for') != repair_target:
            raise Refused('repair edge is not the current authorized failure response')
    operation = op_dir(directory, step)
    operation.mkdir(parents=True, exist_ok=True)
    pending_file = operation / 'pending.json'
    prior = read(pending_file) if pending_file.exists() else None
    runtime = 'claude' if step['id'] == contract.get('planning', {}).get('reader') else state['runtime']
    session = None
    attempt = 1
    if prior:
        if prior['contract_sha256'] != digest(directory / 'contract.json'):
            raise Refused('pending operation contract changed')
        validate_pending(directory, contract, state, step, prior)
        if not (operation / f"dispatch-{prior['attempt']}.json").exists():
            # Preparation is not dispatch. A controller can die before a worker ever
            # reaches Popen; do not resume a Claude UUID that was only reserved locally.
            if prior['runtime'] == runtime:
                if prior.get('repair_for') != repair_target:
                    raise Refused('pending repair identity differs from selected edge')
                if prior['attempt'] > 1:
                    retry_budget(contract, prior['attempt'])
                return prior
            attempt = prior['attempt'] + 1
            archive = operation / f"preparation-{prior['attempt']}.json"
            if archive.exists():
                if read(archive) != prior:
                    raise Refused('preparation history conflicts with pending operation')
            else:
                atomic(archive, prior, exclusive=True)
            prior = None
    if prior:
        attempt = prior['attempt'] + 1
        retry_budget(contract, attempt)
        history = receipt_history(directory, contract, step)
        completed_attempt = next((r for r in history if r['attempt'] == prior['attempt']), None)
        if completed_attempt:
            stale = completed_attempt['revision'] != revision(contract['worktree']) and step['kind'] != 'agent'
            repeat = (step.get('objective') is True and step.get('readonly') is True
                      and needs_stability(directory, contract, revision(contract['worktree'])))
            repairing = repair_target is not None and completed_attempt.get('repair_for') != repair_target
            if (not retryable(step) and not (step['kind'] == 'commit' and repairing)) or (
                    completed_attempt['exit'] == 0 and not stale and not repeat and not repairing):
                raise Refused('completed operation cannot be replayed')
        elif step['kind'] != 'agent':
            reconcile_operation(directory, contract, step, state)
            raise Refused('operation reconciled; select the next operation without dispatching it again')
        if step['kind'] == 'agent':
            previous_session = reconcile_operation(directory, contract, step, state)
            if prior['runtime'] == runtime:
                session = previous_session
        # Cross-runtime recovery deliberately starts a fresh conversation, same evidence.
    if attempt > 1:
        retry_budget(contract, attempt)
    session = shift_planning.writer_session(contract, step, session)
    pending = {
        'operation': step['id'], 'contract_sha256': digest(directory / 'contract.json'),
        'attempt': attempt, 'runtime': runtime, 'resume_session': session,
        'session': session or (str(uuid.uuid4()) if runtime == 'claude' else None),
        'revision': revision(contract['worktree']), 'prepared_at': time.time(),
        'log': f'{runtime}-{attempt}.jsonl' if step['kind'] == 'agent' else f'host-{attempt}.log',
    }
    if repair_target is not None:
        pending['repair_for'] = repair_target
        if step['kind'] == 'agent':
            pending['source_before'] = (prior['source_before'] if prior and prior.get('repair_for') == repair_target
                                        else fingerprint(contract))
    if prior:
        archive = operation / f'prior-{attempt - 1}.json'
        if archive.exists():
            if read(archive) != prior:
                raise Refused('attempt history conflicts with pending operation')
        else:
            atomic(archive, prior, exclusive=True)
    atomic(pending_file, pending)
    return pending
