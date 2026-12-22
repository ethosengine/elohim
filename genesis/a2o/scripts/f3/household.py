"""A disposable household: four devices of one made-up person, driven by the real epr CLI.

F3_EPR names a built epr binary. Everything a command can write lies under the base directory,
which is checked before the first command runs. Nothing reads a live key, roster, flow log or
berth, and the person is a fixture, never the steward.

Daemons run only while rows cross. `--listen 127.0.0.1` with relays off does not confine them:
the endpoint still asks the router for a port mapping and advertises the public address it gets.
So all four share one network namespace holding only loopback, where the household is also the
only writable directory. One supervisor starts them, and stops them by the pids it started.
"""
import json
import os
from pathlib import Path
import select
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

from pack_trial import require, run

HANDLE = 'f3-fixture'
PROJECT = 'f3-fixture'
ROSTER = Path('.eprfs/status/participants') / f'{HANDLE}.jsonl'
MEASURES = Path(__file__).resolve().parents[4] / '.claude/epr-meta/measures.yaml'
SYSTEM_PATH = '/usr/bin:/bin'
CROSSES = {'gate-verdict@1': ['verdict'], 'dev-landing@1': ['grant']}


def binary():
    """The epr under test. A launcher would run the installed epr instead, so it is refused."""
    named = os.environ.get('F3_EPR')
    require(named, 'F3_EPR must name a built epr binary')
    path = Path(named).resolve(strict=True)
    require(path.name == 'epr' and os.access(path, os.X_OK), f'F3_EPR is not a built epr: {path}')
    return path


def executable(path, body):
    path.write_text('#!/bin/sh\n' + body + '\n')
    path.chmod(0o700)


def supervise(spec):
    """Run the daemons until the caller closes our input or one of them ends, then stop them all."""
    daemons = []
    try:
        for argv, cwd, log in json.loads(Path(spec).read_text()):
            with open(log, 'a') as out:
                daemons.append(subprocess.Popen(argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=out, stderr=out))
        while all(daemon.poll() is None for daemon in daemons):
            if select.select([sys.stdin], [], [], 0.1)[0]:
                return 0
        return 1
    finally:
        for daemon in daemons:
            daemon.terminate()
        for daemon in daemons:
            try:
                daemon.wait(10)
            except subprocess.TimeoutExpired:
                daemon.kill()
                daemon.wait()


class Device:
    def __init__(self, home, name):
        self.name = name
        self.dir = home.base / name
        self.checkout = self.dir / 'checkout'
        self.epr = self.dir / 'epr'
        self.log = self.dir / 'serve.log'
        self.did = self.node = None
        paths = dict(HOME='home', XDG_CONFIG_HOME='config', XDG_CACHE_HOME='cache',
                     XDG_DATA_HOME='data', XDG_STATE_HOME='state', XDG_RUNTIME_DIR='runtime',
                     ELOHIM_DEVICE_KEY_FILE='config/elohim/device/ed25519.seed',
                     EPR_STORE='epr-store', EPR_PAYLOAD_STORE='payload')
        env = {key: str(self.dir / value) for key, value in paths.items()}
        env.update(BERTH_BIN=str(home.bin / 'berth'), BRIT_BUILD_REF_BIN=str(home.bin / 'brit-build-ref'))
        for key, value in [*env.items(), ('checkout', self.checkout), ('wrapper', self.epr)]:
            require(Path(value).is_relative_to(home.base), f'{key} is outside the household: {value}')
        self.checkout.mkdir(parents=True)
        for key in paths:
            if key != 'ELOHIM_DEVICE_KEY_FILE':
                Path(env[key]).mkdir(mode=0o700)
        # env -i: no variable of the caller's reaches epr, whoever runs the wrapper.
        env.update(PATH=home.path, EPR_BIN=str(home.epr), EPR_PEER_RELAYS='off', LC_ALL='C')
        words = [f'{key}={value}' for key, value in env.items()]
        executable(self.epr, 'exec env -i ' + shlex.join([*words, str(home.epr)]) + ' "$@"')

        (self.checkout / '.epr-meta').mkdir()
        (self.checkout / '.epr-meta/repository.yaml').write_text('version: 1\nagent: repo:f3/fixture\n')
        (self.checkout / 'README').write_text('F3 fixture\n')
        run(self.checkout, 'git', 'init', '-q')
        run(self.checkout, 'git', 'add', '-A')
        run(self.checkout, 'git', 'commit', '-q', '-m', 'F3 fixture')
        (self.checkout / '.eprfs/status/participants').mkdir(parents=True)
        (self.checkout / '.eprfs/status/flows.jsonl').touch()

    def run(self, *args, check=True):
        result = subprocess.run([self.epr, *map(str, args)], cwd=self.checkout, text=True,
                                capture_output=True, timeout=60)
        require(not check or result.returncode == 0,
                f'epr {shlex.join(map(str, args))} on {self.name} exited '
                f'{result.returncode}\n{result.stdout}\n{result.stderr}')
        return result

    def at(self, *args):
        """Run a command against this device's own checkout."""
        return self.run(*args, '--root', self.checkout)

    def json(self, *args):
        return json.loads(self.at(*args, '--json').stdout)


