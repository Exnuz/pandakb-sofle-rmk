// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include "key_colors.h"

// First entry in vial.json customKeycodes uses QK_KB_0.
enum finger_guide_keycodes { FG_TOG = QK_KB_0, KC_LAYER_COLORS = QK_KB_1 };

static uint8_t finger_guide_previous_mode = RGB_MATRIX_SOLID_COLOR;
static bool finger_guide_previous_enabled = true;

bool process_record_user(uint16_t keycode, keyrecord_t *record) {
    if (keycode == KC_LAYER_COLORS) {
        if (record->event.pressed) {
            rgb_matrix_enable();
            rgb_matrix_mode(RGB_MATRIX_COMMUNITY_MODULE_key_colors);
            key_colors_on_mode_enter();
        }
        return false;
    }
    if (keycode != FG_TOG) {
        return true;
    }
    if (record->event.pressed) {
        if (rgb_matrix_get_mode() == RGB_MATRIX_CUSTOM_FINGER_GUIDE) {
            rgb_matrix_enable_noeeprom();
            rgb_matrix_mode_noeeprom(finger_guide_previous_mode);
            if (!finger_guide_previous_enabled) {
                rgb_matrix_disable_noeeprom();
            }
        } else {
            finger_guide_previous_mode = rgb_matrix_get_mode();
            finger_guide_previous_enabled = rgb_matrix_is_enabled();
            rgb_matrix_enable_noeeprom();
            rgb_matrix_mode_noeeprom(RGB_MATRIX_CUSTOM_FINGER_GUIDE);
        }
    }
    return false;
}
