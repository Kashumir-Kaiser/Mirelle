/* B06. Screen-side cross-check of ordinary playback, independent of GDI.
 * Read every fully opaque pixel on the private Xvfb root. Record IDs,
 * compatibility masks and times only. Never persist raw screen colors. */
#include "x11_private.h"

enum { frames = 19, max_pixels = 384 * 384 };
static uint32_t art[frames][max_pixels];
static int points[max_pixels];

static unsigned long long wall_us(void) {
    struct timespec t;
    assert(clock_gettime(CLOCK_REALTIME, &t) == 0);
    return t.tv_sec * 1000000ULL + t.tv_nsec / 1000;
}

/* The wall clock links the two processes. The monotonic clock measures
 * every read and detects jumps. Calibration never repeats a capture. */
static void anchor(FILE *clocks) {
    for (int i = 0; i < 3; ++i) {
        unsigned long long a = now_us();
        unsigned long long b = wall_us();
        unsigned long long c = now_us();
        fprintf(clocks, "%llu,%llu,%llu\n", a, b, c);
    }
}

static int load_art(const char *dir, int side) {
    FILE *data = file(dir, "reference.bgra", "rb");
    for (int f = 0; f < frames; ++f)
        assert(fread(art[f], sizeof(uint32_t), side * side, data) == (size_t)(side * side));
    assert(fgetc(data) == EOF && !ferror(data));
    fclose(data);
    int changed = 0, opaque = 0;
    for (int i = 0; i < side * side; ++i) {
        int same = 1, alpha = art[0][i] >> 24;
        assert(art[0][i] == art[17][i]);
        for (int f = 1; f < frames; ++f) {
            assert((int)(art[f][i] >> 24) == alpha);
            same &= art[f][i] == art[0][i];
        }
        /* Match the moving points first to eliminate candidates, then
         * require the same drawing across all the stationary points. */
        if (!same) {
            assert(alpha == 255);
            points[changed++] = i;
        } else if (alpha == 255) {
            points[max_pixels - 1 - opaque++] = i;
        }
    }
    assert(changed > 0 && opaque > 0 && changed + opaque <= max_pixels);
    memmove(points + changed, points + max_pixels - opaque, (size_t)opaque * sizeof(int));
    return changed + opaque;
}

static int classify(XImage *image, int side, int count) {
    unsigned live = ((1u << frames) - 1u) & ~(1u << 17);
    for (int k = 0; k < count; ++k) {
        int i = points[k];
        uint32_t color = XGetPixel(image, i % side, i / side);
        for (unsigned options = live; options; options &= options - 1u) {
            int f = __builtin_ctz(options);
            if (!matches(color, art[f][i])) live &= ~(1u << f);
        }
        if (!live) break;
    }
    if (live) {
        assert((live & (live - 1u)) == 0);
        return __builtin_ctz(live);
    }
    return -1;
}

/* Use scan order across the opaque points of the same image. One bit
 * per compatible drawing, bit 19 for unmatched black, zero for other
 * unmatched colors. The reading hold represents both 0 and 17. */
static void failure(FILE *out, XImage *image, int side, int count,
                    unsigned long long begin, unsigned long long end,
                    int *black, int *outside) {
    fprintf(out, "%llu,%llu,", begin, end);
    unsigned last = 0;
    int span = 0, recorded = 0;
    for (int i = 0; i < side * side; ++i) {
        if ((art[0][i] >> 24) != 255) continue;
        uint32_t color = XGetPixel(image, i % side, i / side);
        unsigned mask = 0;
        for (int f = 0; f < frames; ++f)
            if (f != 17 && matches(color, art[f][i])) mask |= 1u << f;
        if (!mask) {
            ++*outside;
            if (matches(color, 0)) {
                ++*black;
                mask = 1u << 19;
            }
        }
        if (span && mask != last) {
            fprintf(out, "%d:%x;", span, last);
            span = 0;
        }
        last = mask;
        ++span;
        ++recorded;
    }
    assert(recorded == count && span);
    fprintf(out, "%d:%x;\n", span, last);
    assert(fflush(out) == 0 && !ferror(out));
    long size = ftell(out);
    assert(size > 0 && size <= 16 * 1024 * 1024 + (long)strlen("begin_us,end_us,runs\n"));
}

