// For the test of fault 9 only: a clock that can be set back while the program runs. gcc -shared -fPIC -O2 -o shim.so shim.c -ldl
// The machine's time (CLOCK_REALTIME) is moved by the number of seconds that stands in the file $LPBOT_SHIFT; the steady clock is not touched.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <sys/time.h>
static int (*real)(clockid_t, struct timespec *);
static long shift(void) {
    static __thread long s; static __thread time_t seen; struct timespec t;
    real(CLOCK_MONOTONIC, &t);
    long now = t.tv_sec * 10 + t.tv_nsec / 100000000;
    if (now != seen) { seen = now; const char *p = getenv("LPBOT_SHIFT"); FILE *f = p ? fopen(p, "r") : NULL; if (f) { if (fscanf(f, "%ld", &s) != 1) s = 0; fclose(f); } }
    return s;
}
int clock_gettime(clockid_t c, struct timespec *t) {
    if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
    int r = real(c, t);
    if (r == 0 && c == CLOCK_REALTIME) t->tv_sec += shift();
    return r;
}
int gettimeofday(struct timeval *v, void *z) { struct timespec t; (void)z; clock_gettime(CLOCK_REALTIME, &t); v->tv_sec = t.tv_sec; v->tv_usec = t.tv_nsec / 1000; return 0; }
