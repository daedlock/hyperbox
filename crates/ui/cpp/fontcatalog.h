#pragma once

#include <QtCore/QObject>
#include <QtCore/QPointF>
#include <QtCore/QString>
#include <QtCore/QStringList>
#include <QtGui/QFont>
#include <QtQml/qqmlregistration.h>

// The font families a person can pick for the interface (Settings › Appearance › Text): every
// family on the computer that writes Latin text, A to Z. Symbol, emoji and icon fonts and the
// system's private families are left out. The list is read on a worker thread: refresh() starts a
// read, and `families` changes when it ends, so fonts installed while Hyperbox runs show up.
//     FontCatalog.refresh()
//     ListView { model: FontCatalog.families }
class FontCatalog : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(QStringList families READ families NOTIFY familiesChanged)
    // false until the first read ends.
    Q_PROPERTY(bool ready READ ready NOTIFY familiesChanged)
    // The desktop's own interface font (Settings › Appearance › Text › System font).
    Q_PROPERTY(QString systemFamily READ systemFamily CONSTANT)
public:
    explicit FontCatalog(QObject *parent = nullptr);

    QStringList families() const { return m_families; }
    bool ready() const { return m_ready; }
    QString systemFamily() const { return m_systemFamily; }

    Q_INVOKABLE void refresh();
    // Whether the computer has the family now (a saved choice can be uninstalled).
    Q_INVOKABLE bool installed(const QString &family) const;
    // Ascent (x) and descent (y) of `font`, without a per-Label FontMetrics QObject.
    Q_INVOKABLE QPointF verticalMetrics(const QFont &font) const;

signals:
    void familiesChanged();

private:
    QStringList m_families;
    QString m_systemFamily;
    bool m_ready = false;
    bool m_reading = false;
};
