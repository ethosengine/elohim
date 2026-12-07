"""Bounded native transport and private delivery journal for the stasis adapters.

P2P: Private (B), keyed by session/incident and atomic delivery sequence. No DHT
entry, head, zome, HTTP route or sync projection; zero head-plane cost. Native
events.jsonl remains the source for classification, presence and budgets.
delivery.jsonl is an append-only outbox/receipt stream under the SAME journal.lock.
It is deliberately separate: session-event v1 has no live delivery vocabulary,
and a would-have record must never become an executable request.
Retire this transport when the native journal owns delivery and its receipts.
"""

from contextlib import contextmanager
import datetime as dt
import fcntl
import hashlib
import importlib.util
from itertools import islice
import json
import math
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[2]
POLICY = '.epr-meta/elohim/policies/dialogue-stasis-policy.json'
PARK = ('parked as stasis `{}`. Do not retry this effect by any tool or spelling. '
        'Continue independent authorized work. Guidance will arrive.')
_HOOK_DEADLINE = None


def set_hook_deadline(deadline):
    """Cap every child of a synchronous hook at the hook's remaining budget."""
    global _HOOK_DEADLINE
    _HOOK_DEADLINE = deadline


def _bounded_timeout(timeout):
    if _HOOK_DEADLINE is None:
        return timeout
    return min(timeout, max(0, _HOOK_DEADLINE - time.monotonic()))


def mode():
    value = os.environ.get('STASIS_LADDER', 'shadow')
    return value if value in {'off', 'live'} else 'shadow'


def bounded(argv, *, cwd, timeout, payload=None, env=None):
    """The resolver AND its evaluator descend from this killable process group."""
    timeout = _bounded_timeout(timeout)
    if timeout <= 0:
        return None, ''
    process = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               text=True, start_new_session=True)
    try:
        out, _ = process.communicate(payload, timeout=max(.001, timeout))
        return process.returncode, out
    except subprocess.TimeoutExpired:
        return None, ''
    finally:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        try:
            # Bounded: a grandchild that left the group could hold a pipe open past the hook's limit.
            process.communicate(timeout=0.5)
        except subprocess.TimeoutExpired:
            pass


def native(repo, args, payload=None, timeout=2):
    """Resolve via epr_client in the bounded child, never in the hook process."""
    try:
        code, out = bounded([sys.executable, str(Path(__file__).resolve()),
                             'native', *args], cwd=repo, timeout=timeout,
                            payload=json.dumps(payload) if payload is not None else None)
        value = json.loads(out) if code == 0 else None
        return value if isinstance(value, dict) else None
    except (OSError, ValueError, TypeError):
        return None


def pinned(status):
    return (isinstance(status, dict) and status.get('policyState') == 'pinned-match'
            and isinstance(status.get('policyCid'), str) and bool(status['policyCid']))


def snapshot(repo, root, session, timeout=2):
    """Read the exact policy around native verification; never calculate a second CID."""
    return answered_snapshot(repo, root, session, timeout)[0]


def answered_snapshot(repo, root, session, timeout=2):
    """(snapshot, answered): answered is False only when native gave no answer at all.

    A pinned answer over unchanged policy bytes is remembered beside the session's journal
    (pin_verdict); any other answer native gives, or bytes that moved under the read, forget it.
    A read that fails or times out changes neither and is the only case a caller may recall for.
    """
    directory = Path(root) / session
    try:
        path = Path(repo) / POLICY
        before = path.read_bytes() if path.exists() else None
        value = native(repo, ['status', '--session', session, '--journal-root', str(root),
                              '--json'], timeout=timeout)
        if value is None:
            return None, False
    except (OSError, ValueError):
        return None, False
    # Native answered. From here nothing may hand the caller a recall: a failure is an answer
    # that could not be checked, and it forgets the remembered verdict too.
    try:
        after = path.read_bytes() if path.exists() else None
        if before != after or (pinned(value) and before is None):
            remember_pin(directory, None, None)
            return None, True
        remember_pin(directory, before, value)
        return {**value, '_policy': json.loads(before) if before else {}}, True
    except (OSError, ValueError, TypeError):
        remember_pin(directory, None, None)
        return None, True


