#pragma once

#include <QtQml/QJSValue>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

// The `Gestures` attached properties of an item: what the item does with two-finger swipes, wheel
// notches and pinches over it. One filter per window sees these events before Qt Quick delivers
// them (Chromium's view takes wheel events before any QML handler), and gives each gesture to the
// innermost item under the pointer that takes it, but always lets content scroll first: a Flickable
// that can still move that way, or an item whose `contentScrolls` says so, keeps the gesture.
//
// - Swipe: a touchpad scroll on an axis in `swipe`. The axis is chosen after Theme.gesture.axisLock
//   of movement; events before that go on to the content, so a scroll is never delayed. Offsets
//   are content pixels (the finger travel times WheelScroller's touchpad factor), positive where a
//   scroll moves the content (right, down); the velocity at the end is in px/s.
// - Wheel step: a mouse notch sideways (a tilt wheel, or Shift+wheel) over an item with a
//   horizontal `swipe`, in whole notches.
// - Zoom: a pinch, or Ctrl+wheel in whole notches, over an item with `zoom`. The velocity at the
//   end is in natural-log scale per second.
//     Item {
//         Gestures.swipe: Qt.Horizontal
//         Gestures.canSwipe: (dx, dy) => dx > 0 ? history.canBack : history.canForward
//         Gestures.onSwipeMoved: (dx, dy) => page.offset = dx
//         Gestures.onSwipeEnded: (vx, vy) => page.settle(vx)
//     }
class GesturesAttached : public QObject {
    Q_OBJECT
    QML_ANONYMOUS
    Q_PROPERTY(bool enabled READ isEnabled WRITE setEnabled NOTIFY enabledChanged)
    Q_PROPERTY(Qt::Orientations swipe READ swipe WRITE setSwipe NOTIFY swipeChanged)
    Q_PROPERTY(bool zoom READ zoom WRITE setZoom NOTIFY zoomChanged)
    // function(dx, dy) -> bool: whether a swipe that way can start now. Unset: always.
    Q_PROPERTY(QJSValue canSwipe READ canSwipe WRITE setCanSwipe NOTIFY canSwipeChanged)
    // function(dx, dy) -> bool: whether content inside this item scrolls that way first (content
    // that is not a Flickable, such as a web view). Unset: never.
    Q_PROPERTY(QJSValue contentScrolls READ contentScrolls WRITE setContentScrolls NOTIFY
                       contentScrollsChanged)
    // The hit test looks through this item to the items under it: an input-only overlay (side
    // buttons over the whole surface) that must not hide the content from the gestures.
    Q_PROPERTY(bool transparent READ isTransparent WRITE setTransparent NOTIFY transparentChanged)

public:
    explicit GesturesAttached(QObject *parent);

    QQuickItem *item() const { return m_item; }
    bool isEnabled() const { return m_enabled; }
    void setEnabled(bool enabled);
    Qt::Orientations swipe() const { return m_swipe; }
    void setSwipe(Qt::Orientations swipe);
    bool zoom() const { return m_zoom; }
    void setZoom(bool zoom);
    QJSValue canSwipe() const { return m_canSwipe; }
    void setCanSwipe(const QJSValue &function);
    QJSValue contentScrolls() const { return m_contentScrolls; }
    void setContentScrolls(const QJSValue &function);
    bool isTransparent() const { return m_transparent; }
    void setTransparent(bool transparent);

    bool allowsSwipe(Qt::Orientation axis, QPointF delta);
    bool scrollsFirst(QPointF delta);

Q_SIGNALS:
    void enabledChanged();
    void swipeChanged();
    void zoomChanged();
    void canSwipeChanged();
    void contentScrollsChanged();
    void transparentChanged();

    void swipeBegan(qreal dx, qreal dy);
    void swipeMoved(qreal dx, qreal dy);
    void swipeEnded(qreal vx, qreal vy);
    void wheelStepped(int steps);
    void zoomBegan(QPointF center);
    void zoomMoved(qreal scale, QPointF center);
    void zoomEnded(qreal velocity);
    void zoomStepped(int steps, QPointF center);

private:
    QQuickItem *m_item;
    bool m_enabled = true;
    Qt::Orientations m_swipe;
    bool m_zoom = false;
    QJSValue m_canSwipe;
    QJSValue m_contentScrolls;
    bool m_transparent = false;
};

class Gestures : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Gestures is an attached property")
    QML_ATTACHED(GesturesAttached)

public:
    static GesturesAttached *qmlAttachedProperties(QObject *object);
};
