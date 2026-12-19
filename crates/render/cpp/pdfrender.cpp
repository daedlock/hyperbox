#include "htmlcontainer.h"

#include <QtCore/QFileInfo>
#include <QtCore/QMarginsF>
#include <QtGui/QFont>
#include <QtGui/QLinearGradient>
#include <QtGui/QPageLayout>
#include <QtGui/QPageSize>
#include <QtGui/QPainter>
#include <QtGui/QPainterPath>
#include <QtGui/QPdfWriter>
#include <QtGui/QPen>

#include <litehtml.h>

#include <algorithm>
#include <cmath>
#include <memory>
#include <string>
#include <vector>

// The PDF of one or more mail pages (src/pdf.rs): each document laid out with litehtml as the
// reader lays it out, then painted onto A4 pages one after another. Runs on any thread.

extern "C" {
struct HbPdfImage {
    const char* key;
    size_t keyLen;
    const char* data;
    size_t dataLen;
};
struct HbPdfPart {
    const char* html;
    size_t htmlLen;
    bool remote;
    const HbPdfImage* images;
    size_t imageCount;
    bool keepWithNext;
};
}

namespace {

constexpr int kDpi = 96;
// A document starts on a new page when less than this share of the page is left and it does not
// fit whole.
constexpr qreal kMinRoom = 1.0 / 6.0;
// The space between two documents, in page px.
constexpr qreal kGap = 16.0;

enum Result { Ok = 0, OpenFailed = 1, WriteFailed = 2 };

QPageLayout pageLayout()
{
    return QPageLayout(QPageSize(QPageSize::A4), QPageLayout::Portrait, QMarginsF(12, 12, 12, 12),
                       QPageLayout::Millimeter);
}

struct Laid {
    // Declared first, destroyed last: the document draws through it.
    std::unique_ptr<HtmlContainer> container = std::make_unique<HtmlContainer>();
    litehtml::document::ptr doc;
    qreal width = 0;
    qreal height = 0;
    qreal scale = 1;
    bool keepWithNext = false;
};

litehtml::document::ptr parse(const char* html, size_t len, HtmlContainer& c)
{
    const std::string text(html, len);
    return litehtml::document::createFromString(
        litehtml::estring(text, litehtml::encoding::utf_8, litehtml::confidence::certain), &c);
}

void setup(HtmlContainer& c, const QFont& font, const QSizeF& page)
{
    c.defaultFont = font;
    c.defaultFontSize = font.pixelSize() > 0 ? font.pixelSize() : qRound(font.pointSizeF() * kDpi / 72);
    c.viewport = QRectF(QPointF(), page);
    c.screen = page;
}

// Lays the part out at the page's width, or at its own when it is wider: then it scales down
// to fit, never cut.
std::unique_ptr<Laid> lay(const HbPdfPart& part, const QFont& font, const QSizeF& page)
{
    auto laid = std::make_unique<Laid>();
    HtmlContainer& c = *laid->container;
    setup(c, font, page);
    c.remoteImages = part.remote;
    laid->keepWithNext = part.keepWithNext;
    for (size_t i = 0; i < part.imageCount; ++i) {
        const HbPdfImage& image = part.images[i];
        c.sources.insert(QString::fromUtf8(image.key, qsizetype(image.keyLen)),
                         QByteArray(image.data, qsizetype(image.dataLen)));
    }
    laid->doc = parse(part.html, part.htmlLen, c);
    if (!laid->doc) return nullptr;
    laid->doc->render(float(page.width()));
    laid->width = page.width();
    const qreal natural = laid->doc->width();
    if (natural > page.width() + 2.0) {
        laid->width = natural;
        c.viewport.setWidth(natural);
        laid->doc->render(float(natural));
    }
    laid->height = std::max<qreal>(1.0, laid->doc->height());
    laid->scale = page.width() / laid->width;
    litehtml::position clip(0, 0, float(std::ceil(laid->width)), float(std::ceil(laid->height)));
    laid->doc->draw(0, 0, 0, &clip);
    c.decodeDrawn(2.0 * laid->scale);
    c.shapeText();
    return laid;
}

// Where the slice that starts at `top` (document px) ends: `top + room`, moved up to the top of
// the first line or image it would cut. One taller than a page is cut.
qreal sliceEnd(const HtmlContainer& c, qreal top, qreal room)
{
    qreal end = top + room;
    for (bool moved = true; moved;) {
        moved = false;
        for (const auto& op : c.ops) {
            if (op.op != HtmlContainer::Op::Text && op.op != HtmlContainer::Op::Image) continue;
            const qreal y = op.rect.top();
            if (y > top && y < end && op.rect.bottom() > end) {
                end = y;
                moved = true;
            }
        }
    }
    return end;
}

// Draws the ops in the slice from `top` to `end` (document px): a page carries only its own text,
// for search and copy, and the clip's rounding shows nothing of the next page.
void paintOps(QPainter& painter, const HtmlContainer& c, qreal top, qreal end)
{
    int clipDepth = 0;
    for (const auto& op : c.ops) {
        const bool clip = op.op == HtmlContainer::Op::ClipPush || op.op == HtmlContainer::Op::ClipPop;
        if (!clip && (op.rect.bottom() <= top || op.rect.top() >= end)) {
            continue;
        }
        switch (op.op) {
        case HtmlContainer::Op::ClipPush:
            painter.save();
            painter.setClipRect(op.rect, Qt::IntersectClip);
            ++clipDepth;
            break;
        case HtmlContainer::Op::ClipPop:
            if (clipDepth > 0) {
                painter.restore();
                --clipDepth;
            }
            break;
        case HtmlContainer::Op::Fill: {
            if (op.rect.width() <= 0 || op.rect.height() <= 0) break;
            QPainterPath path;
            if (op.radius > 0) {
                const qreal r = std::min({ op.radius, op.rect.width() * 0.5, op.rect.height() * 0.5 });
                path.addRoundedRect(op.rect, r, r);
            } else {
                path.addRect(op.rect);
            }
            if (!op.stops.isEmpty()) {
                QLinearGradient grad(op.rect.topLeft(), op.vertical ? op.rect.bottomLeft() : op.rect.topRight());
                grad.setStops(op.stops);
                painter.fillPath(path, grad);
            } else if (op.color.alpha() > 0) {
                painter.fillPath(path, op.color);
            }
            if (op.penWidth > 0 && op.penColor.alpha() > 0) {
                QPen pen(op.penColor, op.penWidth);
                pen.setJoinStyle(Qt::MiterJoin);
                painter.strokePath(path, pen);
            }
            break;
        }
        case HtmlContainer::Op::Image: {
            const QImage img = c.images.value(op.image);
            if (!img.isNull() && op.rect.width() > 0 && op.rect.height() > 0) {
                painter.drawImage(op.rect, img);
            }
            break;
        }
        case HtmlContainer::Op::Text:
            if (op.layout && op.color.alpha() > 0) {
                painter.setPen(op.color);
                op.layout->draw(&painter, op.rect.topLeft());
            }
            break;
        }
    }
    while (clipDepth-- > 0) {
        painter.restore();
    }
}

} // namespace

