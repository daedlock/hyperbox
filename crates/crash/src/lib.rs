//! Where Hyperbox was when it crashed or hung (docs/adr/0018, 0026): the stack of a thread as
//! instruction addresses, and the modules that hold them with their build IDs, so a server that
//! has the release's symbols can name each frame. A frame in a library also gets its exported
//! name here, from the running process.
//!
//! - A panic: [`capture`] in the panic hook.
//! - A fatal signal (a segfault or an abort in Qt's C++, a failed Objective-C call): [`install`]
//!   writes the raw stack in the handler, and the next start reads it with [`read_native`]. The
//!   modules come from the snapshot that [`save_modules`] writes while the app runs.
//! - A hang: [`sample`] asks the thread that [`watch_thread`] named for its stack.
//!
//! [`crumb`] keeps the last events before a crash.

mod crumbs;
mod modules;
mod names;
mod signal;
mod stack;
mod unwind;

pub use crumbs::{Crumb, crumb, recent};
pub use modules::{ImageKind, Module, loaded, save_modules};
pub use signal::{install, on_watched_thread, sample, signal_name, watch_thread};
pub use stack::{Frame, Kind, Stack, capture, read_native};
