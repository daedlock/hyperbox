#include "fontcatalog.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QPointer>
#include <QtCore/QThreadPool>
#include <QtGui/QFontDatabase>
#include <QtGui/QFontMetricsF>
#include <algorithm>

namespace {

// QFontDatabase is thread-safe: the read runs off the GUI thread, where fontconfig can take a
// while on a computer with many fonts.
QStringList readFamilies()
{
    QStringList out;
    const QStringList all = QFontDatabase::families();
    for (const QString &family : all) {
        if (family.startsWith(QLatin1Char('.')) || QFontDatabase::isPrivateFamily(family)
            || family.contains(QLatin1String("emoji"), Qt::CaseInsensitive)) {
            continue;
        }
        const auto systems = QFontDatabase::writingSystems(family);
        if (systems.contains(QFontDatabase::Latin) && !systems.contains(QFontDatabase::Symbol)) {
            // Qt names a family that two foundries ship "C059 [urw]" and "C059 [UKWN]"; the plain
            // name picks one of them, so the list shows it once.
            const qsizetype foundry = family.indexOf(QLatin1String(" ["));
            out.append(foundry < 0 ? family : family.left(foundry));
        }
    }
    std::sort(out.begin(), out.end(), [](const QString &a, const QString &b) {
        return QString::localeAwareCompare(a, b) < 0;
    });
    out.removeDuplicates();
    return out;
}

} // namespace

FontCatalog::FontCatalog(QObject *parent)
    : QObject(parent)
    , m_systemFamily(QFontDatabase::systemFont(QFontDatabase::GeneralFont).family())
{
}

void FontCatalog::refresh()
{
    if (m_reading) {
        return;
    }
    m_reading = true;
    QPointer<FontCatalog> self(this);
    QThreadPool::globalInstance()->start([self] {
        QStringList families = readFamilies();
        QMetaObject::invokeMethod(
            QCoreApplication::instance(),
            [self, families = std::move(families)] {
                if (!self) {
                    return;
                }
                self->m_reading = false;
                if (self->m_ready && self->m_families == families) {
                    return;
                }
                self->m_families = families;
                self->m_ready = true;
                emit self->familiesChanged();
            },
            Qt::QueuedConnection);
    });
}

bool FontCatalog::installed(const QString &family) const
{
    return QFontDatabase::hasFamily(family);
}

QPointF FontCatalog::verticalMetrics(const QFont &font) const
{
    const QFontMetricsF metrics(font);
    return QPointF(metrics.ascent(), metrics.descent());
}
