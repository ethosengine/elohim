"""Shift PID 1. Also installed as a stand-alone, isolated Python entry point."""
import os
import signal
import subprocess
import sys


def namespace_init(argv):
    # PID 1 must explicitly handle TERM; otherwise Linux ignores its default disposition.
    child = subprocess.Popen(argv, start_new_session=True)
    def terminate(_sig, _frame):
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        raise SystemExit(128 + signal.SIGTERM)
    signal.signal(signal.SIGTERM, terminate)
    signal.signal(signal.SIGINT, terminate)
    return child.wait()  # exiting PID 1 also kills/reaps double-forked descendants


if __name__ == '__main__':
    if os.getpid() != 1 or len(sys.argv) < 2:
        sys.exit('Shift init requires PID 1 and a workload')
    with open('/proc/self/attr/apparmor/current', encoding='ascii') as label:
        if label.read().strip() != 'unprivileged_userns (enforce)':
            sys.exit('Shift init did not enter the restricted workload profile')
    sys.exit(namespace_init(sys.argv[1:]))
