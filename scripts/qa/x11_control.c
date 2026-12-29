/* Negative control. A third process on a fresh private test display.
 * It never controls Mirelle or the two observers. Cover two points
 * with black, or show rows 164..169 of drawing 12 while 11 is visible.
 * The one-level variant toggles one blue bit at one stationary point.
 * The current target art is 384 x 384. No captured colors leave memory.
 */
#include "x11_private.h"

typedef unsigned long Drawable;
typedef void *GC;
extern Drawable XCreateSimpleWindow(Display *, Drawable, int, int, unsigned, unsigned, unsigned, unsigned long, unsigned long);
extern Drawable XCreatePixmap(Display *, Drawable, unsigned, unsigned, unsigned);
extern GC XCreateGC(Display *, Drawable, unsigned long, void *);
extern int XSetForeground(Display *, GC, unsigned long);
extern int XDrawPoint(Display *, Drawable, GC, int, int);
extern int XFreeGC(Display *, GC);
extern int XFreePixmap(Display *, Drawable);
extern int XSetWindowBackgroundPixmap(Display *, Drawable, Drawable);
extern int XMapRaised(Display *, Drawable);
extern int XUnmapWindow(Display *, Drawable);
extern int XDestroyWindow(Display *, Drawable);
extern int XSync(Display *, int);

enum { side = 384, size = side * side, total = 101, px = 236, py = 224, probe = 8 };
static uint32_t pixels[3][size];
static uint32_t signature[19][probe * probe];
static int selected[total];

static void load_reference(void) {
    FILE *art = file("192", "reference.bgra", "rb");
    /* This client only schedules an overlay. Reading a third full window
     * at 100 Hz can starve the actual observers. Verify our small trigger
     * patch against all drawings. The observers still check all 54,675
     * opaque points, independently, on every recognized read. */
    static uint32_t frame[size];
    for (int f = 0; f < 19; ++f) {
        assert(fread(frame, sizeof(uint32_t), size, art) == size);
        if (f >= 10 && f <= 12) memcpy(pixels[f-10], frame, sizeof(frame));
        for (int i = 0; i < probe * probe; ++i) {
            uint32_t color = frame[(py + i / probe) * side + px + i % probe];
            assert((color >> 24) == 255);
            signature[f][i] = color;
        }
    }
    assert(fgetc(art) == EOF && !ferror(art) && fclose(art) == 0);
    for (int f = 0; f < 19; ++f) {
        for (int target = 10; target <= 11; ++target) {
            if (target == f) continue;
            int distinct = 0;
            for (int i = 0; i < probe * probe; ++i) {
                int differs = 0;
                for (int shift = 0; shift <= 16; shift += 8) {
                    int a = (signature[f][i] >> shift) & 255;
                    int b = (signature[target][i] >> shift) & 255;
                    differs |= abs(a - b) > 6;
                }
                distinct += differs;
            }
            assert(distinct >= 20);
        }
    }
}

static int drawing(XImage *image) {
    int live = 3;
    for (int i = 0; i < probe * probe && live; ++i) {
        unsigned color = XGetPixel(image, i % probe, i / probe);
        if ((live & 1) && !matches(color, signature[10][i])) live &= ~1;
        if ((live & 2) && !matches(color, signature[11][i])) live &= ~2;
    }
    assert(live != 3);
    return live == 1 ? 10 : live == 2 ? 11 : -1;
}

static Drawable cover(Display *d, Drawable root, int x, int y, int black) {
    /* Cover all differing points. Otherwise the switch to 12 repairs the
     * planted seam before the end of the exposure. */
    int left = black ? 230 : 178, top = black ? 189 : 164;
    unsigned w = black ? 7 : 88, h = black ? 2 : 80;
#ifdef MIRELLE_ONE_LEVEL
    left = 196;
    top = 282;
    w = h = 1;
    puts("one-level=196,282,blue");
#endif
    Drawable window = XCreateSimpleWindow(d, root, x + left, y + top, w, h, 0, 0, 0);
    Drawable pixmap = XCreatePixmap(d, root, w, h, 24);
    GC gc = XCreateGC(d, pixmap, 0, NULL);
    assert(window && pixmap && gc);
    int changed = 0, from_next = 0;
    for (unsigned row = 0; row < h; ++row) {
        for (unsigned col = 0; col < w; ++col) {
            int i = (top + row) * side + (left + col);
            unsigned value = pixels[!black && top + row >= 170 ? 1 : 2][i];
            if (black && ((col == 0 && row == 0) || (col == 6 && row == 1))) value = 0;
#ifdef MIRELLE_ONE_LEVEL
            assert(pixels[1][i] == pixels[2][i] && (pixels[1][i] >> 24) == 255);
            value = pixels[1][i] ^ 1u;
#endif
            if ((pixels[1][i] >> 24) == 255 && !matches(value, pixels[1][i])) ++changed;
            if ((pixels[2][i] >> 24) == 255 && !matches(value, pixels[2][i])) ++from_next;
            XSetForeground(d, gc, value & 0xffffff);
            XDrawPoint(d, pixmap, gc, col, row);
        }
    }
#ifdef MIRELLE_ONE_LEVEL
    assert(changed == 1 && from_next == 1);
#else
    assert(changed == (black ? 2 : 56));
    assert(from_next == (black ? 2 : 1106));
#endif
    XSetWindowBackgroundPixmap(d, window, pixmap);
    XFreePixmap(d, pixmap);
    XFreeGC(d, gc);
    XSync(d, 0);
    return window;
}

