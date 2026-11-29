#include "relativetime.h"
#include <QtCore/QDateTime>

QString RelativeTime::format(qint64 seconds, qint64 nowSeconds, const QString &localeName)
{
    UErrorCode error = U_ZERO_ERROR;
    if (!formatter || cachedLocale != localeName) {
        formatter = std::make_unique<icu::RelativeDateTimeFormatter>(
            icu::Locale(localeName.toLatin1().constData()), nullptr, UDAT_STYLE_SHORT,
            UDISPCTX_CAPITALIZATION_NONE, error);
        if (U_FAILURE(error)) {
            formatter.reset();
            return {};
        }
        cachedLocale = localeName;
    }

    const auto elapsed = qAbs(seconds - nowSeconds);
    icu::UnicodeString result;
    if (elapsed < 60) {
        formatter->format(UDAT_DIRECTION_PLAIN, UDAT_ABSOLUTE_NOW, result, error);
    } else {
        auto count = elapsed / 60;
        auto unit = UDAT_REL_UNIT_MINUTE;
        if (elapsed >= 86400) {
            const auto earlier = QDateTime::fromSecsSinceEpoch(qMin(seconds, nowSeconds)).date();
            const auto later = QDateTime::fromSecsSinceEpoch(qMax(seconds, nowSeconds)).date();
            int months = (later.year() - earlier.year()) * 12 + later.month() - earlier.month();
            if (earlier.addMonths(months) > later) --months;
            if (months >= 12) {
                count = months / 12;
                unit = UDAT_REL_UNIT_YEAR;
            } else if (months >= 1) {
                count = months;
                unit = UDAT_REL_UNIT_MONTH;
            } else {
                count = qMax<qint64>(1, earlier.daysTo(later));
                unit = UDAT_REL_UNIT_DAY;
            }
        } else if (elapsed >= 3600) {
            count = elapsed / 3600;
            unit = UDAT_REL_UNIT_HOUR;
        }
        formatter->formatNumeric(seconds < nowSeconds ? -count : count, unit, result, error);
    }
    return QString::fromUtf16(result.getBuffer(), result.length());
}