PIN_VERDICT = 'pin-verdict.json'
# Kept back from the native read in delivery for the recall, the journal write and the print.
DELIVERY_RESERVE_S = 0.15
# Guidance rows delivered by one hook call; the rest arrive at the next calls.
DELIVERY_ROWS_PER_CALL = 8
# A recalled verdict is used only over a delivery journal no larger than this.
RECALL_JOURNAL_BYTES = 256 * 1024


def directory_bytes(directory):
    """Size of the session's delivery journal; unknown counts as too large."""
    try:
        return (directory / 'delivery.jsonl').stat().st_size
    except FileNotFoundError:
        return 0
    except OSError:
        return RECALL_JOURNAL_BYTES + 1


def pin_verdict_seconds():
    """STASIS_PIN_VERDICT_S bounds how long a remembered native pin verdict may stand in."""
    try:
        return max(0.0, float(os.environ.get('STASIS_PIN_VERDICT_S', '3600')))
    except ValueError:
        return 3600.0


def remember_pin(directory, policy_bytes, value):
    """Keep native's own verdict, bound to the exact policy bytes it read; never derive one."""
    try:
        target = directory / PIN_VERDICT
        if not pinned(value) or policy_bytes is None:
            target.unlink(missing_ok=True)
            return
        if not directory.is_dir():
            return
        row = {'version': 1, 'policyState': value['policyState'], 'policyCid': value['policyCid'],
               'policyDigest': hashlib.sha256(policy_bytes).hexdigest(), 'at': time.time()}
        temp = directory / f'.{PIN_VERDICT}.{os.getpid()}'
        temp.write_text(json.dumps(row, separators=(',', ':')))
        os.replace(temp, target)
    except (OSError, ValueError, TypeError):
        pass


def recalled_pin(repo, root, session):
    """A native pinned-match verdict still standing for the policy bytes on disk now, else None.

    Only delivery reads it (advice, receipts, the parked-ask batch, a recorded answer): it
    carries no presence, so a stalled-Stop block never rests on it, and nothing that denies,
    parks or wakes reads it.
    """
    try:
        row = json.loads(read_evidence(Path(root) / session / PIN_VERDICT, 4096))
        at = row.get('at') if isinstance(row, dict) else None
        if (not isinstance(row, dict) or type(row.get('version')) is not int or row['version'] != 1
                or row.get('policyState') != 'pinned-match'
                or not isinstance(row.get('policyCid'), str) or not row['policyCid']
                or not isinstance(row.get('policyDigest'), str)
                or type(at) not in (int, float) or not math.isfinite(at)):
            return None
        policy = (Path(repo) / POLICY).read_bytes()
        age = time.time() - at
        if (row['policyDigest'] != hashlib.sha256(policy).hexdigest()
                or not 0 <= age <= pin_verdict_seconds()):
            return None
        return {'policyState': 'pinned-match', 'policyCid': row['policyCid'], 'sessions': [],
                '_policy': json.loads(policy), '_recalled': True}
    except (OSError, ValueError, TypeError, KeyError, OverflowError):
        return None


def session_status(status, session):
    return next((s for s in (status or {}).get('sessions', [])
                 if s.get('session') == session), {})


def presence(status, session):
    value = session_status(status, session).get('presence', {})
    # Native Presence serializes its basis flat; sensor envelopes nest it.
    return {'disposition': value.get('disposition', 'unknown'),
            'basis': value.get('basis', {
                'lastWitnessedAgeSeconds': value.get('lastWitnessedAgeSeconds'),
                'rulingRef': value.get('rulingRef')})}


@contextmanager
def delivery_lock(directory, read_limit=None):
    with (directory / 'journal.lock').open('a') as lock:
        # Hook delivery must not wait behind a coordinator's bounded berth write.
        # The coordinator already owns the lock and uses Delivery directly.
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield Delivery(directory, read_limit=read_limit)