int main(int argc, char **argv) {
    Display *d = private_display(argc, argv);
    int black = atoi(argv[1]);
    Drawable root = XDefaultRootWindow(d);
    FILE *plan = file(".", "injections.txt", "r");
    int plays, target, expected = 0;
    assert(fscanf(plan, "%d", &plays) == 1 && plays > 0 && plays <= total);
    while (fscanf(plan, "%d", &target) == 1) {
        assert(target >= 0 && target < plays && !selected[target]);
        selected[target] = 1;
        ++expected;
    }
    assert(expected && feof(plan));
    fclose(plan);
    unsigned long long deadline = now_us() + 830000000ULL;
    while (!present("192", "start")) {
        assert(now_us() < deadline);
        pause_ms(10);
    }
    int x, y, width;
    FILE *pos = file("192", "area.txt", "r");
    assert(fscanf(pos, "%d %d %d", &x, &y, &width) == 3);
    assert(x >= 0 && y >= 0 && width == side && x <= 1280 - side && y <= 720 - side);
    fclose(pos);
    load_reference();
    Drawable overlay = cover(d, root, x, y, black);
    signal_ready(".", "overlay-ready");
    FILE *log = file(".", "injections.csv", "wx");
    fputs("play,ten_us,eleven_us,before_us,mapped_us,closing_us,closed_us\n", log);
    FILE *triggers = file(".", "triggers.csv", "wx");
    fputs("play,drawing,time_us\n", triggers);
    int seen = 0, armed = 0, damaged = 0, found_eleven = 0;
    unsigned long long ten = 0;
    while (!present("192", "done")) {
        assert(now_us() < deadline);
        XImage *view = XGetImage(d, root, x + px, y + py, probe, probe, ~0UL, z_pixmap);
        assert(view);
        int current = drawing(view);
        XDestroyImage(view);
        unsigned long long at = now_us();
        if (current == 10 && at - ten > 500000) {
            assert(seen < plays);
            ten = at;
            found_eleven = 0;
            fprintf(triggers, "%d,10,%llu\n", seen, ten);
            assert(fflush(triggers) == 0);
            armed = selected[seen++];
        }
        if (current == 11 && seen && !found_eleven) {
            found_eleven = 1;
            fprintf(triggers, "%d,11,%llu\n", seen - 1, at);
            assert(fflush(triggers) == 0);
            if (armed && at - ten >= 230000)
                fprintf(stderr, "Missed play %d. Drawing 11 arrived %llu us after 10.\n", seen - 1, at - ten);
        }
        if (current == 11 && armed && at - ten < 230000) {
            armed = 0;
            pause_ms(19);
            unsigned long long before = now_us();
            XMapRaised(d, overlay);
            XSync(d, 0);
            unsigned long long mapped = now_us();
            /* One storyboard interval, independent of both capture loops. */
            pause_ms(100);
            unsigned long long closing = now_us();
            XUnmapWindow(d, overlay);
            XSync(d, 0);
            unsigned long long closed = now_us();
            fprintf(log, "%d,%llu,%llu,%llu,%llu,%llu,%llu\n", seen - 1, ten, at, before, mapped, closing, closed);
            assert(fflush(log) == 0);
            damaged++;
        }
        pause_ms(10);
    }
    assert(fclose(log) == 0 && fclose(triggers) == 0);
    XDestroyWindow(d, overlay);
    XCloseDisplay(d);
    printf("%d of %d plays observed, %d of %d overlays placed\n", seen, plays, damaged, expected);
    return seen != plays || damaged != expected;
}
