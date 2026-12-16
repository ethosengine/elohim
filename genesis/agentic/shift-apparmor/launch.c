// Static entry point: no caller-selected dynamic loader before the Cx transition.
// No setuid, file capabilities, shell, caller-selected namespace flags or init.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 3 || strcmp(argv[1], "--shift-init") || !argv[2][0]) {
        fputs("expected Shift init and a workload\n", stderr);
        return 64;
    }
    if (getuid() == 0 || geteuid() != getuid() || getegid() != getgid())
        return 77;
    char *fixed[] = {
        "/usr/bin/unshare", "--user", "--map-root-user", "--pid", "--fork",
        "--kill-child=KILL", "--mount-proc", "--", "/usr/bin/python3",
        "-I", "-S", "/usr/local/lib/elohim-shift/shift_init.py"
    };
    size_t n = sizeof fixed / sizeof *fixed;
    char **args = calloc(n + (size_t)argc - 1, sizeof *args);
    if (!args)
        return 71;
    memcpy(args, fixed, sizeof fixed);
    memcpy(args + n, argv + 2, ((size_t)argc - 2) * sizeof *args);
    execv(fixed[0], args);
    perror("Shift namespace setup");
    return 126;
}
