// For one rehearsal only: a disk that needs 1.3 seconds for ONE fsync, the next one after a file named "slow" was put
// beside $LPBOT_SHIFT. gcc -shared -fPIC -O2 -o slow.so slow.c -ldl
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void hold(void) { const char *p = getenv("LPBOT_SHIFT"), *e = p ? strrchr(p, '/') : NULL; char b[600]; if (e && snprintf(b, sizeof b, "%.*s/slow", (int)(e - p), p) < (int)sizeof b && unlink(b) == 0) usleep(1300000); }
int fsync(int f) { static int (*r)(int); if (!r) r = dlsym(RTLD_NEXT, "fsync"); hold(); return r(f); }
int fdatasync(int f) { static int (*r)(int); if (!r) r = dlsym(RTLD_NEXT, "fdatasync"); hold(); return r(f); }