int main(int argc, char **argv) {
    Display *d = private_display(argc, argv);
    puts("rgb_tolerance=0");
    unsigned long root = XDefaultRootWindow(d);
    const char *all = getenv("MIRELLE_PRESENTATION_ALL_SCALES");
    assert(!all || !strcmp(all, "1"));
    unsigned long long deadline = now_us() + (all ? 1920000000ULL : 840000000ULL);
    int failures = 0;
    for (int dpi = 96; dpi <= 192; dpi += all ? 24 : 96) {
        char dir[12];
        snprintf(dir, sizeof(dir), "%d", dpi);
        while (!present(dir, "start")) {
            assert(now_us() < deadline);
            pause_ms(1);
        }
        int x, y, side;
        FILE *area = file(dir, "area.txt", "r");
        assert(fscanf(area, "%d %d %d", &x, &y, &side) == 3);
        assert(side == dpi * 2 && x >= 0 && y >= 0 && x <= 1280 - side && y <= 720 - side);
        fclose(area);
        int count = load_art(dir, side);
        FILE *clocks = file(dir, "x11-clock.csv", "wx");
        FILE *leads = file(dir, "x11-leads.csv", "wx");
        fputs("trial,read\n", leads);
        FILE *out = file(dir, "x11.csv", "wx");
        FILE *masks = file(dir, "x11-masks.csv", "wx");
        fputs("begin_us,end_us,runs\n", masks);
        assert(fflush(masks) == 0);
        fputs("begin_us,unix_us,end_us\n", clocks);
        fputs("begin_us,end_us,drawing,black,neither\n", out);
        int reads = 0, bad = 0, trial = 1;
        /* One writer per stream. The offsets are local to each reader.
         * No per-sample filename lookup or creation for pre-roll. */
        FILE *requests = file(dir, "lead-requests.txt", "rb");
        FILE *replies = file(dir, "lead-replies.txt", "ab");
        anchor(clocks);
        for (;;) {
            /* Keep the window alive for a whole read after the final
             * clip. A fixed sleep cannot guarantee this under preemption. */
            const int final_read = present(dir, "done");
            unsigned char request;
            ssize_t handshake = read(fileno(requests), &request, 1);
            assert(handshake == 0 || (handshake == 1 && request == '?'));
            unsigned long long begin = now_us();
            assert(begin < deadline);
            XImage *image = XGetImage(d, root, x, y, side, side, ~0UL, z_pixmap);
            assert(image);
            unsigned long long end = now_us();
            if (handshake) {
                /* Never condition the acknowledgement on the drawing. */
                fprintf(leads, "%d,%d\n", trial, reads + 1);
                assert(fputc('!', replies) == '!' && fflush(replies) == 0);
                ++trial;
            }
            int black = 0, neither = 0;
            int id = classify(image, side, count);
            if (id < 0) failure(masks, image, side, count, begin, end, &black, &neither);
            XDestroyImage(image);
            fprintf(out, "%llu,%llu,%d,%d,%d\n", begin, end, id, black, neither);
            bad += id == -1;
            if (++reads == 1) signal_ready(dir, "ready");
            if (reads % 100 == 0) anchor(clocks);
            /* Limit the rate. Do not add a full delay to slower reads. */
            unsigned long long cost = now_us() - begin;
            pause_ms(cost < 1000 ? 3 : (cost < 2000 ? 2 : 1));
            if (final_read) break;
        }
        anchor(clocks);
        assert(fclose(requests) == 0 && fclose(replies) == 0);
        assert(fclose(clocks) == 0 && fclose(out) == 0 && fclose(leads) == 0);
        assert(fclose(masks) == 0);
        printf("%d DPI %d opaque %d X11 reads %d unidentified\n", dpi, count, reads, bad);
        fflush(stdout);
        failures |= bad != 0;
        signal_ready(dir, "ended");
    }
    XCloseDisplay(d);
    return failures;
}