class Delivery:
    """Caller holds journal.lock. Receipts are claimed before external delivery.

    At most once is intentional: death after claim is unconfirmed delivery, never
    a second alert or Stop block. No acknowledgement creates execution authority.
    """
    def __init__(self, directory, read_limit=None):
        self.path = directory / 'delivery.jsonl'
        self.rows = []
        if self.path.exists():
            raw_text = self.path.read_text() if read_limit is None else read_evidence(self.path, read_limit)
            for raw in raw_text.splitlines():
                self.rows.append(json.loads(raw))  # corruption fails open, never replay

    def add(self, kind, key, **fields):
        if any(r['key'] == key for r in self.rows):
            return None
        row = {'version': 1, 'seq': len(self.rows) + 1, 'kind': kind,
               'key': key, 'at': time.time(), **fields}
        with self.path.open('a') as stream:
            stream.write(json.dumps(row, separators=(',', ':'), allow_nan=False) + '\n')
            stream.flush()
            os.fsync(stream.fileno())
        self.rows.append(row)
        return row

    def add_all(self, entries):
        """Append several rows in one write and one fsync; nothing is kept if the write fails.

        entries: (kind, key, fields) triples. Returns the rows written, or None on a failed
        write or when every key is already present.
        """
        rows, seq, keys = [], len(self.rows), {r['key'] for r in self.rows}
        for kind, key, fields in entries:
            if key in keys:
                continue
            seq += 1
            keys.add(key)
            rows.append({'version': 1, 'seq': seq, 'kind': kind, 'key': key, 'at': time.time(), **fields})
        if not rows:
            return None
        data = ''.join(json.dumps(row, separators=(',', ':'), allow_nan=False) + '\n'
                       for row in rows).encode()
        # Unbuffered, so nothing can be written again after a failure is taken back.
        try:
            fd = os.open(self.path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
        except OSError:
            return None
        try:
            start = os.fstat(fd).st_size
            try:
                view = memoryview(data)
                while view:
                    view = view[os.write(fd, view):]
                os.fsync(fd)
            except OSError:
                # Bytes may have reached the file before the failure: take them back, so a
                # failed claim leaves no receipt for a row that was never printed.
                try:
                    os.ftruncate(fd, start)
                except OSError:
                    # Could not take them back: they may stand as claims, so the caller prints
                    # them (at most once, as add() does), never claims without printing.
                    self.rows.extend(rows)
                    return rows
                return None
        except OSError:
            return None
        finally:
            os.close(fd)
        self.rows.extend(rows)
        return rows

    def pending(self):
        parks = {}
        terminal = {r['incidentId'] for r in self.rows if r['kind'] == 'park-state'
                    and r['state'] in {'answered', 'withdrawn', 'expired'}}
        for row in self.rows:
            if row['kind'] == 'park' and row['incidentId'] not in terminal:
                parks[row['incidentId']] = row
            elif row['kind'] == 'park-detail' and row['incidentId'] in parks:
                parks[row['incidentId']] = {**parks[row['incidentId']], 'ask': row['ask']}
            elif row['kind'] == 'park-state' and row['state'] in {'answered', 'withdrawn', 'expired'}:
                parks.pop(row['incidentId'], None)
        return list(parks.values())

    def news(self, reader):
        consumed = {r['deliverySeq'] for r in self.rows if r['kind'] == 'receipt'
                    and r['reader'] == reader}
        # An incident whose dialog already closed has nothing left to say.
        ended = {r['incidentId'] for r in self.rows if r['kind'] == 'ladder-ended'}
        return [r for r in self.rows if r['kind'] in {'guidance', 'PushNotification'}
                and r['seq'] not in consumed and r.get('agentId', 'main') == reader
                and r.get('incidentId') not in ended]

    def park(self, iid, cid, agent='main', summary='A step is awaiting steward guidance.',
             ask='Resolve this parked step? Recommendation: keep it parked pending fresh validation.'):
        return self.add('park', f'park:{iid}', incidentId=iid, policyCid=cid,
                        agentId=agent, summary=summary, ask=ask,
                        recommendation='Keep parked until fresh authority and permission checks pass.')


def context(event, message):
    if event == 'UserPromptSubmit':
        return message
    return json.dumps({'hookSpecificOutput': {'hookEventName': event,
                                              'additionalContext': message}})


def question_answered(payload):
    response = payload.get('tool_response')
    return (payload.get('hook_event_name') == 'PostToolUse'
            and payload.get('tool_name') == 'AskUserQuestion' and not payload.get('is_error')
            and isinstance(response, dict) and not response.get('is_error')
            and isinstance(response.get('answers'), dict) and bool(response['answers']))


def read_evidence(path, limit=2 * 1024 * 1024):
    """Only bounded regular files; a broken log is missing proof, never green."""
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
    with os.fdopen(fd, 'rb') as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError('non-regular evidence')
        raw = stream.read(limit + 1)
    if len(raw) > limit:
        raise ValueError('evidence exceeds read budget')
    return raw.decode('utf-8')


def stop_history(journal):
    remaining, events = 2 * 1024 * 1024, []
    for path in journal.segments() + ([journal.path] if journal.path.exists() else []):
        raw = read_evidence(path, remaining)
        remaining -= len(raw.encode())
        events.extend(json.loads(line) for line in raw.splitlines() if line.strip())
    return events


def gate_reason(common, head):
    """Read gate-live's shared worktree root and final exit verdicts, not RED hints.

    gate-live.mjs: liveRoot/openRun/closeRun; gate-runner.mjs: gate-verdict.
    A newer incomplete/deferred run vetoes an older green for the same HEAD.
    """
    directory = Path(common).parent / '.eprfs/status/gate-live/runs'
    candidates, remaining = [], 2 * 1024 * 1024
    deadline = time.monotonic() + .15
    paths = list(islice(directory.iterdir(), 129))
    if len(paths) > 128:
        raise ValueError('gate evidence exceeds read budget')
    for path in paths:
        if time.monotonic() >= deadline:
            raise ValueError('gate evidence exceeds time budget')
        if path.suffix != '.jsonl':
            continue
        # Read every retained log: unreadable evidence cannot hide a newer red.
        raw = read_evidence(path, remaining)
        remaining -= len(raw.encode())
        rows = [json.loads(line) for line in raw.splitlines() if line.strip()]
        opened = rows[0]
        if opened['kind'] != 'run-open':
            raise ValueError('missing run-open')
        if opened['candidate']['sha'] == head:
            at = dt.datetime.fromisoformat(opened['at'].replace('Z', '+00:00')).timestamp()
            candidates.append((at, path.stat().st_mtime_ns, path.name, rows))
    if not candidates:
        return 'gate: no run for ' + head[:12]
    rows = max(candidates, key=lambda item: item[:3])[3]
    verdicts = [r for r in rows if r['kind'] == 'gate-verdict']
    red = sorted({r['project'] for r in verdicts if r['verdict']['exit'] != 0})
    if red:
        return 'gate: red on ' + ', '.join(red)
    if any(r['verdict'].get('deferred') or r.get('status') == 'Unanswered' for r in verdicts):
        return 'gate: deferred or unanswered'
    closed = rows[-1]
    if closed['kind'] != 'run-close':
        return 'gate: unfinished on ' + head[:12]
    if closed['outcome'] not in {'passed', 'gates-passed'}:
        return 'gate: ' + closed['outcome'] + ' on ' + head[:12]
    if closed.get('deferred', 0):
        return 'gate: deferred projects'
    if not verdicts:
        return 'gate: no project verdicts'
    return None


def checkout_evidence(cwd, events, now):
    """All git children share one <1 s budget and never refresh the index."""
    reasons, low = [], False
    deadline = time.monotonic() + .85
    env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
    env['GIT_OPTIONAL_LOCKS'] = '0'

    def git(*args):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError()
        code, out = bounded(['git', *args], cwd=cwd, timeout=remaining, env=env)
        if code != 0:
            raise ValueError('git evidence unavailable')
        return out

    try:
        if not isinstance(cwd, str) or not Path(cwd).is_absolute():
            raise ValueError('payload cwd absent')
        top, common, head = git('rev-parse', '--path-format=absolute', '--show-toplevel',
                                '--git-common-dir', 'HEAD').splitlines()
        history = git('log', '-256', '--format=%H %at', 'HEAD').splitlines()
        first = events[0]['clock']['wall'] if events else now['wall']
        since = dt.datetime.fromisoformat(first.replace('Z', '+00:00')).timestamp()
        # Structured journal evidence only; never mine assistant prose for a SHA.
        recorded = {e.get('wouldHave', {}).get('commit') for e in events}
        if not any(int(line.split()[1]) >= since or line.split()[0] in recorded for line in history):
            reasons.append('commit: no session commit in HEAD history')
            low = len(history) == 256
        # -z avoids quoting ambiguity; both sides of a rename must be tooling paths.
        entries = git('-C', top, 'status', '--porcelain=v1', '-z', '--untracked-files=no').split('\0')
        dirty, index = [], 0
        while index < len(entries) and entries[index]:
            entry = entries[index]
            paths = [entry[3:]]
            index += 1
            if 'R' in entry[:2] or 'C' in entry[:2]:
                paths.append(entries[index])
                index += 1
            dirty.extend(p for p in paths if not p.startswith(('.claude/data/', '.eprfs/status/')))
        if dirty:
            names = sorted(set(dirty))
            reasons.append(f'uncommitted: {len(names)} files: ' + ', '.join(names))
        try:
            reason = gate_reason(common, head)
            if reason:
                reasons.append(reason)
        except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError):
            reasons.append('gate: unreadable evidence')
            low = True
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError, TimeoutError):
        reasons.append('git: unavailable evidence within 0.85 s budget (payload cwd)')
        low = True
    return reasons, low


