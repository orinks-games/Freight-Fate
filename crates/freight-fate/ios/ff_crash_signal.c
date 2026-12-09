#include <signal.h>
#include <stddef.h>
#include <unistd.h>

static volatile sig_atomic_t ff_crash_fd = -1;
static const struct sigaction ff_crash_default = { .sa_handler = SIG_DFL };

static void ff_crash_signal(int signal_number) {
    (void)write(ff_crash_fd, "S", 1);
    // Re-raise on this thread for the system crash reporter.
    (void)sigaction(signal_number, &ff_crash_default, NULL);
    (void)raise(signal_number);
}

void ff_crash_install(int fd) {
    static const int signals[] = { SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGSEGV, SIGTRAP };
    ff_crash_fd = fd;
    struct sigaction handler = { 0 };
    handler.sa_handler = ff_crash_signal;
    sigfillset(&handler.sa_mask);
    for (size_t i = 0; i < sizeof signals / sizeof signals[0]; i++) {
        struct sigaction previous;
        if (sigaction(signals[i], NULL, &previous) == 0 && previous.sa_handler == SIG_DFL) {
            (void)sigaction(signals[i], &handler, NULL);
        }
    }
}
