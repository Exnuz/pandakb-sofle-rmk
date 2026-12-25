#pragma once

#include <string.h>

/* Logical OLED coordinates after OLED_ROTATION_270: 32 x 128. */
static uint8_t dashboard_pixels[512];
static uint8_t dashboard_history[30];
static uint32_t dashboard_sample_time;
static bool dashboard_started;

typedef struct {
    char letter;
    uint8_t width;
    uint8_t rows[5];
} dashboard_glyph_t;

static const dashboard_glyph_t PROGMEM dashboard_font[] = {
    {'W',4,{9,9,9,15,6}}, {'I',3,{7,2,2,2,7}},
    {'N',4,{9,13,11,9,9}}, {'A',3,{2,5,7,5,5}},
    {'L',3,{4,4,4,4,7}}, {'T',3,{7,2,2,2,2}},
    {'C',3,{3,4,4,4,3}}, {'R',3,{6,5,6,5,5}},
    {'S',3,{3,4,2,1,6}}, {'H',3,{5,5,7,5,5}},
    {'F',3,{7,4,6,4,4}}, {'P',3,{6,5,6,4,4}},
    {'0',3,{7,5,5,5,7}}, {'1',3,{2,6,2,2,7}},
    {'2',3,{7,1,7,4,7}}, {'3',3,{7,1,7,1,7}},
    {'4',3,{5,5,7,1,1}}, {'5',3,{7,4,7,1,7}},
    {'6',3,{7,4,7,5,7}}, {'7',3,{7,1,1,1,1}},
    {'8',3,{7,5,7,5,7}}, {'9',3,{7,5,7,1,7}},
};

static void dashboard_pixel(uint8_t x, uint8_t y, bool on) {
    if (x >= 32 || y >= 128) return;
    uint16_t index = (uint16_t)(y / 8) * 32 + x;
    uint8_t mask = 1u << (y % 8);
    if (on) dashboard_pixels[index] |= mask;
    else dashboard_pixels[index] &= ~mask;
}

static void dashboard_rect(uint8_t x, uint8_t y, uint8_t w, uint8_t h, bool on) {
    for (uint8_t dy = 0; dy < h; ++dy)
        for (uint8_t dx = 0; dx < w; ++dx)
            dashboard_pixel(x + dx, y + dy, on);
}

static const dashboard_glyph_t *dashboard_glyph(char letter) {
    for (uint8_t i = 0; i < sizeof(dashboard_font) / sizeof(dashboard_font[0]); ++i)
        if (pgm_read_byte(&dashboard_font[i].letter) == (uint8_t)letter) return &dashboard_font[i];
    return NULL;
}

static uint8_t dashboard_text_width(const char *text, uint8_t scale) {
    uint8_t width = 0;
    for (; *text; ++text) {
        const dashboard_glyph_t *g = dashboard_glyph(*text);
        if (g) width += pgm_read_byte(&g->width) * scale + 1;
    }
    return width ? width - 1 : 0;
}

static void dashboard_text(const char *text, uint8_t x, uint8_t y, uint8_t scale, bool on) {
    for (; *text; ++text) {
        const dashboard_glyph_t *g = dashboard_glyph(*text);
        if (!g) continue;
        uint8_t width = pgm_read_byte(&g->width);
        for (uint8_t row = 0; row < 5; ++row)
            for (uint8_t col = 0; col < width; ++col)
                if (pgm_read_byte(&g->rows[row]) & (1u << (width - col - 1)))
                    dashboard_rect(x + col * scale, y + row * scale, scale, scale, on);
        x += width * scale + 1;
    }
}

static void dashboard_badge(const char *label, uint8_t y, bool active) {
    dashboard_rect(1, y, 30, 1, true);
    dashboard_rect(1, y + 10, 30, 1, true);
    dashboard_rect(0, y + 1, 1, 9, true);
    dashboard_rect(31, y + 1, 1, 9, true);
    /* Keep a black one-pixel gutter between the frame and active fill. */
    if (active) dashboard_rect(2, y + 2, 28, 7, true);
    dashboard_text(label, (32 - dashboard_text_width(label, 1)) / 2, y + 3, 1, !active);
}

