#include "lockedpdfpages.h"

#include <optional>

#include <QtCore/QHash>
#include <QtCore/QMutex>
#include <QtPdf/QPdfDocument>
#include <QtQml/QQmlEngine>
#include <QtQml/QQmlFile>
#include <QtQuick/QQuickImageProvider>

struct LockedPdf {
    QString path;
    QString password;
};

// The open PDFs with a password. The GUI thread changes it and the image reader thread reads it.
class LockedPdfRegistry {
public:
    int add(const LockedPdf &pdf)
    {
        const QMutexLocker lock(&m_mutex);
        m_pdfs.insert(++m_last, pdf);
        return m_last;
    }
    void remove(int number)
    {
        const QMutexLocker lock(&m_mutex);
        m_pdfs.remove(number);
    }
    std::optional<LockedPdf> find(int number) const
    {
        const QMutexLocker lock(&m_mutex);
        const auto found = m_pdfs.constFind(number);
        return found == m_pdfs.constEnd() ? std::nullopt : std::optional(*found);
    }

private:
    mutable QMutex m_mutex;
    QHash<int, LockedPdf> m_pdfs;
    int m_last = 0;
};

namespace {

const QString PROVIDER = QStringLiteral("locked-pdf");

class LockedPdfProvider : public QQuickImageProvider {
public:
    LockedPdfProvider()
        : QQuickImageProvider(Image, ForceAsynchronousImageLoading)
        , registry(std::make_shared<LockedPdfRegistry>())
    {
    }

    // On the image reader thread. `id` is "<number>/<page>".
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override
    {
        const std::optional<LockedPdf> pdf = registry->find(id.section(QLatin1Char('/'), 0, 0).toInt());
        if (!pdf)
            return {}; // closed since
        const int page = id.section(QLatin1Char('/'), 1).toInt();
        QPdfDocument document;
        document.setPassword(pdf->password);
        if (document.load(pdf->path) != QPdfDocument::Error::None || page < 0 || page >= document.pageCount())
            return {};
        const QSizeF points = document.pagePointSize(page);
        if (points.isEmpty())
            return {};
        QSize pixels = points.toSize();
        if (requested.width() > 0)
            pixels = QSize(requested.width(), qMax(1, qRound(requested.width() * points.height() / points.width())));
        if (size)
            *size = pixels;
        return document.render(page, pixels);
    }

    const std::shared_ptr<LockedPdfRegistry> registry;
};

} // namespace

LockedPdfPages::LockedPdfPages(QObject *parent)
    : QObject(parent)
{
}

LockedPdfPages::~LockedPdfPages()
{
    if (m_registry)
        m_registry->remove(m_number);
}

void LockedPdfPages::setSource(const QUrl &source)
{
    if (m_source == source)
        return;
    m_source = source;
    emit sourceChanged();
    update();
}

void LockedPdfPages::setPassword(const QString &password)
{
    if (m_password == password)
        return;
    m_password = password;
    emit passwordChanged();
    update();
}

void LockedPdfPages::componentComplete()
{
    m_complete = true;
    update();
}

void LockedPdfPages::update()
{
    if (!m_complete)
        return;
    if (m_registry)
        m_registry->remove(m_number);
    QString address;
    const QString path = QQmlFile::urlToLocalFileOrQrc(m_source);
    QQmlEngine *engine = qmlEngine(this);
    if (engine && !path.isEmpty()) {
        // The engine owns the provider, and lets it go after the reader thread has ended.
        auto *provider = static_cast<LockedPdfProvider *>(engine->imageProvider(PROVIDER));
        if (!provider) {
            provider = new LockedPdfProvider;
            engine->addImageProvider(PROVIDER, provider);
        }
        m_registry = provider->registry;
        m_number = m_registry->add({path, m_password});
        address = QStringLiteral("image://%1/%2/").arg(PROVIDER).arg(m_number);
    }
    if (m_address == address)
        return;
    m_address = address;
    emit addressChanged();
}
