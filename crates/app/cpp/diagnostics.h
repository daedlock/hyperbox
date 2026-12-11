#pragma once

#include <cstdint>

extern "C" {

// Sends every Qt message (Qt, QML, Qt WebEngine and Chromium) to the app's log through
// `hyperbox_qt_message` (src/diagnostics/qt.rs), so the log file has them.
void hyperbox_app_install_qt_log();

// Makes the GUI thread's object that answers `hyperbox_app_ask`. Call after the QGuiApplication
// exists, from the GUI thread.
void hyperbox_app_start_answers();

// Asks the GUI thread, from any thread, to answer `question`: a call posted to its event loop.
// A posted call wakes the loop at once; a timer does not (macOS App Nap holds a hidden app's
// timers back for many seconds, and a timer beat then looked like a hang).
void hyperbox_app_ask(std::uint64_t question);

// The last question the GUI thread answered; from any thread.
std::uint64_t hyperbox_app_answered();
}
