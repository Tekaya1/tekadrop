/*
 * Android kills a program that uses a system call which is not on its list,
 * by sending SIGSYS. Older versions do not know newer calls such as statx.
 * The standard libraries have a plan B for each of them, but only if the call
 * fails with "not implemented". This makes it fail that way.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stddef.h>
#include <ucontext.h>

#ifndef SYS_SECCOMP
#define SYS_SECCOMP 1
#endif

static void refused(int signal, siginfo_t *info, void *context) {
    (void)signal;
    if (info->si_code != SYS_SECCOMP) return;
    ucontext_t *where = context;
#if defined(__aarch64__)
    where->uc_mcontext.regs[0] = (unsigned long)-ENOSYS;
#elif defined(__arm__)
    where->uc_mcontext.arm_r0 = (unsigned long)-ENOSYS;
#elif defined(__x86_64__)
    where->uc_mcontext.gregs[REG_RAX] = -ENOSYS;
#endif
}

/* Before main, and before the Rust runtime makes its first call. */
__attribute__((constructor)) static void prepare(void) {
    struct sigaction action = {0};
    action.sa_sigaction = refused;
    action.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigemptyset(&action.sa_mask);
    sigaction(SIGSYS, &action, NULL);
}
