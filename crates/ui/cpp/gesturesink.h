#pragma once

#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

// Takes every touchpad gesture (a pinch) on it, so none reaches the items below. Qt Quick offers a
// gesture to each item under the pointer until one accepts it; a PinchHandler acts on it but does
// not accept it, and a modal Popup does not stop it. Its own pointer handlers see the gesture first.
//     GestureSink { anchors.fill: parent; PinchHandler { target: null } }
class GestureSink : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT

public:
    using QQuickItem::QQuickItem;

protected:
    bool event(QEvent *event) override;
};
