#include "memory.h"

#include <QtCore/QAbstractEventDispatcher>
#include <QtCore/QCoreApplication>
#include <QtCore/QElapsedTimer>
#include <QtCore/QTimer>
#include <QtGui/QGuiApplication>
#include <QtGui/QPixmapCache>
#include <QtGui/QWindow>
#include <QtQuick/QQuickWindow>

#include <ctime>

// src/memory.rs.
extern "C" bool hyperbox_memory_due();
extern "C" void hyperbox_memory_idle(bool hidden);
extern "C" void hyperbox_memory_burst();

namespace {

// A real idle moment: the GUI thread used at most `IDLE_CPU_PERCENT` of a core over `IDLE_MS`.
// A list that scrolls, a page that lays out or a sync that fills the list uses far more. The
// count of wakes cannot tell: the sync spinner (a render thread animator) wakes the GUI thread on
// each frame too, 60 times a second at 60 Hz, for 0.3% of a core (2026-12-09). A trim takes up to
// 6 ms, more than a frame at 240 Hz (4.17 ms), and the heap it gave back comes back page by page
// in the next scroll: a quiet second between two scrolls of the same mail is no idle moment, so
// the quiet time is 5 s, a pause in the reading (owner, 2026-12-09: the first release with a 1 s
// gate felt less snappy in the list).
constexpr int IDLE_MS = 5000;
constexpr int IDLE_CPU_PERCENT = 5;

// The GUI thread's CPU time, in ns.
qint64 threadCpuNs()
{
    timespec now {};
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &now);
    return qint64(now.tv_sec) * 1000000000 + now.tv_nsec;
}

// No window shows: all are hidden, minimized or not exposed (covered, another workspace where
// the system says so).
bool hidden()
{
    const auto windows = QGuiApplication::topLevelWindows();
    for (const QWindow* window : windows) {
        if (window->isVisible() && window->isExposed() && window->visibility() != QWindow::Minimized) return false;
    }
    return true;
}

struct IdleWatch {
    QTimer timer;
    QElapsedTimer wall;
    qint64 cpuAtStart = 0;
};

} // namespace

void hyperbox_app_watch_idle()
{
    static IdleWatch watch;
    watch.timer.setSingleShot(true);
    watch.timer.setInterval(IDLE_MS);
    QAbstractEventDispatcher* dispatcher = QCoreApplication::eventDispatcher();
    // Each time the GUI thread goes to sleep with work on the Rust side: the wait for a quiet
    // second starts.
    QObject::connect(dispatcher, &QAbstractEventDispatcher::aboutToBlock, &watch.timer, [] {
        if (!watch.timer.isActive() && hyperbox_memory_due()) {
            watch.cpuAtStart = threadCpuNs();
            watch.wall.start();
            watch.timer.start();
        }
    }, Qt::DirectConnection);
    QObject::connect(&watch.timer, &QTimer::timeout, [] {
        const qint64 cpu = threadCpuNs() - watch.cpuAtStart;
        if (cpu * 100 <= watch.wall.nsecsElapsed() * IDLE_CPU_PERCENT) hyperbox_memory_idle(hidden());
    });
    // The app went to the background (another app has the focus, the window hid): a burst ends.
    QObject::connect(qGuiApp, &QGuiApplication::applicationStateChanged, [](Qt::ApplicationState state) {
        if (state != Qt::ApplicationActive) hyperbox_memory_burst();
    });
}

void hyperbox_app_release_qt_caches()
{
    QPixmapCache::clear();
    const auto windows = QGuiApplication::topLevelWindows();
    for (QWindow* window : windows) {
        if (auto* quick = qobject_cast<QQuickWindow*>(window)) quick->releaseResources();
    }
}
