#include "maildocument.h"

#include <QtCore/QVariantList>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>
#include <QtGui/QHoverEvent>
#include <QtGui/QMouseEvent>
#include <QtGui/QScreen>
#include <QtGui/QTextLayout>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGClipNode>
#include <QtQuick/QSGImageNode>
#include <QtQuick/QSGRectangleNode>
#include <QtQuick/QSGTextNode>
#include <QtQuick/QSGTransformNode>

#include <algorithm>
#include <vector>

namespace {

// The smallest scale for a page wider than the item: a 900 px newsletter in a 384 px card shows
// at 0.43 (owner: a wide page is never cut).
constexpr qreal MIN_FIT = 0.25;

// A clip node for a rectangle, with the geometry the renderer wants even for a rectangular clip.
QSGClipNode* clipNode(const QRectF& rect)
{
    auto* node = new QSGClipNode;
    auto* geometry = new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 4);
    geometry->setDrawingMode(QSGGeometry::DrawTriangleStrip);
    QSGGeometry::updateRectGeometry(geometry, rect);
    node->setGeometry(geometry);
    node->setFlag(QSGNode::OwnsGeometry);
    node->setIsRectangular(true);
    node->setClipRect(rect);
    return node;
}

} // namespace

MailDocument::MailDocument(QQuickItem* parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    setAcceptedMouseButtons(Qt::LeftButton | Qt::RightButton);
    setAcceptHoverEvents(true);
    m_defaultFont.setPixelSize(14);
    m_refit = new QTimer(this);
    m_refit->setSingleShot(true);
    m_refit->setInterval(150);
    connect(m_refit, &QTimer::timeout, this, [this] {
        m_keepScale = false;
        scheduleLayout();
    });
}

MailDocument::~MailDocument() = default;

// Properties

void MailDocument::setHtml(const QString& html)
{
    if (m_html == html) return;
    m_html = html;
    m_openQuotes.clear();
    clearSelection();
    emit htmlChanged();
    scheduleLayout();
}

void MailDocument::setImages(bool images)
{
    if (m_images == images) return;
    m_images = images;
    emit imagesChanged();
    scheduleLayout();
}

void MailDocument::setDefaultFont(const QFont& font)
{
    if (m_defaultFont == font) return;
    m_defaultFont = font;
    emit defaultFontChanged();
    scheduleLayout();
}

void MailDocument::setTextZoom(qreal zoom)
{
    if (qFuzzyCompare(m_textZoom, zoom)) return;
    m_textZoom = zoom;
    emit textZoomChanged();
    scheduleLayout();
}

void MailDocument::setViewportHeight(qreal height)
{
    if (qFuzzyCompare(m_viewportHeight, height)) return;
    m_viewportHeight = height;
    emit viewportHeightChanged();
}

void MailDocument::setSelectionColor(const QColor& color)
{
    if (m_selectionColor == color) return;
    m_selectionColor = color;
    emit selectionColorChanged();
    m_nodesDirty = true;
    update();
}

void MailDocument::setNativeText(bool native)
{
    if (m_nativeText == native) return;
    m_nativeText = native;
    emit nativeTextChanged();
    m_nodesDirty = true;
    update();
}

void MailDocument::setHoveredLink(const QUrl& link)
{
    if (m_hoveredLink == link) return;
    m_hoveredLink = link;
    setCursor(link.isEmpty() ? Qt::ArrowCursor : Qt::PointingHandCursor);
    emit hoveredLinkChanged();
}

// Layout

void MailDocument::scheduleLayout()
{
    m_layoutDue = true;
    polish();
}

void MailDocument::updatePolish()
{
    if (m_layoutDue) layout();
}

void MailDocument::geometryChange(const QRectF& now, const QRectF& before)
{
    QQuickItem::geometryChange(now, before);
    if (qFuzzyCompare(now.width(), before.width())) return;
    // A page that shows keeps its scale while the width moves (owner, 2026-11-18): the text does
    // not change size under the pointer. The scale is set again when the width has settled.
    if (m_measured) {
        m_keepScale = true;
        m_refit->start();
    }
    scheduleLayout();
}

void MailDocument::itemChange(ItemChange change, const ItemChangeData& value)
{
    QQuickItem::itemChange(change, value);
    if (change == ItemSceneChange && value.window && m_layoutDue) polish();
}

