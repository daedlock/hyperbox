#include "attachment_cache.h"

#include <atomic>
#include <chrono>

#include <QtCore/QBuffer>
#include <QtCore/QCoreApplication>
#include <QtCore/QEvent>
#include <QtCore/QObject>
#include <QtGui/QImage>
#include <QtGui/QImageReader>
#include <QtGui/QPainter>
#include <QtPdf/QPdfDocument>

namespace {

// The same limit as the previewer (S8): no image over 100 megapixels is decoded.
constexpr qint64 MAX_PIXELS = 100'000'000;

rust::Vec<std::uint8_t> png(const QImage &image)
{
    rust::Vec<std::uint8_t> out;
    if (image.isNull())
        return out;
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    if (!image.save(&buffer, "PNG"))
        return out;
    out.reserve(bytes.size());
    for (char c : bytes)
        out.push_back(static_cast<std::uint8_t>(c));
    return out;
}

QImage image_thumbnail(const QString &path)
{
    QImageReader reader(path);
    reader.setAutoTransform(true);
    const QSize size = reader.size();
    if (!size.isValid() || qint64(size.width()) * size.height() > MAX_PIXELS)
        return {};
    // Decode at the size the tile needs (2× its 168 × 140 px at most), never larger.
    reader.setScaledSize(size.scaled(QSize(400, 280), Qt::KeepAspectRatioByExpanding)
                             .boundedTo(size));
    return reader.read();
}

QImage pdf_thumbnail(const QString &path)
{
    QPdfDocument document;
    if (document.load(path) != QPdfDocument::Error::None || document.pageCount() < 1)
        return {};
    const QSizeF page = document.pagePointSize(0);
    if (page.width() <= 0 || page.height() <= 0)
        return {};
    // The tile shows it only when the file is not here; 640 px keeps a tile at the card's width
    // (a narrow window) sharp at 1× and close at 2×.
    const QSize size(640, qRound(640 * page.height() / page.width()));
    QImage rendered = document.render(0, size);
    // Qt PDF renders the page clear; the thumbnail is the page on its paper.
    QImage paper(rendered.size(), QImage::Format_RGB32);
    paper.fill(Qt::white);
    QPainter painter(&paper);
    painter.drawImage(0, 0, rendered);
    painter.end();
    return paper;
}

std::atomic<std::int64_t> last_input_ms{-1};

std::int64_t now_ms()
{
    using namespace std::chrono;
    return duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count();
}

class InputWatch : public QObject
{
public:
    using QObject::QObject;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::KeyPress:
        case QEvent::MouseButtonPress:
        case QEvent::Wheel:
        case QEvent::TouchBegin:
            last_input_ms.store(now_ms(), std::memory_order_relaxed);
            break;
        default:
            break;
        }
        return QObject::eventFilter(watched, event);
    }
};

} // namespace

rust::Vec<std::uint8_t> hyperbox_app_thumbnail(const QString &path, bool pdf)
{
    return png(pdf ? pdf_thumbnail(path) : image_thumbnail(path));
}

void hyperbox_app_watch_input()
{
    auto *app = QCoreApplication::instance();
    if (!app)
        return;
    // The start counts as input: the background waits 5 s after it too.
    last_input_ms.store(now_ms(), std::memory_order_relaxed);
    app->installEventFilter(new InputWatch(app));
}

std::uint64_t hyperbox_app_quiet_ms()
{
    const std::int64_t last = last_input_ms.load(std::memory_order_relaxed);
    // No watch (tools and tests): never quiet, so nothing downloads ahead.
    if (last < 0)
        return 0;
    return std::uint64_t(std::max<std::int64_t>(0, now_ms() - last));
}
