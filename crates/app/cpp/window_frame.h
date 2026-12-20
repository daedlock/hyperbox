#pragma once

class QQmlApplicationEngine;

// Windows, while the main window's content runs under the title bar (Qt::ExpandedClientAreaHint):
// the app draws the window buttons itself (WindowButtons.qml). This keeps the system's part of
// the frame: the resize edges, and the maximize button as Windows knows it (its Snap Layouts
// flyout on hover), whose hover the QML button still shows. Qt's own title bar
// (a layered child window with its buttons) stays hidden.
void hyperbox_app_window_frame_follow(QQmlApplicationEngine &engine);
// The main window's flags changed: hides Qt's title bar again, which Qt shows with the flag.
void hyperbox_app_window_frame_apply();
// Where the QML maximize button is, in the window's logical pixels; an empty rect while none
// shows.
void hyperbox_app_window_frame_maximize_button(double x, double y, double width, double height);
// The window's system menu (Restore, Move, Size, Minimize, Maximize, Close) at a point in the
// window's logical pixels: a right click on the top edge, as on a Windows title bar.
void hyperbox_app_window_frame_system_menu(double x, double y);
