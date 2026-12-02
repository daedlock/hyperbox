#pragma once

#include <cstdint>

extern "C" {

// Sends every Qt message (Qt, QML, Qt WebEngine and Chromium) to the app's log through
// `hyperbox_qt_message` (src/diagnostics/qt.rs), so the log file has them.
void hyperbox_app_install_qt_log();

// Counts a beat each second on the GUI thread. Call after the QGuiApplication exists.
void hyperbox_app_start_heartbeat();

// The beats so far; from any thread. A count that stops moving is a GUI thread that does not
// answer.
std::uint64_t hyperbox_app_heartbeats();
}