static void render_dashboard_modifiers(void) {
    uint8_t mods = get_mods() | get_oneshot_mods() | get_weak_mods();
    memset(dashboard_pixels + 256, 0, 256);
    dashboard_badge("WIN",   68, mods & MOD_MASK_GUI);
    dashboard_badge("ALT",   80, mods & MOD_MASK_ALT);
    dashboard_badge("CTRL",  92, mods & MOD_MASK_CTRL);
    dashboard_badge("SHIFT",104, mods & MOD_MASK_SHIFT);
    dashboard_badge("CAPS", 116, host_keyboard_led_state().caps_lock);
    oled_set_cursor(0, 8);
    /* Publish the completed image once: unchanged pixels stay clean. */
    oled_write_raw((const char *)dashboard_pixels + 256, 256);
}

static void dashboard_line(int x0, int y0, int x1, int y1) {
    int dx = abs(x1 - x0), sx = x0 < x1 ? 1 : -1;
    int dy = -abs(y1 - y0), sy = y0 < y1 ? 1 : -1;
    int error = dx + dy;
    for (;;) {
        dashboard_pixel(x0, y0, true);
        if (x0 == x1 && y0 == y1) break;
        int twice = 2 * error;
        if (twice >= dy) { error += dy; x0 += sx; }
        if (twice <= dx) { error += dx; y0 += sy; }
    }
}

static uint8_t dashboard_graph_y(uint8_t wpm) {
    if (wpm > 120) wpm = 120;
    return 108 - ((uint16_t)wpm * 55 + 60) / 120;
}

static void dashboard_columns(const uint8_t *columns, uint8_t count, uint8_t x, uint8_t y) {
    for (uint8_t col = 0; col < count; ++col)
        for (uint8_t row = 0; row < 8; ++row)
            if (pgm_read_byte(columns + col) & (1u << row)) dashboard_pixel(x + col, y + row, true);
}

static void render_dashboard_graph(void) {
    static bool drawn;
    static uint8_t previous_wpm;
    uint8_t wpm = get_current_wpm();
    uint32_t now = timer_read32();
    bool sampled = false;
    if (!dashboard_started) {
        dashboard_started = true;
        dashboard_sample_time = now;
    }
    uint32_t steps = (uint32_t)(now - dashboard_sample_time) / 2000;
    if (steps) {
        dashboard_sample_time += steps * 2000;
        if (steps >= 30) memset(dashboard_history, 0, sizeof(dashboard_history));
        else {
            memmove(dashboard_history, dashboard_history + steps, 30 - steps);
            memset(dashboard_history + 30 - steps, 0, steps);
        }
        /* Unknown samples after a long pause stay zero; never invent a plateau. */
        dashboard_history[29] = wpm;
        sampled = true;
    }
    /* SPLIT_OLED_ENABLE controls sleep; graph updates must not wake the slave. */
    if (!is_oled_on()) { drawn = false; return; }
    if (drawn && !sampled && previous_wpm == wpm) return;
    drawn = true;
    previous_wpm = wpm;
    memset(dashboard_pixels, 0, sizeof(dashboard_pixels));

    /* The original Panda font, matching the approved preview. */
    static const uint8_t PROGMEM title[] = { 0x3f,0x40,0x38,0x40,0x3f,0x0,0x7f,0x9,0x9,0x9,0x6,0x0,0x7f,0x2,0x1c,0x2,0x7f };
    static const uint8_t PROGMEM seconds[] = { 0x48,0x54,0x54,0x54,0x24 };
    dashboard_columns(title, sizeof(title), 7, 3);
    char number[4];
    uint8_t count = 0;
    if (wpm >= 100) number[count++] = '0' + wpm / 100;
    if (wpm >= 10) number[count++] = '0' + wpm / 10 % 10;
    number[count++] = '0' + wpm % 10;
    number[count] = 0;
    dashboard_text(number, (32 - dashboard_text_width(number, 3)) / 2, 16, 3, true);
    dashboard_rect(0, 37, 32, 1, true);
    dashboard_text("120", 0, 44, 1, true);
    dashboard_line(0, 53, 0, 108);
    dashboard_line(0, 108, 31, 108);
    dashboard_rect(1, 53, 2, 1, true);
    dashboard_rect(1, 81, 2, 1, true);
    for (uint8_t i = 1; i < 30; ++i)
        dashboard_line(i, dashboard_graph_y(dashboard_history[i - 1]), i + 1, dashboard_graph_y(dashboard_history[i]));
    dashboard_text("0", 0, 114, 1, true);
    dashboard_text("60", 0, 122, 1, true);
    dashboard_columns(seconds, sizeof(seconds), 8, 120);
    dashboard_text("0", 28, 122, 1, true);
    oled_set_cursor(0, 0);
    oled_write_raw((const char *)dashboard_pixels, sizeof(dashboard_pixels));
}