def stop_event(journal, question):
    """Observe before acting. The native fold alone opens/closes incidents."""
    events, reasons, low = [], [], False
    outcome = None
    try:
        events = stop_history(journal)
        delivery = Delivery(journal.directory, read_limit=2 * 1024 * 1024)
        pending = [r for r in delivery.pending() if r.get('agentId', 'main') == journal.agent]
        human = {r['incidentId'] for r in delivery.rows if r['kind'] == 'human'}
        batched = {i for r in delivery.rows if r['kind'] == 'batch' for i in r['incidents']}
        # A fresh turn, answer or closure retires a previously escalated question.
        questions = set()
        witness = journal.state.get('presence', {}).get('lastWitnessWall')
        for e in events:
            if e.get('agentId') == journal.agent:
                if e['kind'] == 'turn-ended' and e.get('outcome') != 'exception':
                    questions.clear()
                    answered = (witness and dt.datetime.fromisoformat(witness.replace('Z', '+00:00'))
                                > dt.datetime.fromisoformat(e['clock']['wall'].replace('Z', '+00:00')))
                    if not answered and (e.get('outcome') == 'question' or e.get('question') == 'yes'):
                        questions.add(f"{journal.payload['session_id']}:{e['seq']}")
                elif e['kind'] in {'tool-completed', 'steward-ping', 'session-ended'}:
                    questions.clear()
        rung5 = any(e.get('wouldHave', {}).get('effect') == 'incident-advancement'
                    and e['wouldHave'].get('rung') == 5
                    and e['wouldHave'].get('incidentId') in questions for e in events)
        if any(r['incidentId'] in human | batched for r in pending) or rung5:
            outcome = 'exception'
        elif question == 'yes':
            outcome = 'question'
        else:
            reasons, low = checkout_evidence(journal.payload.get('cwd'), events, journal.now)
            reasons.extend('open incident ' + r['incidentId'] for r in pending)
            outcome = 'stalled' if reasons else 'accomplished'
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError):
        outcome, reasons, low = 'stalled', ['journal: unreadable stop evidence'], True
    fields = {'question': question, 'outcome': outcome,
              'correlation': {'incidentId': None, 'confidence': 'low' if low else 'high', 'method': 'none'}}
    if outcome == 'stalled':
        fields['stallReason'] = '; '.join(reasons)
    recorded = journal.append('turn-ended', **fields)
    previous = next((e for e in reversed(events) if isinstance(e, dict) and e.get('kind') == 'turn-ended'
                     and e.get('agentId') == journal.agent), {})
    if outcome == 'stalled' and previous.get('stallReason') == recorded['stallReason']:
        key = stall_key(journal.agent, recorded)
        journal.append('would-have', wouldHave={
            'effect': 'Refer', 'incidentId': f"{journal.payload['session_id']}:{recorded['seq']}",
            'rung': 1, 'key': key, 'reason': recorded['stallReason']})
        return {**recorded, '_repeatStall': True}
    return recorded


