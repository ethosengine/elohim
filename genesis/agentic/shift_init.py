"""Shift PID 1. Also installed as a stand-alone, isolated Python entry point."""
import os
import select
import signal
import subprocess
import sys


def namespace_init(argv, owners=()):
    watch = select.poll()
    for fd in owners:
        watch.register(fd, select.POLLIN)
    if owners and watch.poll(0):
        return 125  # Parent already gone, or a required descriptor was lost.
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
    if owners:
        # Exit PID 1 on either owner death, even if the workload daemonized.
        # pidfds are held only by init, never passed into the workload.
        child_fd = os.pidfd_open(child.pid)
        try:
            watch.register(child_fd, select.POLLIN)
            if any(fd != child_fd for fd, _ in watch.poll()):
                return 125
        finally:
            os.close(child_fd)
    return child.wait()  # exiting PID 1 also kills/reaps double-forked descendants


if __name__ == '__main__':
    if os.getpid() != 1 or len(sys.argv) < 4:
        sys.exit('Shift init requires PID 1 and a workload')
    with open('/proc/self/attr/apparmor/current', encoding='ascii') as label:
        if label.read().strip() != 'unprivileged_userns (enforce)':
            sys.exit('Shift init did not enter the restricted workload profile')
    sys.exit(namespace_init(sys.argv[3:], tuple(map(int, sys.argv[1:3]))))
