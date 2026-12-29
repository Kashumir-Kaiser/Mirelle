/* Independent B06 reader for a private, synthetic Xvfb desktop only.
 * Use the installed libX11 public ABI. No screenshots are written. This
 * program is never built into the application or its Windows package.
 */
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

/* Opaque pointers suffice. The Linux QA image has the X11 shared library,
 * but does not require headers or a particular XImage memory layout. */
typedef struct _XDisplay Display;
typedef struct _XImage XImage;
extern Display *XOpenDisplay(const char *);
extern unsigned long XDefaultRootWindow(Display *);
extern XImage *XGetImage(Display *, unsigned long, int, int, unsigned int,
                         unsigned int, unsigned long, int);
extern unsigned long XGetPixel(XImage *, int, int);
extern int XDestroyImage(XImage *);
extern int XCloseDisplay(Display *);
extern int XQueryExtension(Display *, const char *, int *, int *, int *);

enum { z_pixmap = 2 };
static int matches(uint32_t actual, uint32_t expected) {
    /* Depth 24. The high byte is padding, all three colors are exact. */
    return ((actual ^ expected) & 0xffffffu) == 0;
}

static unsigned long long now_us(void) {
    struct timespec t;
    assert(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return t.tv_sec * 1000000ULL + t.tv_nsec / 1000;
}

static void pause_ms(long ms) {
    struct timespec t = {0, ms * 1000000};
    nanosleep(&t, NULL);
}

static FILE *file(const char *dir, const char *name, const char *mode) {
    char path[100];
    int n = snprintf(path, sizeof(path), "%s/%s", dir, name);
    assert(n > 0 && (size_t)n < sizeof(path));
    FILE *stream = fopen(path, mode);
    assert(stream);
    return stream;
}

static int present(const char *dir, const char *name) {
    char path[100];
    int n = snprintf(path, sizeof(path), "%s/%s", dir, name);
    assert(n > 0 && (size_t)n < sizeof(path));
    return access(path, F_OK) == 0;
}

static void signal_ready(const char *dir, const char *flag) {
    FILE *f = file(dir, flag, "wx");
    assert(fclose(f) == 0);
}

static Display *private_display(int argc, char **argv) {
    assert(argc == 2 && (!strcmp(argv[1], "0") || !strcmp(argv[1], "1")));
    assert(getenv("MIRELLE_X11_OBSERVER") && !strcmp(getenv("MIRELLE_X11_OBSERVER"), "1"));
    assert(getenv("MIRELLE_DISPOSABLE_DESKTOP") && !strcmp(getenv("MIRELLE_DISPOSABLE_DESKTOP"), "1"));
    Display *d = XOpenDisplay(NULL);
    assert(d);
    int major, event, error;
    int shm = XQueryExtension(d, "MIT-SHM", &major, &event, &error);
    printf("MIT-SHM=%d\n", shm);
    fflush(stdout);
    assert(shm == atoi(argv[1]));
    return d;
}
