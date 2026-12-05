#pragma once
class QString;
// The Dock badge (macOS): the text on the app icon; an empty label removes it.
void hyperbox_app_set_dock_badge(const QString &label);
// Registers this process with AppKit as an application with no Dock icon, before Qt exists: macOS asks
// for notification permission, and shows notifications, only for a registered application.
void hyperbox_app_register_with_appkit();