QString MailDocument::documentWithOpenQuotes() const
{
    if (m_openQuotes.isEmpty()) return m_html;
    QString html = m_html;
    for (int index : m_openQuotes) {
        const QString id = QStringLiteral("id=\"hb-quote-%1\"").arg(index);
        const int at = html.indexOf(id);
        if (at >= 0) html.insert(at + id.length(), QStringLiteral(" open"));
    }
    return html;
}

void MailDocument::layout()
{
    m_layoutDue = false;
    const qreal width = this->width();
    if (m_html.isEmpty() || width <= 0) return;
    if (!m_container) {
        m_container = std::make_unique<HtmlContainer>();
        m_container->fetchImage = [this](const QUrl& url) { emit imageRequested(url); };
        m_container->redraw = [this] { scheduleLayout(); };
        m_container->anchorClicked = [this](const QUrl& url) { emit linkClicked(url); };
        m_container->quoteToggled = [this](int index) {
            m_openQuotes.insert(index);
            scheduleLayout();
        };
    }
    HtmlContainer& c = *m_container;
    c.defaultFont = m_defaultFont;
    c.defaultFontSize = m_defaultFont.pixelSize() > 0 ? m_defaultFont.pixelSize() : qRound(m_defaultFont.pointSizeF() * 96 / 72);
    c.remoteImages = m_images;
    if (QQuickWindow* w = window()) {
        if (QScreen* s = w->screen()) c.screen = s->size();
    }
    c.fonts.clear();
    c.ops.clear();
    // A page laid out at the item's width over the zoom: the zoom then scales it back up. A page
    // wider than that (a fixed-width newsletter) scales down to fit instead, so it is never cut.
    qreal fit = m_keepScale ? m_fitScale : m_textZoom;
    qreal layoutWidth = width / fit;
    const QString document = documentWithOpenQuotes();
    const auto lay = [&](qreal at) {
        c.viewport = QRectF(0, 0, at, m_viewportHeight / fit);
        c.fonts.clear();
        c.ops.clear();
        m_document = litehtml::document::createFromString(document.toStdString().c_str(), &c);
        if (!m_document) return 0.0;
        m_document->render(float(at));
        const qreal height = m_document->height();
        litehtml::position clip(0, 0, float(at), float(height));
        m_document->draw(0, 0, 0, &clip);
        return height;
    };
    qreal height = lay(layoutWidth);
    if (!m_document) return;
    // The widest box drawn: a page wider than its layout width (a fixed-width table) is laid out
    // again at the width it needs and scaled down to fit.
    qreal needed = 0;
    for (const auto& op : c.ops)
        if (op.op != HtmlContainer::Op::ClipPop) needed = qMax(needed, op.rect.right());
    if (!m_keepScale && needed > layoutWidth + 0.5) {
        fit = qMax(MIN_FIT, qMin(m_textZoom, width / needed));
        layoutWidth = width / fit;
        height = lay(layoutWidth);
        if (!m_document) return;
    }

    const bool scaleChanged = !qFuzzyCompare(m_fitScale, fit);
    m_fitScale = fit;
    if (scaleChanged) emit fitScaleChanged();
    if (m_loaded != m_html) {
        m_loaded = m_html;
        emit loadedChanged();
    }
    const qreal pageHeight = qMax<qreal>(1, height * fit);
    const bool heightChanged = !qFuzzyCompare(m_pageHeight, pageHeight);
    m_pageHeight = pageHeight;
    setImplicitHeight(pageHeight);
    if (heightChanged) emit pageHeightChanged();
    if (!m_measured) {
        m_measured = true;
        emit measuredChanged();
    }
    if (hasSelection()) clearSelection();
    emit pageMeasured(pageHeight);
    m_nodesDirty = true;
    update();
}

// Drawing

QRectF MailDocument::toItem(const QRectF& rect) const
{
    return QRectF(rect.topLeft() * m_fitScale, rect.size() * m_fitScale);
}