class Household:
    def __init__(self, base):
        self.epr = binary()
        self.base = Path(base).resolve()
        temporary = Path(tempfile.gettempdir()).resolve()
        require(temporary in self.base.parents, 'household outside the temporary directory')
        require(shutil.which('bwrap'), 'bwrap is needed to confine the daemons to loopback')
        self.base.mkdir(mode=0o700)
        self.server = None
        self.bin = self.base / 'bin'
        self.bin.mkdir()
        self.path = f'{self.bin}:{SYSTEM_PATH}'
        # Nothing here may ask berth. The stand-in records the question and refuses it.
        self.calls = self.base / 'berth-calls'
        executable(self.bin / 'berth', f'echo "$*" >>{shlex.quote(str(self.calls))}\nexit 1')
        # An installed brit is a launcher that finds its store through XDG_DATA_HOME.
        words = ['XDG_DATA_HOME=' + (os.environ.get('XDG_DATA_HOME') or str(Path.home() / '.local/share'))]
        if os.environ.get('BIN_STORE'):
            words.append('BIN_STORE=' + os.environ['BIN_STORE'])
        for tool in ('brit', 'brit-build-ref'):
            real = shutil.which(tool)
            require(real, f'{tool} is not on PATH')
            executable(self.bin / tool, 'exec env ' + shlex.join([*words, real]) + ' "$@"')
        self.policy = self.base / 'policy.json'
        self.policy.write_text(json.dumps({'berth': {'channel': {'crosses': CROSSES}}}))
        self.x, self.y, self.left, self.right = self.devices = [
            Device(self, name) for name in ('x', 'y', 'left', 'right')]
        self._ceremony()

    def _carry(self, source):
        """The roster travels as a file, as it does by git between real checkouts."""
        for device in self.devices:
            if device is not source:
                shutil.copyfile(source.checkout / ROSTER, device.checkout / ROSTER)

    def _ceremony(self):
        x = self.x
        x.at('actor', 'witness', '--subject', f'human:{HANDLE}', '--as', 'agent:fixture@claude-opus-5-6',
             '--session', 'f3-x', '--basis', 'the disposable F3 household')
        self._carry(x)
        for device in self.devices[1:]:
            request, answer = self.base / 'request.json', self.base / 'authorization.json'
            request.write_text(device.at('actor', 'device', 'enroll', '--handle', HANDLE).stdout)
            answer.write_text(x.at('actor', 'device', 'authorize', request).stdout)
            device.at('actor', 'device', 'bind', answer)
            self._carry(device)
        for device in self.devices:
            device.node = device.run('peer', 'id').stdout.strip()
            device.at('actor', 'device', 'endpoint', '--node-id', device.node)
            self._carry(device)
        for device in self.devices:
            device.did = device.json('peer', 'status')['device']
        require(len({d.did for d in self.devices}) == len(self.devices), 'devices share a key')

    def verdict(self, device, commit, closure, success=True):
        """One gate verdict in this device's own log. Returns the row a sibling should come to hold."""
        env = dict(project=PROJECT, closure=closure, commit=commit,
                   success='true' if success else 'false', seconds=1)
        words = [word for key, value in env.items() for word in ('--env', f'{key}={value}')]
        device.at('flow', 'note', '--kind', 'observation', '--measure', 'gate-verdict@1', '--subject', '.',
                  '--value', 1, '--reason', 'verdict', *words, '--measures', MEASURES)
        return dict(device=device.did, project=PROJECT, closure=closure, commit=commit, success=success)

    def verdicts(self, device, closure):
        """What this device reads now: rows folded from siblings it currently admits."""
        return device.json('peer', 'verdicts', '--project', PROJECT, '--closure', closure)

    def _start(self):
        # The namespace is new, so these ports are free in it whatever the host is using.
        address = {device: f'127.0.0.1:{4001 + i}' for i, device in enumerate(self.devices)}
        spec = []
        for device in self.devices:
            peers = [word for other in self.devices if other is not device
                     for word in ('--peer', f'{other.node}@{address[other]}')]
            argv = [device.epr, 'peer', 'serve', '--root', device.checkout, '--listen', address[device],
                    *peers, '--policy', self.policy]
            spec.append(([str(word) for word in argv], str(device.checkout), str(device.log)))
        path = self.base / 'serve.json'
        path.write_text(json.dumps(spec))
        self.server = subprocess.Popen(
            ['bwrap', '--ro-bind', '/', '/', '--dev-bind', '/dev', '/dev', '--bind', self.base, self.base,
             '--unshare-net', '--', sys.executable, '-B', Path(__file__).resolve(), 'serve', path],
            stdin=subprocess.PIPE)

    def serving(self):
        return self.server is not None and self.server.poll() is None

    def close(self):
        """Closing its input makes the supervisor stop the daemons, so this also holds if we die."""
        if self.server:
            self.server.stdin.close()
            self.server.wait(60)

    def cross(self, rows, timeout=60):
        """Serve until both receivers hold every row, then stop every daemon."""
        deadline = time.monotonic() + timeout
        try:
            self._start()
            while True:
                missing = [(receiver.name, row) for receiver in (self.x, self.y) for row in rows
                           if not self._holds(receiver, row)]
                if not missing:
                    return
                if not self.serving() or time.monotonic() > deadline:
                    logs = '\n'.join(f'{d.name}: {d.log.read_text()[-2000:]}' for d in self.devices)
                    raise ValueError(f'rows did not cross: {missing}\n{logs}')
                time.sleep(0.2)
        finally:
            self.close()

    def _holds(self, receiver, row):
        return any(row.items() <= held.items() for held in self.verdicts(receiver, row['closure']))

    def contest(self, by, target):
        """Retire a device on one receiver's roster only, as before the row has travelled."""
        by.at('actor', 'device', 'contest', '--device', target.did, '--basis', 'fixture: retired')

    def authority(self, receiver):
        def role(device):
            return dict(device=device.did, session='f3-' + device.name)
        return dict(epr=str(receiver.epr), brit=str(self.bin / 'brit'), path=self.path,
                    receiver=role(receiver), carrier=role(self.left),
                    signers=[role(self.left), role(self.right)])

    def berth_calls(self):
        return self.calls.read_text().splitlines() if self.calls.exists() else []


if __name__ == '__main__':
    mode, target = sys.argv[1:]
    require(mode == 'serve', 'expected serve')
    sys.exit(supervise(target))
