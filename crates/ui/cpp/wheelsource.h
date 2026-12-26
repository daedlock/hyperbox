#pragma once

#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

// Tells a WheelHandler on the item above it where the wheel event it handles comes from: fingers
// (a touchpad, a Magic Mouse: Qt's source SynthesizedBySystem) or a wheel. QML's WheelEvent has
// deltas and a phase but no source, and neither tells the two apart: macOS gives a mouse wheel a
// pixel delta too (an estimate of the line width), and the Wayland plugin stamps a scroll phase on
// mouse notches after a lost scroll end. Qt Quick offers a wheel event to the items under the
// pointer from the top down, and to an item's children before the item's own handlers, so a child
// that fills its parent reads the source first and lets the event go on.
//     Item { WheelSource { id: source; anchors.fill: parent } WheelHandler { onWheel: … source.fingers … } }
class WheelSource : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    // The wheel event in delivery comes from fingers, not a wheel.
    Q_PROPERTY(bool fingers READ fingers NOTIFY fingersChanged)

public:
    using QQuickItem::QQuickItem;

    bool fingers() const { return m_fingers; }
    Q_INVOKABLE bool scrollActive() const { return m_scrollActive; }

signals:
    void fingersChanged();

protected:
    void wheelEvent(QWheelEvent *event) override;

private:
    bool m_fingers = false;
    bool m_scrollActive = false;
};
