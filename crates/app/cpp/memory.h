#pragma once

extern "C" {

// Waits for real idle moments on the GUI thread when `crate::memory` has work for one (a trim of
// the heap, the caches of a hidden app), and runs it then. Call after the QGuiApplication exists,
// from the GUI thread.
void hyperbox_app_watch_idle();

// Drops Qt's caches of what does not show: the pixmap cache and each window's cached graphics
// resources (pipelines, glyph caches) and unused images. GUI thread.
void hyperbox_app_release_qt_caches();
}
