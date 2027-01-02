/*
 * Optional libghostty-vt C API probe. Run with the library on the build path.
 * cc -std=c11 -Wall -Wextra -Werror docs/validation/ghostty.c \
 *    $(pkg-config --cflags --libs libghostty-vt) -o /tmp/ghostty-probe
 */
#include <assert.h>
#include <ghostty/vt.h>
#include <stdio.h>

#ifdef NDEBUG
#error "The probe needs assertions enabled"
#endif

static void feed(GhosttyTerminal term, const char *data) {
    for (; *data; ++data) {
        ghostty_terminal_vt_write(term, (const uint8_t *)data, 1);
    }
}

int main(void) {
    GhosttyTerminal term;
    GhosttyTerminalScreen screen;
    uint16_t x, y, cols;
    assert(ghostty_terminal_new(NULL, &term, 80, 24) == GHOSTTY_SUCCESS);

    // Fragment every code point, including a wide character and combining accent.
    feed(term, "\033[2;4H\033[38;2;10;20;30m猫e\xcc\x81");
    assert(ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_CURSOR_X, &x) == GHOSTTY_SUCCESS);
    assert(ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_CURSOR_Y, &y) == GHOSTTY_SUCCESS);
    assert(x == 6 && y == 1);

    feed(term, "\033[?1049h");
    assert(ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen) == GHOSTTY_SUCCESS);
    assert(screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE);
    feed(term, "\033[?1049l");
    assert(ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen) == GHOSTTY_SUCCESS);
    assert(screen == GHOSTTY_TERMINAL_SCREEN_PRIMARY);
    assert(ghostty_terminal_resize(term, 100, 32, 9, 17) == GHOSTTY_SUCCESS);
    assert(ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_COLS, &cols) == GHOSTTY_SUCCESS);
    assert(cols == 100);
    ghostty_terminal_free(term);
    puts("libghostty-vt passed UTF-8, cursor, alternate screen and resize checks");
}
