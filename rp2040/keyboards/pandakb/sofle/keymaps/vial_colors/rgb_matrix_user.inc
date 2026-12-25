// SPDX-License-Identifier: GPL-2.0-or-later
// Included repeatedly by QMK's RGB Matrix effect generator: no include guard.
RGB_MATRIX_EFFECT(FINGER_GUIDE)

#ifdef RGB_MATRIX_CUSTOM_EFFECT_IMPLS
static bool FINGER_GUIDE(effect_params_t *params) {
    // PandaKB's 36 LEDs per half: 0..6 are not key lights.
    // 0=pinky, 1=ring, 2=middle, 3=index, 4=thumb, 255=off.
    static const uint8_t PROGMEM groups[36] = {
        255, 255, 255, 255, 255, 255, 255,
        4, 0, 0, 0, 0, 0, 0, 0, 0, 4, 4,
        1, 1, 1, 1, 2, 2, 2, 2, 4, 4,
        3, 3, 3, 3, 3, 3, 3, 3,
    };
    // Exact RGB samples from the colored key borders in the reference image.
    static const uint8_t PROGMEM palette[5][3] = {
        {185, 160, 196}, // pinky: lavender
        {212, 179, 107}, // ring: warm yellow
        {128, 170, 167}, // middle: teal
        {149, 180, 123}, // index: green
        {199, 214, 194}, // thumbs: pale green-white
    };
    RGB_MATRIX_USE_LIMITS(led_min, led_max);
    const uint8_t brightness = rgb_matrix_get_val();
    for (uint8_t i = led_min; i < led_max; ++i) {
        const uint8_t group = pgm_read_byte(&groups[i % 36]);
        uint8_t color[3] = {0, 0, 0};
        if (group < 5) {
            for (uint8_t c = 0; c < 3; ++c) {
                color[c] = (uint16_t)pgm_read_byte(&palette[group][c]) * brightness / 255;
            }
        }
        rgb_matrix_set_color(i, color[0], color[1], color[2]);
    }
    return rgb_matrix_check_finished_leds(led_max);
}
#endif