def stall_key(reader, event):
    return 'Stop-stall:' + reader + ':' + hashlib.sha256(event['stallReason'].encode()).hexdigest()


def live_hook(repo, root, payload, normalized):
    """Deny or advise only. Nothing here can construct a permission grant."""
    if mode() != 'live':
        return None
    event, session = payload['hook_event_name'], payload['session_id']
    directory, reader = root / session, payload.get('agent_id') or 'main'
    started = time.monotonic()
    remaining = lambda: max(.001, 1.9 - (time.monotonic() - started))
    if event in {'PermissionRequest', 'PreToolUse'}:
        # Native decide must still see missing/unpinned policies and record its inert reason.
        decision = native(repo, ['decide', '--live', '--session', session, '--event', '-',
                                 '--journal-root', str(root)], normalized, remaining())
        if (not decision or decision.get('effect') != 'deny' or
                decision.get('shadow') is not False or decision.get('inert') or
                not isinstance(decision.get('message'), str) or not decision['message'].strip()):
            return None
        if event == 'PreToolUse':
            # Native owns classification, incident correlation and the reshape allowance.
            return json.dumps({'hookSpecificOutput': {'hookEventName': 'PreToolUse',
                               'permissionDecision': 'deny',
                               'permissionDecisionReason': decision['message']}})
        status = snapshot(repo, root, session, remaining())
        iid = normalized.get('correlation', {}).get('incidentId')
        # Native decide owns presence for this event. A later status can change
        # after the act closes its stall; it only revalidates the policy pin here.
        if (not pinned(status) or decision.get('policyCid') != status['policyCid'] or
                decision.get('incidentId') != iid or not iid):
            return None
        message = PARK.format(iid)
        with delivery_lock(directory) as journal:
            journal.park(iid, status['policyCid'], reader)
            journal.add('stall-closed', f'stall-closed:{iid}', incidentId=iid, closedBy='parked',
                        policyCid=status['policyCid'])
        return json.dumps({'hookSpecificOutput': {'hookEventName': 'PermissionRequest',
                           'decision': {'behavior': 'deny', 'message': message}}})
    if event not in {'PostToolUse', 'UserPromptSubmit', 'Stop'}:
        return None
    if event == 'Stop' and normalized.get('outcome') in {'accomplished', 'exception', 'question'}:
        return None
    if event == 'Stop' and normalized.get('_repeatStall'):
        return None
    stop_limit = 2 * 1024 * 1024 if event == 'Stop' else None
    with delivery_lock(directory, read_limit=stop_limit) as journal:
        if (normalized.get('outcome') != 'stalled'
                and not journal.news(reader) and not journal.pending()):
            return None
    # The native read stops DELIVERY_RESERVE_S short of the hook's own deadline, so the recall and
    # the bounded delivery below still finish inside it.
    budget = _bounded_timeout(min(.65, remaining()) if event == 'Stop' else remaining())
    status, answered = answered_snapshot(repo, root, session, max(0.0, budget - DELIVERY_RESERVE_S))
    if not answered and directory_bytes(directory) <= RECALL_JOURNAL_BYTES:
        # Only over a journal this small, so the work after the recall stays inside the reserve.
        # Native verification can outlast this hook's budget on a loaded device (1.7 s measured on
        # shem against the sensor's 1.4 s), while the rewake watcher, with 2 s, sees the same rows
        # and wakes again after every Stop. A verdict native gave for these exact policy bytes
        # stands in, so delivery and the watcher agree. Any answer native gave to this read, pinned
        # or not, is never overridden: only a read with no answer falls back.
        status = recalled_pin(repo, root, session)
    if not pinned(status):
        return None
    cid = status['policyCid']
    with delivery_lock(directory, read_limit=stop_limit) as journal:
        if question_answered(payload):
            questions = json.dumps((payload.get('tool_input') or {}).get('questions', []))
            for park in journal.pending():
                if park['agentId'] == reader and re.search(
                        r'(?<![A-Za-z0-9:._-])' + re.escape(park['incidentId']) + r'(?![A-Za-z0-9:._-])', questions):
                    journal.add('park-state', f"answered:{park['incidentId']}",
                                incidentId=park['incidentId'], state='answered',
                                source='AskUserQuestion completion; fresh validation still required')
        if event == 'Stop':
            if payload.get('stop_hook_active') or normalized.get('question') == 'uncertain':
                return None
            if normalized.get('outcome') == 'stalled':
                if presence(status, session)['disposition'] != 'automated':
                    return None
            # Prefer the existing parked-ask batch when unfinished work is parked.
            # Never consume a new batch on our own block's continuation.
            batch = [r for r in journal.pending() if r['agentId'] == reader and r['policyCid'] == cid]
            batched = {i for r in journal.rows if r['kind'] == 'batch' for i in r['incidents']}
            if not batch or all(r['incidentId'] in batched for r in batch):
                if normalized.get('outcome') != 'stalled':
                    return None
                key = stall_key(reader, normalized)
                if not journal.add('Stop-block', key, reader=reader, policyCid=cid,
                                   incidentId=f"{session}:{normalized['seq']}",
                                   stallReason=normalized['stallReason']):
                    return None
                message = ('Unfinished work: ' + normalized['stallReason'] + '. '
                           'Next authorized step: inspect the named files or gate evidence, '
                           'finish the already authorized work and run its owning gates; '
                           'commit only if already authorized. If a step requires the steward, '
                           'prepare that ask. Never retry a denied effect or alter another session\'s work. '
                           'This is the single Stop block for these unmet items.')
                return json.dumps({'decision': 'block', 'reason': message})
            ids = [r['incidentId'] for r in batch]
            journal.add('batch', 'batch:' + ':'.join(ids), incidents=ids, reader=reader)
            message = ('Surface every parked item below as ONE AskUserQuestion now. '
                       'This is the single block for this batch. Never retry a parked effect; '
                       'include each incident id in its question. An answer still requires fresh '
                       'scoped authority and permission checks.\n' +
                       '\n'.join(f"{r['incidentId']}: {r['ask']}" for r in batch))
            return json.dumps({'decision': 'block', 'reason': message})
        # Bounded per call: the rest arrive at the next hooks. The lines are built first and every
        # receipt goes out in one append, so a failed write claims nothing and prints nothing.
        rows = [r for r in journal.news(reader) if r['policyCid'] == cid][:DELIVERY_ROWS_PER_CALL]
        if not rows:
            return None
        lines = []
        for row in rows:
            if row['kind'] == 'PushNotification':
                request = ('notify the steward in the session dialogue' if payload.get('_runtime') == 'codex'
                           else 'request PushNotification once')
                lines.append(f"Stasis {row['incidentId']}: {request}: {row['message']}")
            else:
                lines.append(f"Stasis {row['incidentId']} guidance (advice, never authority): {row['message']}")
        if not journal.add_all([('receipt', f"receipt:{reader}:{row['seq']}",
                                 {'reader': reader, 'deliverySeq': row['seq']}) for row in rows]):
            return None
        return context(event, '\n'.join(lines))


