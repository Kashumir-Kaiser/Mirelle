/* Unit fixture for the timed reader. Supply five opaque points in memory,
 * with two transparent gaps. This never opens a display. The Rust GDI test
 * presents the same five pixels to its own implementation. */
#define main observe_private_display
#include "x11_motion.c"
#undef main

static const int width = 3;
static uint32_t sample[9];

unsigned long XGetPixel(XImage *unused, int x, int y) {
    assert(!unused && x >= 0 && y >= 0 && x < width && y < width);
    return sample[y * width + x];
}

int main(void) {
    const int locations[] = {0, 2, 4, 5, 8};
    const unsigned colors[] = {0x141414, 0x141414, 0x0a0a0a, 0x000000, 0x0a0a0b};
    const unsigned second[] = {20, 20, 10, 30, 30};
    int count = 5;
    for (int k = 0; k < count; ++k) {
        int i = locations[k];
        points[count - 1 - k] = i;
        for (int f = 0; f < frames; ++f) {
            unsigned value = f == 11 ? 10 : f == 12 ? second[k] : 100;
            art[f][i] = 0xff000000 | (value * 0x010101);
        }
        sample[i] = art[11][i];
    }
    assert(classify(NULL, width, count) == 11);
    for (int k = 0; k < count; ++k) {
        for (int c = 0; c < 24; c += 8) {
            int i = locations[k];
            sample[i] ^= 1u << c;
            assert(classify(NULL, width, count) == -1);
            sample[i] ^= 1u << c;
        }
    }
    assert(matches(0x00777675, 0xff777675));
    for (int k = 0; k < count; ++k) sample[locations[k]] = colors[k];
    assert(classify(NULL, width, count) == -1);
    int black = 0, outside = 0;
    FILE *record = tmpfile();
    assert(record);
    failure(record, NULL, width, count, 8, 42, &black, &outside);
    assert(black == 1 && outside == 2);
    rewind(record);
    char text[128];
    assert(fgets(text, sizeof(text), record));
    assert(fgetc(record) == EOF && !ferror(record));
    assert(fclose(record) == 0);
    fputs(text, stdout);
    return 0;
}
