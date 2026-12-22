/* Runs a command and prints its wall time and peak memory (KB) on stderr.
   A tiny parent matters: Linux seeds the child's peak with the parent's. */
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
int main(int argc, char **argv) {
    struct timespec a, b;
    struct rusage u;
    int st;
    (void)argc;
    clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t p = fork();
    if (p == 0) { execvp(argv[1], argv + 1); _exit(127); }
    wait4(p, &st, 0, &u);
    clock_gettime(CLOCK_MONOTONIC, &b);
#ifdef __APPLE__
    u.ru_maxrss /= 1024; /* macOS counts bytes */
#endif
    fprintf(stderr, "%f %ld\n", (b.tv_sec - a.tv_sec) + (b.tv_nsec - a.tv_nsec) / 1e9, u.ru_maxrss);
    return st != 0;
}
