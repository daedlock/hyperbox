// trimhook: give a running process's free heap back on a signal, and say how much was free.
//
// A measuring tool, never shipped. Load it into a process with LD_PRELOAD (glibc, Linux):
//
//     cc -O2 -shared -fPIC -o trimhook.so tools/mem/trimhook.c -lpthread
//     LD_PRELOAD=$PWD/trimhook.so hyperbox-bench …
//     kill -USR2 <pid>
//
// On each SIGUSR2 a thread of its own reads glibc's heap counters (mallinfo2: every arena), calls
// malloc_trim(0), reads them again and writes one line to the file `$TRIMHOOK_LOG` (appended), or to
// stderr when it is not set (tools/mem/trimsplit.py reads the file):
//
//     MEMTRIM {"ms": 12.3, "before": {...}, "after": {...}}
//
// with, in MB: `heap` (bytes the arenas took from the system with brk or mmap), `mmapped` (blocks
// above the mmap threshold, each its own mapping), `used` (live blocks in the arenas), `free`
// (free blocks in the arenas: the holes), `top` (the free top of the main heap, which a plain free
// already gives back). What the trim gives back shows as a drop in PSS; `used` + `mmapped` is the live
// data. The signal is blocked in every thread (the constructor runs before main, so each thread
// inherits the mask), so only this thread takes it.
#define _GNU_SOURCE
#include <malloc.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

// Read before main: the app may change its environment later.
static const char *log_path;

static double mb(size_t bytes) { return bytes / 1048576.0; }

static void counters(char *out, size_t size) {
    struct mallinfo2 m = mallinfo2();
    snprintf(out, size,
             "{\"heap\": %.1f, \"mmapped\": %.1f, \"used\": %.1f, \"free\": %.1f, \"top\": %.1f}",
             mb(m.arena), mb(m.hblkhd), mb(m.uordblks), mb(m.fordblks), mb(m.keepcost));
}

static double now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void *wait_for_signal(void *set) {
    for (;;) {
        int sig;
        if (sigwait(set, &sig) != 0)
            continue;
        char before[256], after[256];
        counters(before, sizeof before);
        double start = now_ms();
        malloc_trim(0);
        double ms = now_ms() - start;
        counters(after, sizeof after);
        FILE *out = log_path ? fopen(log_path, "a") : stderr;
        if (!out)
            continue;
        fprintf(out, "MEMTRIM {\"ms\": %.1f, \"before\": %s, \"after\": %s}\n", ms, before, after);
        if (log_path)
            fclose(out);
        else
            fflush(out);
    }
    return NULL;
}

__attribute__((constructor)) static void start(void) {
    const char *path = getenv("TRIMHOOK_LOG");
    log_path = path ? strdup(path) : NULL;
    static sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR2);
    pthread_sigmask(SIG_BLOCK, &set, NULL);
    pthread_t thread;
    if (pthread_create(&thread, NULL, wait_for_signal, &set) == 0)
        pthread_detach(thread);
}
