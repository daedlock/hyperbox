#include <QtWebEngineQuick/qtwebenginequickglobal.h>

// Initializes Qt WebEngine's global state before QGuiApplication exists. The Proton
// human-verification dialog is the only view that imports QtWebEngine.
extern "C" void hyperbox_webengine_initialize()
{
    QtWebEngineQuick::initialize();
}