// The images the page asks for, by the key `HbPdfImage` takes: its `cid:` parts, and its remote
// images when `remote`.
extern "C" void hyperbox_render_pdf_images(const char* html, size_t len, bool remote, void* ctx,
                                           void (*found)(void*, const char*, size_t))
{
    const QSizeF page = pageLayout().paintRectPixels(kDpi).size();
    HtmlContainer c;
    setup(c, QFont(), page);
    c.remoteImages = remote;
    QStringList wanted;
    c.fetchImage = [&wanted](const QUrl& url) { wanted.append(url.toString()); };
    const auto doc = parse(html, len, c);
    if (!doc) return;
    doc->render(float(page.width()));
    for (const QString& key : std::as_const(wanted)) {
        const QByteArray utf8 = key.toUtf8();
        found(ctx, utf8.constData(), size_t(utf8.size()));
    }
}

// Writes the parts to `out`, one after another. Returns a `Result`.
extern "C" int hyperbox_render_pdf(const HbPdfPart* parts, size_t count, const char* family, size_t familyLen,
                                   int pixelSize, const char* out, size_t outLen)
{
    QFont font(QString::fromUtf8(family, qsizetype(familyLen)));
    font.setPixelSize(std::max(1, pixelSize));
    const QSizeF page = pageLayout().paintRectPixels(kDpi).size();

    std::vector<std::unique_ptr<Laid>> laid;
    for (size_t i = 0; i < count; ++i) {
        if (auto one = lay(parts[i], font, page)) {
            laid.push_back(std::move(one));
        }
    }

    const QString path = QString::fromUtf8(out, qsizetype(outLen));
    QPdfWriter writer(path);
    writer.setPageLayout(pageLayout());
    writer.setResolution(kDpi);
    QPainter painter;
    if (!painter.begin(&writer)) return OpenFailed;
    painter.setRenderHints(QPainter::Antialiasing | QPainter::TextAntialiasing | QPainter::SmoothPixmapTransform);

    qreal cursor = 0;
    for (size_t i = 0; i < laid.size(); ++i) {
        const auto& part = laid[i];
        // A part kept with the next one (a message's header) needs room for the next one's start.
        const auto start = [&](const Laid& one) { return std::min(one.height * one.scale, page.height() * kMinRoom); };
        qreal room = start(*part);
        if (part->keepWithNext && i + 1 < laid.size()) {
            room = std::min(part->height * part->scale + start(*laid[i + 1]), page.height());
        }
        if (cursor > 0 && page.height() - cursor < room) {
            if (!writer.newPage()) return WriteFailed;
            cursor = 0;
        }
        qreal top = 0;
        while (top < part->height) {
            const qreal room = (page.height() - cursor) / part->scale;
            const qreal end = top + room >= part->height ? part->height : sliceEnd(*part->container, top, room);
            painter.save();
            painter.setClipRect(QRectF(0, cursor, page.width(), (end - top) * part->scale));
            painter.translate(0, cursor - top * part->scale);
            painter.scale(part->scale, part->scale);
            paintOps(painter, *part->container, top, end);
            painter.restore();
            cursor += (end - top) * part->scale;
            top = end;
            if (top < part->height) {
                if (!writer.newPage()) return WriteFailed;
                cursor = 0;
            }
        }
        cursor += kGap;
    }
    if (!painter.end()) return WriteFailed;
    return QFileInfo(path).size() > 0 ? Ok : WriteFailed;
}
