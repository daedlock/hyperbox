#include "diagnostics.h"

#include <atomic>

#include <QtCore/QCoreApplication>
#include <QtCore/QString>
#include <QtCore/QTimer>

// src/diagnostics/qt.rs. Levels: 0 debug, 1 info, 2 warning, 3 error.
extern "C" void hyperbox_qt_message(int level, const char *category, const char *text);

namespace {

std::atomic<std::uint64_t> beats { 0 };

void forward(QtMsgType type, const QMessageLogContext &context, const QString &message)
{
    int level = 3;
    switch (type) {
    case QtDebugMsg:
        level = 0;
        break;
    case QtInfoMsg:
        level = 1;
        break;
    case QtWarningMsg:
        level = 2;
        break;
    case QtCriticalMsg:
    case QtFatalMsg:
        level = 3;
        break;
    }
    const QByteArray text = message.toUtf8();
    hyperbox_qt_message(level, context.category ? context.category : "default", text.constData());
}

} // namespace

void hyperbox_app_install_qt_log()
{
    qInstallMessageHandler(forward);
}

void hyperbox_app_start_heartbeat()
{
    auto *timer = new QTimer(QCoreApplication::instance());
    timer->setInterval(1000);
    QObject::connect(timer, &QTimer::timeout, [] { beats.fetch_add(1, std::memory_order_relaxed); });
    timer->start();
}

std::uint64_t hyperbox_app_heartbeats()
{
    return beats.load(std::memory_order_relaxed);
}
