#include "wheelsource.h"

#include <QtGui/QWheelEvent>

void WheelSource::wheelEvent(QWheelEvent *event)
{
    const bool fingers = event->source() == Qt::MouseEventSynthesizedBySystem;
    if (fingers != m_fingers) {
        m_fingers = fingers;
        emit fingersChanged();
    }
    // The handler above reads `fingers` for this event; the item takes nothing itself.
    event->ignore();
}