QSGNode* MailDocument::updatePaintNode(QSGNode* old, UpdatePaintNodeData*)
{
    auto* root = static_cast<QSGTransformNode*>(old);
    if (!root) {
        root = new QSGTransformNode;
        m_nodesDirty = true;
    }
    if (!m_nodesDirty) return root;
    m_nodesDirty = false;
    while (QSGNode* child = root->firstChild()) {
        root->removeChildNode(child);
        delete child;
    }
    QMatrix4x4 matrix;
    matrix.scale(float(m_fitScale));
    root->setMatrix(matrix);
    if (!m_container || !window()) return root;

    std::vector<QSGNode*> parents{ root };
    // One text node per run of the same color (a node has one color), inside the current clip.
    QSGTextNode* text = nullptr;
    QColor textColor;
    const auto textType = m_nativeText && qFuzzyCompare(m_fitScale, 1) ? QSGTextNode::NativeRendering
                                                                       : QSGTextNode::QtRendering;
    const auto& ops = m_container->ops;
    for (size_t i = 0; i < ops.size(); ++i) {
        const auto& op = ops[i];
        QSGNode* parent = parents.back();
        switch (op.op) {
        case HtmlContainer::Op::Fill: {
            QSGRectangleNode* node = window()->createRectangleNode();
            node->setRect(op.rect);
            node->setColor(op.color);
            parent->appendChildNode(node);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::Image: {
            const QImage image = m_container->images.value(op.image);
            if (image.isNull()) break;
            QSGImageNode* node = window()->createImageNode();
            node->setTexture(window()->createTextureFromImage(image, QQuickWindow::TextureCanUseAtlas));
            node->setOwnsTexture(true);
            node->setFiltering(QSGTexture::Linear);
            node->setMipmapFiltering(QSGTexture::Linear);
            node->setRect(op.rect);
            parent->appendChildNode(node);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::Text: {
            if (op.font < 0 || op.font >= int(m_container->fonts.size())) break;
            if (!text || textColor != op.color) {
                text = window()->createTextNode();
                text->setRenderType(textType);
                text->setColor(op.color);
                text->setSelectionColor(m_selectionColor);
                text->setSelectionTextColor(op.color);
                textColor = op.color;
                parent->appendChildNode(text);
            }
            QTextLayout layout(op.text, m_container->fonts[op.font].font);
            layout.setCacheEnabled(false);
            layout.beginLayout();
            QTextLine line = layout.createLine();
            line.setLineWidth(1e6);
            line.setPosition(QPointF(0, 0));
            layout.endLayout();
            int selectionStart = -1, selectionEnd = -1;
            const int index = int(i);
            if (hasSelection() && index >= m_selectionStart && index <= m_selectionEnd) {
                selectionStart = index == m_selectionStart ? m_selectionStartChar : 0;
                const int end = index == m_selectionEnd ? m_selectionEndChar : op.text.length();
                selectionEnd = end - selectionStart;
            }
            text->addTextLayout(op.rect.topLeft(), &layout, selectionStart, selectionEnd);
            break;
        }
        case HtmlContainer::Op::ClipPush: {
            QSGClipNode* clip = clipNode(op.rect);
            parent->appendChildNode(clip);
            parents.push_back(clip);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::ClipPop:
            if (parents.size() > 1) parents.pop_back();
            text = nullptr;
            break;
        }
    }
    return root;
}

// Images

void MailDocument::supplyImage(const QUrl& url, const QByteArray& bytes)
{
    if (!m_container) return;
    // The bytes, or a `data:` URL of them (a host that holds the image as text, the tests).
    if (bytes.startsWith("data:")) {
        const int comma = bytes.indexOf(',');
        const QByteArray body = comma < 0 ? QByteArray() : bytes.mid(comma + 1);
        const bool base64 = bytes.left(qMax(comma, 0)).contains(";base64");
        m_container->supplyImage(url, base64 ? QByteArray::fromBase64(body) : QByteArray::fromPercentEncoding(body));
        return;
    }
    m_container->supplyImage(url, bytes);
}

// Links and the pointer

QUrl MailDocument::linkAt(qreal x, qreal y) const
{
    if (!m_document || !m_container) return {};
    const QPointF p = toPage(QPointF(x, y));
    litehtml::position::vector boxes;
    m_document->on_mouse_over(float(p.x()), float(p.y()), float(p.x()), float(p.y()), boxes);
    return m_container->linkOf(std::const_pointer_cast<litehtml::element>(m_document->get_over_element()));
}

void MailDocument::hoverEnterEvent(QHoverEvent* event)
{
    hoverMoveEvent(event);
}

void MailDocument::hoverMoveEvent(QHoverEvent* event)
{
    if (!m_document) return;
    setHoveredLink(linkAt(event->position().x(), event->position().y()));
    event->accept();
}

void MailDocument::hoverLeaveEvent(QHoverEvent* event)
{
    if (m_document) {
        litehtml::position::vector boxes;
        m_document->on_mouse_leave(boxes);
    }
    setHoveredLink(QUrl());
    event->accept();
}

void MailDocument::mousePressEvent(QMouseEvent* event)
{
    if (!m_document) {
        event->ignore();
        return;
    }
    const QPointF p = toPage(event->position());
    if (event->button() == Qt::RightButton) {
        emit menuRequested(event->position().x(), event->position().y(), selection(),
                           linkAt(event->position().x(), event->position().y()).toString());
        event->accept();
        return;
    }
    m_pressPoint = event->position();
    m_pressed = hitText(p);
    m_dragging = false;
    if (hasSelection()) clearSelection();
    litehtml::position::vector boxes;
    // The element under the pointer first: a press with no move before it (a test's click, a
    // touch) has no hover yet, and litehtml clicks only the element it is over.
    m_document->on_mouse_over(float(p.x()), float(p.y()), float(p.x()), float(p.y()), boxes);
    m_document->on_lbutton_down(float(p.x()), float(p.y()), float(p.x()), float(p.y()), boxes);
    event->accept();
}

void MailDocument::mouseMoveEvent(QMouseEvent* event)
{
    if (!m_document || !(event->buttons() & Qt::LeftButton)) return;
    if (!m_dragging && (event->position() - m_pressPoint).manhattanLength() < 4) return;
    m_dragging = true;
    const Hit now = hitText(toPage(event->position()));
    if (m_pressed.run < 0 || now.run < 0) return;
    setSelection(m_pressed, now);
    event->accept();
}

void MailDocument::mouseReleaseEvent(QMouseEvent* event)
{
    if (!m_document || event->button() != Qt::LeftButton) return;
    // A drag selects; it is not a click on what is under the pointer at the end.
    if (!m_dragging) {
        const QPointF p = toPage(event->position());
        litehtml::position::vector boxes;
        m_document->on_lbutton_up(float(p.x()), float(p.y()), float(p.x()), float(p.y()), boxes);
    }
    m_dragging = false;
    event->accept();
}

// Selection

MailDocument::Hit MailDocument::hitText(const QPointF& point) const
{
    Hit hit;
    if (!m_container) return hit;
    const auto& ops = m_container->ops;
    // The run under the point; else the nearest run on its line; else the last run above it.
    int onLine = -1;
    qreal onLineDistance = 1e9;
    int above = -1;
    for (size_t i = 0; i < ops.size(); ++i) {
        const auto& op = ops[i];
        if (op.op != HtmlContainer::Op::Text) continue;
        if (op.rect.top() <= point.y() && point.y() < op.rect.bottom()) {
            if (op.rect.left() <= point.x() && point.x() < op.rect.right()) {
                hit.run = int(i);
                break;
            }
            const qreal distance = point.x() < op.rect.left() ? op.rect.left() - point.x() : point.x() - op.rect.right();
            if (distance < onLineDistance) {
                onLineDistance = distance;
                onLine = int(i);
            }
        } else if (op.rect.bottom() <= point.y()) {
            above = int(i);
        }
    }
    if (hit.run < 0) hit.run = onLine >= 0 ? onLine : above;
    if (hit.run < 0) return hit;
    const auto& op = ops[hit.run];
    const QFontMetricsF& metrics = m_container->fonts[op.font].metrics;
    if (point.x() >= op.rect.right() || point.y() >= op.rect.bottom()) {
        hit.character = op.text.length();
    } else if (point.x() > op.rect.left()) {
        const qreal x = point.x() - op.rect.left();
        int character = 0;
        while (character < op.text.length()
               && metrics.horizontalAdvance(op.text.left(character + 1)) - metrics.horizontalAdvance(op.text.mid(character, 1)) / 2 < x)
            ++character;
        hit.character = character;
    }
    return hit;
}

void MailDocument::setSelection(const Hit& from, const Hit& to)
{
    Hit a = from, b = to;
    if (b.run < a.run || (b.run == a.run && b.character < a.character)) std::swap(a, b);
    if (a.run == m_selectionStart && a.character == m_selectionStartChar && b.run == m_selectionEnd
        && b.character == m_selectionEndChar)
        return;
    m_selectionStart = a.run;
    m_selectionStartChar = a.character;
    m_selectionEnd = b.run;
    m_selectionEndChar = b.character;
    emit selectionChanged();
    m_nodesDirty = true;
    update();
}

void MailDocument::selectAll()
{
    if (!m_container) return;
    const auto& ops = m_container->ops;
    int first = -1, last = -1;
    for (size_t i = 0; i < ops.size(); ++i) {
        if (ops[i].op != HtmlContainer::Op::Text) continue;
        if (first < 0) first = int(i);
        last = int(i);
    }
    if (first < 0) return;
    setSelection({ first, 0 }, { last, int(ops[last].text.length()) });
}

bool MailDocument::selectText(const QString& text)
{
    if (!m_container || text.isEmpty()) return false;
    const auto& ops = m_container->ops;
    for (size_t i = 0; i < ops.size(); ++i) {
        if (ops[i].op != HtmlContainer::Op::Text) continue;
        const int at = ops[i].text.indexOf(text);
        if (at < 0) continue;
        setSelection({ int(i), at }, { int(i), int(at + text.length()) });
        return true;
    }
    return false;
}

void MailDocument::clearSelection()
{
    if (!hasSelection()) return;
    m_selectionStart = m_selectionEnd = -1;
    m_selectionStartChar = m_selectionEndChar = 0;
    emit selectionChanged();
    m_nodesDirty = true;
    update();
}

QString MailDocument::selection() const
{
    if (!hasSelection() || !m_container) return {};
    const auto& ops = m_container->ops;
    QString text;
    qreal lineTop = -1;
    for (int i = m_selectionStart; i <= m_selectionEnd && i < int(ops.size()); ++i) {
        const auto& op = ops[i];
        if (op.op != HtmlContainer::Op::Text) continue;
        if (lineTop >= 0 && !qFuzzyCompare(lineTop, op.rect.top())) text += QLatin1Char('\n');
        lineTop = op.rect.top();
        const int from = i == m_selectionStart ? m_selectionStartChar : 0;
        const int to = i == m_selectionEnd ? m_selectionEndChar : op.text.length();
        text += op.text.mid(from, to - from);
    }
    return text;
}

void MailDocument::copy()
{
    const QString text = selection();
    if (!text.isEmpty()) QGuiApplication::clipboard()->setText(text);
}

// Tests

QVariantMap MailDocument::probe(const QString& needle) const
{
    QVariantMap out;
    if (!m_container) return out;
    for (const auto& op : m_container->ops) {
        if (op.op != HtmlContainer::Op::Text) continue;
        const int at = op.text.indexOf(needle);
        if (at < 0) continue;
        const auto& entry = m_container->fonts[op.font];
        // The box of `needle` inside the run, from the font's advances.
        const qreal before = entry.metrics.horizontalAdvance(op.text.left(at));
        const qreal width = entry.metrics.horizontalAdvance(needle);
        const QRectF r = toItem(QRectF(op.rect.x() + before, op.rect.y(), width, op.rect.height()));
        out.insert(QStringLiteral("x"), r.x());
        out.insert(QStringLiteral("y"), r.y());
        out.insert(QStringLiteral("width"), r.width());
        out.insert(QStringLiteral("height"), r.height());
        out.insert(QStringLiteral("family"), entry.font.family());
        out.insert(QStringLiteral("pixelSize"), entry.font.pixelSize());
        out.insert(QStringLiteral("weight"), int(entry.font.weight()));
        out.insert(QStringLiteral("text"), op.text);
        out.insert(QStringLiteral("color"), op.color);
        return out;
    }
    return out;
}

QVariantList MailDocument::ops() const
{
    QVariantList out;
    if (!m_container) return out;
    for (const auto& op : m_container->ops) {
        QVariantMap m;
        const char* name = op.op == HtmlContainer::Op::Text ? "text"
            : op.op == HtmlContainer::Op::Fill             ? "fill"
            : op.op == HtmlContainer::Op::Image            ? "image"
            : op.op == HtmlContainer::Op::ClipPush         ? "clip"
                                                           : "unclip";
        const QRectF r = toItem(op.rect);
        m.insert(QStringLiteral("op"), QString::fromLatin1(name));
        m.insert(QStringLiteral("x"), r.x());
        m.insert(QStringLiteral("y"), r.y());
        m.insert(QStringLiteral("width"), r.width());
        m.insert(QStringLiteral("height"), r.height());
        m.insert(QStringLiteral("color"), op.color);
        m.insert(QStringLiteral("text"), op.text);
        out.append(m);
    }
    return out;
}

int MailDocument::textRuns() const
{
    if (!m_container) return 0;
    return int(std::count_if(m_container->ops.begin(), m_container->ops.end(),
                             [](const HtmlContainer::DrawOp& op) { return op.op == HtmlContainer::Op::Text; }));
}
