//! `Clock`: a QML singleton with a monotonic microsecond clock. QML has only `Date.now()` (wall
//! time, whole milliseconds), which cannot measure frames of 4 ms. Used by `hyperbox-bench`.

#[cxx_qt::bridge]
pub mod qobject {
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Clock = super::ClockRust;

        /// Microseconds since the clock was made. Monotonic: never goes back.
        #[qinvokable]
        #[cxx_name = "micros"]
        fn micros(self: &Clock) -> f64;
    }
}

use std::time::Instant;

use cxx_qt::CxxQtType;

pub struct ClockRust {
    start: Instant,
}

impl Default for ClockRust {
    fn default() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl qobject::Clock {
    fn micros(&self) -> f64 {
        self.rust().start.elapsed().as_secs_f64() * 1e6
    }
}
