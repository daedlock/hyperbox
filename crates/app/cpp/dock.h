#pragma once
class QString;
// The Dock badge (macOS): the text on the app icon; an empty label removes it.
void hyperbox_app_set_dock_badge(const QString &label);
// With `windowsOnly`, Hyperbox is in the Dock only while one of its windows is open (the
// activation policy turns Accessory when the last one closes); it stays while the menu bar item
// does not show, so it always has a way back. Call on the GUI thread.
void hyperbox_app_dock_follow_windows(bool windowsOnly);
// The menu bar item showed or hid: Hyperbox comes back to the Dock when it has no other place.
void hyperbox_app_dock_update();
// Registers this process with AppKit as an application with no Dock icon, before Qt exists: macOS asks
// for notification permission, and shows notifications, only for a registered application.
void hyperbox_app_register_with_appkit();
