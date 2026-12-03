#include "wheel.h"

#include <QtCore/QElapsedTimer>
#include <QtCore/QLoggingCategory>
#include <QtGui/QGuiApplication>
#include <QtGui/QPointingDevice>
#include <QtGui/QWheelEvent>
#include <QtGui/QWindow>
#include <QtGui/qpa/qwindowsysteminterface.h>
#include <QtQml/QQmlContext>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickItem>

using namespace Qt::StringLiterals;

Q_STATIC_LOGGING_CATEGORY(lcWheel, "hyperbox.wheel")

namespace {

QString describe(QObject *object)
{
    QString text = QString::fromLatin1(object->metaObject()->className());
    if (QQmlContext *context = qmlContext(object)) {
        const QString id = context->nameForObject(object);
        if (!id.isEmpty())
            text += u" id="_s + id;
    }
    if (!object->objectName().isEmpty())
        text += u" name="_s + object->objectName();
    return text;
}

// Logs each wheel event where it goes: first the window (as the platform sent it), then every
// item Qt Quick offers it to, top first. Pointer handlers (the WheelScroller) log themselves.
class WheelLog : public QObject
{
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *receiver, QEvent *event) override
    {
        if (event->type() != QEvent::Wheel)
            return false;
        const auto *wheel = static_cast<QWheelEvent *>(event);
        if (receiver->isWindowType()) {
            qCDebug(lcWheel).noquote().nospace()
                    << "wheel " << wheel->phase() << " pixel=" << wheel->pixelDelta()
                    << " angle=" << wheel->angleDelta() << " inverted=" << wheel->isInverted()
                    << " source=" << wheel->source() << " device=" << wheel->device()->type()
                    << " at " << wheel->position() << " dpr="
                    << static_cast<QWindow *>(receiver)->devicePixelRatio();
        } else if (qobject_cast<QQuickItem *>(receiver)) {
            qCDebug(lcWheel).noquote() << "  offered to" << describe(receiver);
        }
        return false;
    }
};

QWindow *visibleWindow()
{
    for (QWindow *window : QGuiApplication::topLevelWindows()) {
        if (window->isVisible())
            return window;
    }
    return nullptr;
}

} // namespace

void hyperbox_app_install_wheel_debug()
{
    if (!qEnvironmentVariableIsSet("HYPERBOX_DEBUG_WHEEL"))
        return;
    QLoggingCategory::setFilterRules(u"hyperbox.wheel.debug=true"_s);
    qApp->installEventFilter(new WheelLog(qApp));
}

bool hyperbox_app_send_wheel(double x, double y, std::int32_t pixel_dx, std::int32_t pixel_dy,
                            std::int32_t angle_dx, std::int32_t angle_dy, std::int32_t phase,
                            bool touchpad, std::int32_t modifiers, std::int64_t timestamp)
{
    QWindow *window = visibleWindow();
    if (!window)
        return false;
    static QElapsedTimer clock;
    if (!clock.isValid())
        clock.start();
    const QPointF local(x, y);
    QWindowSystemInterface::handleWheelEvent(
            window, ulong(timestamp < 0 ? clock.elapsed() : timestamp),
            QPointingDevice::primaryPointingDevice(), local, window->mapToGlobal(local),
            QPoint(pixel_dx, pixel_dy), QPoint(angle_dx, angle_dy),
            Qt::KeyboardModifiers::fromInt(modifiers),
            static_cast<Qt::ScrollPhase>(phase),
            touchpad && phase != Qt::ScrollBegin ? Qt::MouseEventSynthesizedBySystem
                                                 : Qt::MouseEventNotSynthesized);
    // Delivered now, as the event loop would deliver the Wayland plugin's event.
    return QWindowSystemInterface::flushWindowSystemEvents();
}

bool hyperbox_app_send_pinch(double x, double y, double scale)
{
    QWindow *window = visibleWindow();
    if (!window)
        return false;
    static QElapsedTimer clock;
    if (!clock.isValid())
        clock.start();
    const QPointF local(x, y);
    const QPointF global = window->mapToGlobal(local);
    const QPointingDevice *device = QPointingDevice::primaryPointingDevice();
    const auto send = [&](Qt::NativeGestureType type, qreal value) {
        QWindowSystemInterface::handleGestureEventWithRealValue(window, ulong(clock.elapsed()), device,
                                                                type, value, local, global, 2);
    };
    send(Qt::BeginNativeGesture, 0);
    send(Qt::ZoomNativeGesture, scale - 1);
    send(Qt::EndNativeGesture, 0);
    return QWindowSystemInterface::flushWindowSystemEvents();
}

bool hyperbox_app_move_pointer(double x, double y)
{
    QWindow *window = visibleWindow();
    if (!window)
        return false;
    const QPointF local(x, y);
    return QWindowSystemInterface::handleMouseEvent<QWindowSystemInterface::SynchronousDelivery>(
            window, local, window->mapToGlobal(local), Qt::NoButton, Qt::NoButton, QEvent::MouseMove);
}

bool hyperbox_app_click_pointer(double x, double y, std::int32_t button)
{
    QWindow *window = visibleWindow();
    if (!window)
        return false;
    const QPointF local(x, y);
    const QPointF global = window->mapToGlobal(local);
    const auto which = static_cast<Qt::MouseButton>(button);
    QWindowSystemInterface::handleMouseEvent<QWindowSystemInterface::SynchronousDelivery>(
            window, local, global, which, which, QEvent::MouseButtonPress);
    return QWindowSystemInterface::handleMouseEvent<QWindowSystemInterface::SynchronousDelivery>(
            window, local, global, Qt::NoButton, which, QEvent::MouseButtonRelease);
}

bool hyperbox_app_mouse_pointer(double x, double y, std::int32_t button, std::int32_t kind)
{
    QWindow *window = visibleWindow();
    if (!window)
        return false;
    const QPointF local(x, y);
    const auto which = static_cast<Qt::MouseButton>(button);
    const QEvent::Type type = kind == 0 ? QEvent::MouseButtonPress
                              : kind == 1 ? QEvent::MouseMove
                                          : QEvent::MouseButtonRelease;
    const Qt::MouseButtons held = kind == 2 ? Qt::NoButton : Qt::MouseButtons(which);
    return QWindowSystemInterface::handleMouseEvent<QWindowSystemInterface::SynchronousDelivery>(
            window, local, window->mapToGlobal(local), held, kind == 1 ? Qt::NoButton : which, type);
}
