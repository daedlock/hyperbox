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
#include <cstring>
#include <string>

namespace {

void writeError(char* buf, size_t cap, const char* msg)
{
    if (!buf || cap == 0) return;
    const size_t n = std::min(cap - 1, std::strlen(msg));
    std::memcpy(buf, msg, n);
    buf[n] = '\0';
}

void paintOps(QPainter& painter, const HtmlContainer& c)
{
    int clipDepth = 0;
    for (const auto& op : c.ops) {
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
                QLinearGradient grad(
                    op.rect.topLeft(),
                    op.vertical ? op.rect.bottomLeft() : op.rect.topRight());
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
        case HtmlContainer::Op::Text: {
            if (op.layout && op.color.alpha() > 0) {
                painter.setPen(op.color);
                op.layout->draw(&painter, op.rect.topLeft());
            }
            break;
        }
        }
    }
    while (clipDepth > 0) {
        painter.restore();
        --clipDepth;
    }
}

} // namespace

extern "C" bool hyperbox_render_html_to_pdf(
    const char* html_utf8,
    size_t html_len,
    const char* out_utf8,
    size_t out_len,
    char* err_buf,
    size_t err_cap)
{
    const QString outputPath = QString::fromUtf8(out_utf8, static_cast<qsizetype>(out_len));
    if (outputPath.trimmed().isEmpty()) {
        writeError(err_buf, err_cap, "No output file path provided.");
        return false;
    }

    constexpr int kDpi = 96;
    QPdfWriter writer(outputPath);
    writer.setPageSize(QPageSize(QPageSize::A4));
    writer.setPageOrientation(QPageLayout::Portrait);
    writer.setPageMargins(QMarginsF(12, 12, 12, 12), QPageLayout::Millimeter);
    writer.setResolution(kDpi);

    const QRectF paintRect = writer.pageLayout().paintRectPixels(kDpi);
    const qreal pageW = std::max<qreal>(300.0, paintRect.width());
    const qreal pageH = std::max<qreal>(400.0, paintRect.height());

    HtmlContainer container;
    container.defaultFont = QFont(QStringLiteral("Sans Serif"));
    container.defaultFont.setPixelSize(14);
    container.defaultFontSize = 14;
    container.remoteImages = true;
    container.viewport = QRectF(0, 0, pageW, pageH);
    container.screen = QSizeF(pageW, pageH);

    const std::string htmlStr(html_utf8, html_len);
    auto doc = litehtml::document::createFromString(
        litehtml::estring(htmlStr, litehtml::encoding::utf_8, litehtml::confidence::certain),
        &container);
    if (!doc) {
        writeError(err_buf, err_cap, "Could not parse the message HTML.");
        return false;
    }

    doc->render(static_cast<float>(pageW));
    qreal layoutW = pageW;
    const qreal naturalW = static_cast<qreal>(doc->width());
    if (naturalW > pageW + 2.0) {
        layoutW = std::min<qreal>(naturalW, 1200.0);
        container.viewport = QRectF(0, 0, layoutW, pageH);
        doc->render(static_cast<float>(layoutW));
    }

    const qreal docH = std::max<qreal>(1.0, static_cast<qreal>(doc->height()));
    litehtml::position clip(
        0,
        0,
        static_cast<float>(std::ceil(layoutW)),
        static_cast<float>(std::ceil(docH)));
    doc->draw(0, 0, 0, &clip);
    container.decodeDrawn(2.0);
    container.shapeText();

    const qreal scale = std::min<qreal>(1.0, pageW / layoutW);
    const qreal scaledH = docH * scale;
    const int pages = std::max(1, static_cast<int>(std::ceil(scaledH / pageH)));

    QPainter painter;
    if (!painter.begin(&writer)) {
        writeError(err_buf, err_cap, "Could not open the PDF file for writing.");
        return false;
    }
    painter.setRenderHints(
        QPainter::Antialiasing | QPainter::TextAntialiasing | QPainter::SmoothPixmapTransform,
        true);

    for (int page = 0; page < pages; ++page) {
        if (page > 0 && !writer.newPage()) {
            painter.end();
            writeError(err_buf, err_cap, "Could not add a page to the PDF.");
            return false;
        }
        painter.save();
        painter.setClipRect(QRectF(0, 0, pageW, pageH));
        painter.translate(0.0, -page * pageH);
        painter.scale(scale, scale);
        paintOps(painter, container);
        painter.restore();
    }
    painter.end();

    QFileInfo info(outputPath);
    if (!info.exists() || info.size() == 0) {
        writeError(err_buf, err_cap, "Could not write the PDF file.");
        return false;
    }
    return true;
}
