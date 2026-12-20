#pragma once
#include <cstdint>
#include "rust/cxx.h"
class QString;
// The menu bar item (macOS): the brand's depth glyph as a template image, and a menu with the
// inbox state, Open, New Message and Quit. `name` is the item's saved name in macOS. `action` gets
// each choice by its number (menubar.rs), the person's removal of the item, and Quit for every
// quit from the system (the Dock menu's Quit, a `quit` from AppleScript, a logout). Call on the
// GUI thread.
void hyperbox_app_menubar_start(const QString &name, const QString &title, const QString &openTitle,
                                const QString &composeTitle, const QString &quitTitle,
                                rust::Fn<void(std::uint8_t)> action);
// The glyph (paper in the box while mail waits), the state line of the menu and the item's
// accessibility description. The images are the 1x and 2x PNGs of that glyph.
void hyperbox_app_menubar_show(rust::Slice<const std::uint8_t> image, rust::Slice<const std::uint8_t> image2x,
                               const QString &state, const QString &description);
// Shows or hides the item: the person's choice in Settings (Apple's guidelines: people, not the
// app, decide whether a menu bar extra shows).
void hyperbox_app_menubar_set_visible(bool visible);
// Whether the item is made and shows (not hidden by Hyperbox, nor dragged out by the person).
bool hyperbox_app_menubar_shown();
// Ends the app at the end of the quit flow: Qt's Quit event closes the windows and ends the event
// loop, and main() does its last steps. Never through [NSApp terminate:], which comes back as a
// new request.
void hyperbox_app_quit();
// The person kept working at the quit flow's question: a quit Apple event that waits for the
// flow (the Dock menu's Quit, AppleScript, a logout) gets its answer, no.
void hyperbox_app_cancel_quit();
// The event loop ended and the app's last steps ran: a waiting quit Apple event gets its answer,
// yes, before the process ends.
void hyperbox_app_answer_quit();
