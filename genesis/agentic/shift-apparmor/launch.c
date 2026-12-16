// Static entry point: no caller-selected dynamic loader before the Cx transition.
// No setuid, file capabilities, shell, caller-selected namespace flags or init.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/pidfd.h>
#include <fcntl.h>

int main(int argc, char **argv) {
    if (argc < 4 || strcmp(argv[1], "--shift-init-v2") || !argv[3][0]) {
        fputs("expected Shift init and a workload\n", stderr);
        return 64;
    }
    if (getuid() == 0 || geteuid() != getuid() || getegid() != getgid())
        return 77;
    // Secure exec transitions can clear PR_SET_PDEATHSIG. Pin both the
    // requesting process and this process (which becomes unshare) across exec.
    char parent[24], guardian_fd[24], wrapper_fd[24];
    pid_t owner = getppid();
    snprintf(parent, sizeof parent, "%ld", (long)owner);
    if (owner <= 1 || strcmp(argv[2], parent))
        return 77;
    int guardian = pidfd_open(owner, 0);
    int wrapper = pidfd_open(getpid(), 0);
    if (guardian < 0 || wrapper < 0 || getppid() != owner ||
        fcntl(guardian, F_SETFD, 0) || fcntl(wrapper, F_SETFD, 0)) {
        fputs("Shift parent tracking unavailable\n", stderr);
        return 71;
    }
    snprintf(guardian_fd, sizeof guardian_fd, "%d", guardian);
    snprintf(wrapper_fd, sizeof wrapper_fd, "%d", wrapper);
    char *fixed[] = {
        "/usr/bin/unshare", "--user", "--map-root-user", "--pid", "--fork",
        "--kill-child=KILL", "--mount-proc", "--", "/usr/bin/python3",
        "-I", "-S", "/usr/local/lib/elohim-shift/shift_init.py", guardian_fd, wrapper_fd
    };
    size_t n = sizeof fixed / sizeof *fixed;
    char **args = calloc(n + (size_t)argc - 2, sizeof *args);
    if (!args)
        return 71;
    memcpy(args, fixed, sizeof fixed);
    memcpy(args + n, argv + 3, ((size_t)argc - 3) * sizeof *args);
    execv(fixed[0], args);
    perror("Shift namespace setup");
    return 126;
}
