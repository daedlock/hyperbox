#pragma once

#include <cstdint>

// HYPERBOX_DEBUG_WHEEL=1: logs every wheel event that reaches the window and each item it is
// offered to, and turns on the WheelScroller's own log (category hyperbox.wheel). Call after the
// QGuiApplication exists.
void hyperbox_app_install_wheel_debug();

// Tests only: sends one wheel event at (x, y) in the first window's coordinates through Qt's
// platform input path (QWindowSystemInterface), as the Wayland plugin does: a touchpad sends
// pixel deltas with scroll phases (source SynthesizedBySystem, ScrollBegin without a delta), a
// mouse wheel sends angle deltas without a phase. `modifiers` are the Qt::KeyboardModifiers held.
// `timestamp` is the event time in ms; below 0, a clock's.
bool hyperbox_app_send_wheel(double x, double y, std::int32_t pixel_dx, std::int32_t pixel_dy,
                            std::int32_t angle_dx, std::int32_t angle_dy, std::int32_t phase,
                            bool touchpad, std::int32_t modifiers, std::int64_t timestamp);

// Tests only: one touchpad pinch at (x, y) through the same path, as the Wayland plugin sends it:
// a begin, one zoom step to `scale` times the size, an end.
bool hyperbox_app_send_pinch(double x, double y, double scale);

// Tests only: move the pointer within the capture window through Qt platform input.
bool hyperbox_app_move_pointer(double x, double y);

// Tests only: press and release a mouse button in the capture window through Qt platform input.
bool hyperbox_app_click_pointer(double x, double y, std::int32_t button);

// Tests only: one mouse event in the capture window through Qt platform input, for a drag:
// `kind` 0 presses `button`, 1 moves with it held, 2 releases it.
bool hyperbox_app_mouse_pointer(double x, double y, std::int32_t button, std::int32_t kind);
