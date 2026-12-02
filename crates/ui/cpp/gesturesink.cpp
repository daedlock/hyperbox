#include "gesturesink.h"

bool GestureSink::event(QEvent *event)
{
    if (event->type() != QEvent::NativeGesture)
        return QQuickItem::event(event);
    event->accept();
    return true;
}
