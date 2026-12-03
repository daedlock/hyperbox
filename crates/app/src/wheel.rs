//! Wheel input: the `HYPERBOX_DEBUG_WHEEL=1` log, and `WheelInput`, a QML singleton that tests use
//! to send wheel events through Qt's platform input path, as the Wayland plugin does.

// A wheel event has this many parts (position, two deltas on two axes, phase, source, modifiers,
// time); the bridge mirrors Qt's own handleWheelEvent.
#![allow(clippy::too_many_arguments)]

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("wheel.h");
        /// Installs the wheel log when HYPERBOX_DEBUG_WHEEL is set. Call after the QGuiApplication
        /// exists.
        fn hyperbox_app_install_wheel_debug();
        fn hyperbox_app_click_pointer(x: f64, y: f64, button: i32) -> bool;
        fn hyperbox_app_mouse_pointer(x: f64, y: f64, button: i32, kind: i32) -> bool;
        fn hyperbox_app_move_pointer(x: f64, y: f64) -> bool;
        fn hyperbox_app_send_wheel(
            x: f64,
            y: f64,
            pixel_dx: i32,
            pixel_dy: i32,
            angle_dx: i32,
            angle_dy: i32,
            phase: i32,
            touchpad: bool,
            modifiers: i32,
            timestamp: i64,
        ) -> bool;
        fn hyperbox_app_send_pinch(x: f64, y: f64, scale: f64) -> bool;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type WheelInput = super::WheelInputRust;

        /// Tests only: press and release a mouse button inside the offscreen window.
        #[qinvokable]
        fn click(self: &WheelInput, x: f64, y: f64, button: i32) -> bool;

        /// Tests only: a drag through Qt platform input: `kind` 0 presses `button`, 1 moves
        /// with it held, 2 releases it.
        #[qinvokable]
        fn mouse(self: &WheelInput, x: f64, y: f64, button: i32, kind: i32) -> bool;

        /// Tests only: one pointer-motion event inside the offscreen window.
        #[qinvokable]
        #[cxx_name = "movePointer"]
        fn move_pointer(self: &WheelInput, x: f64, y: f64) -> bool;

        /// Tests only: one wheel event at (x, y) in the window, through QWindowSystemInterface.
        /// `phase` is a Qt.ScrollPhase. Like the Wayland plugin, a touchpad sends `pixelDy` with
        /// angleDy = 12 × pixelDy, a mouse wheel sends `angleDy` (120 a notch) and no phase.
        #[qinvokable]
        #[cxx_name = "send"]
        fn send(
            self: &WheelInput,
            x: f64,
            y: f64,
            pixel_dy: i32,
            angle_dy: i32,
            phase: i32,
            touchpad: bool,
        ) -> bool;

        /// Tests only: `send` with Ctrl held, as for a zoom.
        #[qinvokable]
        #[cxx_name = "sendCtrl"]
        fn send_ctrl(
            self: &WheelInput,
            x: f64,
            y: f64,
            pixel_dy: i32,
            angle_dy: i32,
            phase: i32,
            touchpad: bool,
        ) -> bool;

        /// Tests only: one wheel event with both axes, the modifiers held (Qt.KeyboardModifiers)
        /// and the event time in ms, as `send` otherwise: for gestures, whose speed depends on
        /// the time between events.
        #[qinvokable]
        #[cxx_name = "sendAt"]
        fn send_at(
            self: &WheelInput,
            x: f64,
            y: f64,
            pixel_dx: i32,
            pixel_dy: i32,
            angle_dx: i32,
            angle_dy: i32,
            phase: i32,
            touchpad: bool,
            modifiers: i32,
            timestamp: f64,
        ) -> bool;

        /// Tests only: one touchpad pinch at (x, y) to `scale` times the size, through
        /// QWindowSystemInterface.
        #[qinvokable]
        fn pinch(self: &WheelInput, x: f64, y: f64, scale: f64) -> bool;
    }
}

/// Qt::ControlModifier.
const CONTROL: i32 = 0x0400_0000;

#[derive(Default)]
pub struct WheelInputRust;

impl ffi::WheelInput {
    fn click(&self, x: f64, y: f64, button: i32) -> bool {
        ffi::hyperbox_app_click_pointer(x, y, button)
    }

    fn mouse(&self, x: f64, y: f64, button: i32, kind: i32) -> bool {
        ffi::hyperbox_app_mouse_pointer(x, y, button, kind)
    }

    fn move_pointer(&self, x: f64, y: f64) -> bool {
        ffi::hyperbox_app_move_pointer(x, y)
    }

    fn send(
        &self,
        x: f64,
        y: f64,
        pixel_dy: i32,
        angle_dy: i32,
        phase: i32,
        touchpad: bool,
    ) -> bool {
        ffi::hyperbox_app_send_wheel(x, y, 0, pixel_dy, 0, angle_dy, phase, touchpad, 0, -1)
    }

    fn send_ctrl(
        &self,
        x: f64,
        y: f64,
        pixel_dy: i32,
        angle_dy: i32,
        phase: i32,
        touchpad: bool,
    ) -> bool {
        ffi::hyperbox_app_send_wheel(x, y, 0, pixel_dy, 0, angle_dy, phase, touchpad, CONTROL, -1)
    }

    fn send_at(
        &self,
        x: f64,
        y: f64,
        pixel_dx: i32,
        pixel_dy: i32,
        angle_dx: i32,
        angle_dy: i32,
        phase: i32,
        touchpad: bool,
        modifiers: i32,
        timestamp: f64,
    ) -> bool {
        ffi::hyperbox_app_send_wheel(
            x,
            y,
            pixel_dx,
            pixel_dy,
            angle_dx,
            angle_dy,
            phase,
            touchpad,
            modifiers,
            timestamp as i64,
        )
    }

    fn pinch(&self, x: f64, y: f64, scale: f64) -> bool {
        ffi::hyperbox_app_send_pinch(x, y, scale)
    }
}
