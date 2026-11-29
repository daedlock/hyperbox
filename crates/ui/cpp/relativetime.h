#pragma once

#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtQml/qqmlregistration.h>
#include <unicode/reldatefmt.h>
#include <memory>

// ICU supplies locale-specific word order, number formatting and plural forms.
class RelativeTime : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
public:
    Q_INVOKABLE QString format(qint64 seconds, qint64 nowSeconds, const QString &localeName);

private:
    QString cachedLocale;
    std::unique_ptr<icu::RelativeDateTimeFormatter> formatter;
};
