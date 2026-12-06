#include "quit.h"

#include <QtCore/QCoreApplication>

// Queued, as Qt.quit() is (QQmlApplicationEngine connects it so): the quit runs on the next turn
// of the event loop, after the handler that asked for it returns, so no window closes and no
// aboutToQuit fires under that handler (QCoreApplication::exit emits it at once since Qt 6.7).
void hyperbox_app_qt_quit()
{
    QMetaObject::invokeMethod(QCoreApplication::instance(), &QCoreApplication::quit, Qt::QueuedConnection);
}
