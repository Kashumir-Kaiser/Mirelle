/* B06. One independent observer of two compiled drawings. */
#include "x11_private.h"

enum { side = 384, pixels = side * side };
static uint32_t reference[2][pixels];
static int points[pixels];

/* Revisit the same XImage only on a fault. Never make a replacement read.
 * Classify the opaque reference points, never log raw desktop colors. */
static void failure_points(FILE *out, XImage *image, int count,
                           unsigned long long begin, unsigned long long end) {
    fprintf(out, "%llu,%llu,", begin, end);
    char last = 0;
    int length = 0;
    for (int j = 0; j < count; ++j) {
        int i = points[j];
        uint32_t v = XGetPixel(image, i % side, i / side);
        int a = matches(v, reference[0][i]);
        int b = matches(v, reference[1][i]);
        char tag = a ? (b ? 'C' : 'A') : b ? 'B' : matches(v, 0) ? 'K' : 'X';
        if (length && last != tag) {
            fprintf(out, "%c%d", last, length);
            length = 0;
        }
        ++length;
        last = tag;
    }
    fprintf(out, "%c%d\n", last, length);
}

int main(int argc, char **argv) {
    Display *d = private_display(argc, argv);
    unsigned long root = XDefaultRootWindow(d);
    const char *cases[] = {"hold", "identical", "burst", "rapid", "paced"};
    unsigned long long deadline = now_us() + 600000000ULL;
    while (!present("hold", "start")) {
        assert(now_us() < deadline);
        pause_ms(1);
    }

    int x, y, width;
    FILE *area = file(".", "area.txt", "r");
    assert(fscanf(area, "%d %d %d", &x, &y, &width) == 3);
    assert(width == side && x >= 0 && y >= 0 && x <= 1280 - side && y <= 720 - side);
    fclose(area);
    FILE *pair = file(".", "reference.bgra", "rb");
    assert(fread(reference, sizeof(reference), 1, pair) == 1 && fgetc(pair) == EOF);
    fclose(pair);
    int count = 0;
    for (int i = 0; i < pixels; ++i) {
        assert((reference[0][i] >> 24) == (reference[1][i] >> 24));
        if ((reference[0][i] >> 24) == 255) points[count++] = i;
        else assert(reference[0][i] == reference[1][i]);
    }
    assert(count > 0);
    printf("opaque=%d\n", count);
    puts("rgb_tolerance=0");

    int failed = 0;
    for (size_t k = 0; k < sizeof(cases) / sizeof(*cases); ++k) {
        const char *name = cases[k];
        while (!present(name, "start")) {
            assert(now_us() < deadline);
            pause_ms(1);
        }
        unsigned long long zero = now_us();
        FILE *log = file(name, "x11.csv", "wx");
        fputs("begin_us,end_us,drawing,black,neither\n", log);
        FILE *details = file(name, "x11-points.csv", "wx");
        fputs("begin_us,end_us,runs\n", details);
        int reads = 0, bad = 0;
        while (!present(name, "done")) {
            unsigned long long start = now_us();
            assert(start < deadline);
            XImage *image = XGetImage(d, root, x, y, side, side, ~0UL, z_pixmap);
            assert(image);
            unsigned long long end = now_us();
            int first = 1, second = 1, neither = 0, black = 0;
            for (int j = 0; j < count; ++j) {
                int i = points[j];
                uint32_t v = XGetPixel(image, i % side, i / side);
                int a = matches(v, reference[0][i]);
                int b = matches(v, reference[1][i]);
                first &= a;
                second &= b;
                if (!a && !b) {
                    ++neither;
                    black += matches(v, 0);
                }
            }
            int id = first ? 11 : second ? 12 : -1;
            if (id < 0) failure_points(details, image, count, start - zero, end - zero);
            XDestroyImage(image);
            bad += id < 0;
            fprintf(log, "%llu,%llu,%d,%d,%d\n", start - zero, end - zero, id, black, neither);
            if (++reads == 1) signal_ready(name, "ready");
            pause_ms(1);
        }
        assert(fclose(log) == 0);
        assert(fclose(details) == 0);
        printf("%s %d X11 reads %d unidentified\n", name, reads, bad);
        fflush(stdout);
        failed |= bad > 0;
        signal_ready(name, "ended");
    }
    XCloseDisplay(d);
    return failed;
}