def capability(name, runtime_id='claude-code'):
    data = json.loads((REPO / 'genesis/agentic/agent-runtimes.json').read_text())
    runtime = next((r for r in data['runtimes'] if r['id'] == runtime_id), {})
    cap = runtime.get('harnessCapabilities', {}).get(name, {})
    return cap.get('status') == 'yes' and bool(cap.get('evidence'))


def session_start(repo, root, session):
    """One line, bounded below the three-second hook registration."""
    from concurrent.futures import ThreadPoolExecutor
    command = [os.environ.get('STASIS_COORDINATOR_BIN', str(REPO / 'genesis/agentic/bin/stasis-coordinator')),
               'start', '--start-wait', '.35']
    if mode() == 'live':
        command.append('--live')
    with ThreadPoolExecutor(max_workers=2) as pool:
        started = pool.submit(bounded, command, cwd=repo, timeout=.65)
        state = pool.submit(snapshot, repo, root, session, 1.9)
        try:
            code, _ = started.result()
            alive = 'alive' if code == 0 else 'unknown'
        except Exception:
            alive = 'unknown'
        try:
            status = state.result()
        except Exception:
            status = None
    policy = ('pinned' if pinned(status) else 'absent' if
              (status or {}).get('policyState') == 'absent' or not (Path(repo) / POLICY).exists() else 'unpinned')
    effective = mode() if mode() != 'live' or pinned(status) else 'shadow'
    sessions = (status or {}).get('sessions')
    count = sum(len(s.get('openIncidents', [])) for s in sessions) if isinstance(sessions, list) else 'unknown'
    return context('SessionStart', f'dialogue-stasis: {effective} · policy {policy} · coordinator {alive} · '
                   f'{count} open incidents; when parked, continue independent authorized work '
                   'and never retry the parked effect.')


