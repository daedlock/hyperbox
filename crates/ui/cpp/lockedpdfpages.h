#pragma once

#include <memory>

#include <QtCore/QObject>
#include <QtCore/QUrl>
#include <QtQml/QQmlParserStatus>
#include <QtQml/qqmlregistration.h>

class LockedPdfRegistry;

// The pages of a PDF with a password, for a plain Image. Qt's image plugin takes no password, and
// PdfPageImage gives the file and the document of its PdfDocument to the image reader thread, which
// goes on reading them after they are gone. Here each page opens a document of its own:
//     LockedPdfPages { id: locked; source: pdf.source; password: field.text }
//     Image { source: locked.address + pageIndex; asynchronous: true; sourceSize.width: 800 }
// `address` has a number for the file, never the file's name or its password: Qt writes an
// image's address to the log when it cannot load. It is "" without a source.
class LockedPdfPages : public QObject, public QQmlParserStatus {
    Q_OBJECT
    Q_INTERFACES(QQmlParserStatus)
    QML_ELEMENT
    Q_PROPERTY(QUrl source MEMBER m_source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(QString password MEMBER m_password WRITE setPassword NOTIFY passwordChanged)
    Q_PROPERTY(QString address READ address NOTIFY addressChanged)

public:
    explicit LockedPdfPages(QObject *parent = nullptr);
    ~LockedPdfPages() override;

    void setSource(const QUrl &source);
    void setPassword(const QString &password);
    QString address() const { return m_address; }

    void classBegin() override {}
    void componentComplete() override;

signals:
    void sourceChanged();
    void passwordChanged();
    void addressChanged();

private:
    void update();

    QUrl m_source;
    QString m_password;
    QString m_address;
    std::shared_ptr<LockedPdfRegistry> m_registry;
    int m_number = 0;
    bool m_complete = false;
};
