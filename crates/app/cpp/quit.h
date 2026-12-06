#pragma once
// Qt's own quit (what Qt.quit() does): the Quit event closes the windows and ends the event loop,
// and main() does its last steps. The end of the quit flow on a system that has no quit of its
// own (`Platform::quit`).
void hyperbox_app_qt_quit();