def rewake(repo, root, payload):
    """Async Stop watcher: exit 2 is the probed wake transport, never a Stop loop."""
    if mode() != 'live' or not capability('async-rewake-wakes-idle', payload.get('_runtime', 'claude-code')):
        return 0
    directory = root / payload['session_id']
    if not directory.is_dir():
        return 0
    reader = payload.get('agent_id') or 'main'
    # The synchronous Stop hook writes this token, but registration order is not
    # promised. A watcher started before it changes waits for that one Stop.
    token = payload.get('last_assistant_message')
    deadline = time.monotonic() + min(1860, float(os.environ.get('STASIS_REWAKE_SECONDS', '1860')))
    wait_for_stop = time.monotonic() + .4
    seen_stop = False
    while time.monotonic() < deadline:
        try:
            with (directory / 'state.json').open() as stream:
                state = json.load(stream)
            stop = state.get('stasisStop', {})
            if stop.get('messageDigest') != __import__('hashlib').sha256(str(token).encode()).hexdigest():
                if not seen_stop and time.monotonic() < wait_for_stop:
                    time.sleep(.05)
                    continue
                return 0
            seen_stop = True
            with delivery_lock(directory) as journal:
                news = journal.news(reader)
                key = f"wake:{reader}:{stop['seq']}"
                if any(r['key'] == key for r in journal.rows):
                    return 0
            if not news:
                time.sleep(.1)
                continue
            status = snapshot(repo, root, payload['session_id'])
            if not pinned(status):
                return 0
            with delivery_lock(directory) as journal:
                current_stop = json.loads((directory / 'state.json').read_text()).get('stasisStop', {})
                if current_stop.get('seq') != stop['seq']:
                    return 0
                if not any(r.get('policyCid') == status['policyCid'] for r in journal.news(reader)):
                    return 0
                if not journal.add('wake', key, reader=reader):
                    return 0
            print('Stasis guidance is ready. Read it at your next hook; continue independent authorized '
                  'work and surface parked asks together when blocked. Never retry a parked effect.', file=sys.stderr)
            return 2
        except BlockingIOError:
            time.sleep(.1)
        except (OSError, ValueError, KeyError, TypeError):
            return 0
    return 0


def worker():
    spec = importlib.util.spec_from_file_location('stasis_epr_client', REPO / '.claude/scripts/_lib/epr_client.py')
    client = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(client)
    # Read-only resolution must not launch provisioning from a keystroke.
    client.bootstrap = lambda _: None
    binary = client.resolve_binary()
    if not binary:
        return 1
    result = subprocess.run([binary, 'session', 'stasis', *sys.argv[2:]], input=sys.stdin.read(),
                            text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    if result.returncode == 0:
        print(result.stdout, end='')
    return result.returncode


if __name__ == '__main__':
    try:
        sys.exit(worker() if sys.argv[1:2] == ['native'] else 1)
    except Exception:
        sys.exit(1)
