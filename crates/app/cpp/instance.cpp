#include "instance.h"
#include <QtCore/QPointer>
#include <QtCore/QSocketNotifier>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#include <QtQml/QQmlApplicationEngine>
#if QT_CONFIG(xcb)
#include <QtGui/private/qtx11extras_p.h>
#endif
#ifdef HYPERBOX_QT_WAYLAND
#include <QtWaylandClient/private/qwaylandwindow_p.h>
#endif
#include <sys/socket.h>

// Both entry points run on the GUI thread. QPointer clears when the engine releases its window.
static QPointer<QWindow> mailWindow;

void hyperbox_app_activate_window(const QString &token)
{
    if (!mailWindow)
        return;
    auto *window = mailWindow.data();
    // A window that started hidden (--background) restores its saved size first (Main.qml).
    QMetaObject::invokeMethod(window, "openWindow");
    window->setWindowStates(window->windowStates() & ~Qt::WindowMinimized);
    window->setVisible(true);
#ifdef HYPERBOX_QT_WAYLAND
    if (auto *wayland = dynamic_cast<QtWaylandClient::QWaylandWindow *>(window->handle())) {
        if (!token.isEmpty())
            wayland->setXdgActivationToken(token);
    }
#endif
#if QT_CONFIG(xcb)
    if (QX11Info::isPlatformX11()) {
        // The previous click in this process may predate a focus change in another app.
        // Use the server time of this launch for the window manager's activation request.
        QX11Info::setAppTime(QX11Info::getTimestamp());
        window->raise();
    }
#endif
    window->requestActivate();
}

void hyperbox_app_watch_launcher(QQmlApplicationEngine &engine, int socket)
{
    auto *window = qobject_cast<QWindow *>(engine.rootObjects().value(0));
    if (!window)
        return;
    mailWindow = window;
    auto *notifier = new QSocketNotifier(socket, QSocketNotifier::Read, window);
    QObject::connect(notifier, &QSocketNotifier::activated, window, [socket] {
        // "compose\n" (the desktop entry's Compose action), then the activation token.
        char buffer[4096 + 16];
        const auto size = recv(socket, buffer, sizeof(buffer), MSG_DONTWAIT);
        if (size < 0)
            return;
        auto payload = QByteArray(buffer, size);
        const auto compose = payload.startsWith("compose\n");
        if (compose)
            payload.remove(0, 8);
        hyperbox_app_launch(QString::fromUtf8(payload), compose);
    });
}

// From any thread (D-Bus activation, docs/adr/0009): shows the window on the GUI thread and,
// for the Compose action, starts a new message (Main.qml).
void hyperbox_app_launch(const QString &token, bool compose)
{
    QMetaObject::invokeMethod(qApp, [token, compose] {
        hyperbox_app_activate_window(token);
        if (compose && mailWindow)
            QMetaObject::invokeMethod(mailWindow.data(), "composeFromLaunch");
    }, Qt::QueuedConnection);
}
