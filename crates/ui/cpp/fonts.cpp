#include "fonts.h"

#include <QtCore/QDirIterator>
#include <QtGui/QFontDatabase>

void hyperbox_register_fonts()
{
    QDirIterator it(QStringLiteral(":/"), { QStringLiteral("*.ttf") }, QDir::Files,
                    QDirIterator::Subdirectories);
    while (it.hasNext()) {
        QFontDatabase::addApplicationFont(it.next());
    }
}
