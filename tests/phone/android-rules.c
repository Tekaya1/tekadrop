/*
 * Runs a program under rules like those of Android 8: system calls that old
 * versions do not know send SIGSYS instead of failing.
 *   cc -o android-rules android-rules.c -lseccomp
 *   ./android-rules program arguments...
 */
#include <errno.h>
#include <seccomp.h>
#include <stdio.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *unknown[] = {
        "statx", "copy_file_range", "close_range", "clone3", "faccessat2", "openat2", "pidfd_open", "rseq",
        "membarrier", "preadv2", "pwritev2", "epoll_pwait2", "futex_waitv", "io_uring_setup", "memfd_create", "mlock2",
        "sched_setattr", "set_robust_list", "userfaultfd",
    };
    if (argc < 2) return 2;
    scmp_filter_ctx rules = seccomp_init(SCMP_ACT_ALLOW);
    for (unsigned i = 0; i < sizeof unknown / sizeof *unknown; i++) {
        int number = seccomp_syscall_resolve_name(unknown[i]);
        if (number >= 0 && seccomp_rule_add(rules, SCMP_ACT_TRAP, number, 0) != 0) return 3;
    }
    if (seccomp_load(rules) != 0) {
        perror("seccomp");
        return 4;
    }
    execv(argv[1], argv + 1);
    perror(argv[1]);
    return 5;
}
