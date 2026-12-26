#include "wheelsource.h"

#include <QtGui/QWheelEvent>

void WheelSource::wheelEvent(QWheelEvent *event)
{
    const bool fingers = event->source() == Qt::MouseEventSynthesizedBySystem;
    // WheelHandler can skip a zero delta at either end of a swipe. The first event can
    // precede the finger source, and the first update can arrive without a begin.
    const auto phase = event->phase();
    if (phase == Qt::ScrollEnd)
        m_scrollActive = false;
    else if (!(event->modifiers() & Qt::ControlModifier)
             && (phase == Qt::ScrollBegin || (fingers && phase != Qt::NoScrollPhase)))
        m_scrollActive = true;
    if (fingers != m_fingers) {
        m_fingers = fingers;
        emit fingersChanged();
    }
    // The handler above reads `fingers` for this event; the item takes nothing itself.
    event->ignore();
}
