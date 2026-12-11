#include "diagnostics.h"

#include <atomic>
#include <mutex>

#include <QtCore/QCoreApplication>
#include <QtCore/QString>

// src/diagnostics/qt.rs. Levels: 0 debug, 1 info, 2 warning, 3 error.
extern "C" void hyperbox_qt_message(int level, const char *category, const char *text);

namespace {

std::atomic<std::uint64_t> answered { 0 };
// The GUI thread's object that takes the questions; null once it is gone (the app ends while the
// watch thread still runs).
std::mutex receiverLock;
QObject *receiver = nullptr;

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

void hyperbox_app_start_answers()
{
    auto *object = new QObject(QCoreApplication::instance());
    QObject::connect(object, &QObject::destroyed, [] {
        const std::lock_guard<std::mutex> guard(receiverLock);
        receiver = nullptr;
    });
    const std::lock_guard<std::mutex> guard(receiverLock);
    receiver = object;
}

void hyperbox_app_ask(std::uint64_t question)
{
    const std::lock_guard<std::mutex> guard(receiverLock);
    if (!receiver)
        return;
    QMetaObject::invokeMethod(
        receiver, [question] { answered.store(question, std::memory_order_relaxed); }, Qt::QueuedConnection);
}

std::uint64_t hyperbox_app_answered()
{
    return answered.load(std::memory_order_relaxed);
}
