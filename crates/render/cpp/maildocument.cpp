#include "maildocument.h"

#include <litehtml/el_text.h>
#include <litehtml/html.h>
#include <litehtml/render_inline.h>
#include <litehtml/render_item.h>

#include <QtCore/QCoreApplication>
#include <QtCore/QElapsedTimer>
#include <QtCore/QLoggingCategory>
#include <QtCore/QPointer>
#include <QtCore/QRunnable>
#include <QtCore/QThread>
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
#include <QtQuick/private/qquickwindow_p.h>
#include <QtQuick/private/qsgadaptationlayer_p.h>
#include <QtQuick/private/qsgcontext_p.h>
#include <QtGui/QPainter>
#include <QtGui/QPainterPath>

#include <algorithm>
#include <atomic>
#include <vector>

namespace {

// Timing of each layout and node build; on with `QT_LOGGING_RULES=hyperbox.page.debug=true`.
Q_LOGGING_CATEGORY(lcPage, "hyperbox.page", QtWarningMsg)

// The smallest scale for a page wider than the item: a 900 px newsletter in a 384 px card shows
// at 0.43 (owner: a wide page is never cut).
constexpr qreal MIN_FIT = 0.25;

// How long the page waits for the rest of its images after one answers (ms), and how long after
// the last of them.
constexpr int IMAGES_WAIT = 500;
constexpr int IMAGES_SETTLE = 100;

// The decoded images of all pages together, in bytes. A page keeps its images decoded at their
// drawn size only to make their textures again (a new layout, a lost scene graph); once the
// textures exist, the pixels are a second copy. Reading real mail held 79 MB of them at the peak
// (2026-12-09, heaptrack), most of them for pages that had their textures already. 32 MiB holds
// the images of the largest newsletters measured (about 20 MB at their drawn size) and of the
// open cards beside one; above it, the least recently shown page drops its images first, and a
// later layout of that page decodes them again from their bytes in the worker.
constexpr qint64 DECODED_IMAGES_BUDGET = 32ll * 1024 * 1024;

// The image textures that pages made and did not delete yet (`liveTextures`, for tests).
std::atomic<int> liveTextureCount { 0 };

// Every page, the least recently shown first (`MailDocument::trimMemory`). GUI thread only.
std::vector<MailDocument*>& pageOrder()
{
    static std::vector<MailDocument*> pages;
    return pages;
}

// The image with its corners rounded by `radius` (an avatar, a card's picture).
QImage rounded(const QImage& image, qreal radius, const QSizeF& shown)
{
    if (radius <= 0 || image.isNull() || shown.isEmpty()) return image;
    // The radius is in page px over the shown size: scale it to the image's own pixels.
    const qreal scale = image.width() / shown.width();
    QImage out(image.size(), QImage::Format_ARGB32_Premultiplied);
    out.fill(Qt::transparent);
    QPainter painter(&out);
    painter.setRenderHint(QPainter::Antialiasing);
    QPainterPath path;
    path.addRoundedRect(QRectF(QPointF(0, 0), image.size()), radius * scale, radius * scale);
    painter.setClipPath(path);
    painter.drawImage(0, 0, image);
    return out;
}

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

// The one thread every page lays out in; it ends with the application.
// The box of an element's content: the union of its leaves (words, spaces, images) that the
// layout placed, so a block's box fits its text, not the width of its column.
void leafBounds(const litehtml::element::ptr& el, QRectF& box)
{
    if (el->children().empty()) {
        const litehtml::position p = el->get_placement();
        if (p.width <= 0 || p.height <= 0) return;
        const QRectF r(p.x, p.y, p.width, p.height);
        box = box.isNull() ? r : box.united(r);
        return;
    }
    for (const auto& child : el->children()) leafBounds(child, box);
}

// Every element under `el` that carries `attribute`, in document order.
void collectMarks(const litehtml::element::ptr& el, const char* attribute, std::vector<Mark>& out)
{
    for (const auto& child : el->children()) {
        if (const char* value = child->get_attr(attribute)) {
            QRectF box;
            leafBounds(child, box);
            if (box.isNull()) {
                const litehtml::position p = child->get_placement();
                box = QRectF(p.x, p.y, p.width, p.height);
            }
            if (box.width() > 0 && box.height() > 0) out.push_back({ QString::fromUtf8(value), box });
        }
        collectMarks(child, attribute, out);
    }
}

} // namespace

// Deletes textures on the render thread, where they live.
class TextureCleanup : public QRunnable {
public:
    explicit TextureCleanup(QList<QSGTexture*> textures) : m_textures(std::move(textures)) { }
    void run() override { MailDocument::deleteTextures(m_textures); }

private:
    QList<QSGTexture*> m_textures;
};

namespace {

QThread* layoutThread()
{
    static QThread* thread = [] {
        auto* t = new QThread;
        t->setObjectName(QStringLiteral("mail-layout"));
        t->start();
        QObject::connect(qApp, &QCoreApplication::aboutToQuit, t, [t] {
            t->quit();
            t->wait();
        });
        return t;
    }();
    return thread;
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
        scheduleLayout("refit");
    });
    m_imagesSettle = new QTimer(this);
    m_imagesSettle->setSingleShot(true);
    connect(m_imagesSettle, &QTimer::timeout, this, [this] { scheduleLayout("images"); });
    m_worker = new LayoutWorker;
    m_worker->moveToThread(layoutThread());
    connect(m_worker, &LayoutWorker::done, this, &MailDocument::takeResult);
    pageOrder().push_back(this);
}

MailDocument::~MailDocument()
{
    auto& pages = pageOrder();
    pages.erase(std::remove(pages.begin(), pages.end(), this), pages.end());
    // The textures go on the render thread. `releaseResources` does not run for a page that is
    // deleted in its window: the base destructor calls it, after this class is gone. Every page
    // that went (a card's, the shelf's) left its image textures in the GPU driver.
    if (!m_textures.isEmpty() && window()) {
        window()->scheduleRenderJob(new TextureCleanup(m_textures.values()), QQuickWindow::BeforeSynchronizingStage);
        m_textures.clear();
    }
    // The worker goes in its thread, after the layout it may be in; the document goes with it.
    if (m_document || m_container) {
        auto old = std::make_shared<LayoutResult>();
        old->container = std::move(m_container);
        old->document = std::move(m_document);
        QMetaObject::invokeMethod(m_worker, [old] {}, Qt::QueuedConnection);
    }
    m_worker->deleteLater();
}

// Properties

void MailDocument::setHtml(const QString& html)
{
    if (m_html == html) return;
    m_html = html;
    m_openQuotes.clear();
    m_sources.clear();
    m_requested.clear();
    m_wanted.clear();
    clearSelection();
    emit htmlChanged();
    scheduleLayout(html.isEmpty() ? "html-empty" : "html");
}

void MailDocument::setMarkAttribute(const QString& attribute)
{
    if (m_markAttribute == attribute) return;
    m_markAttribute = attribute;
    emit markAttributeChanged();
    scheduleLayout("marks");
}

QVariantList MailDocument::marks() const
{
    QVariantList out;
    if (!m_drawing) return out;
    for (const Mark& mark : m_drawing->marks) {
        const QRectF r = toItem(mark.rect);
        out.append(QVariantMap {
            { QStringLiteral("name"), mark.name },
            { QStringLiteral("x"), r.x() },
            { QStringLiteral("y"), r.y() },
            { QStringLiteral("width"), r.width() },
            { QStringLiteral("height"), r.height() },
        });
    }
    return out;
}

QString MailDocument::markAt(qreal x, qreal y, qreal slop) const
{
    if (!m_drawing) return {};
    const QPointF point(x, y);
    const Mark* best = nullptr;
    qreal bestArea = 0;
    for (const Mark& mark : m_drawing->marks) {
        const QRectF r = toItem(mark.rect).adjusted(-slop, -slop, slop, slop);
        if (!r.contains(point)) continue;
        const qreal area = r.width() * r.height();
        if (!best || area < bestArea) {
            best = &mark;
            bestArea = area;
        }
    }
    return best ? best->name : QString();
}

void MailDocument::setImages(bool images)
{
    if (m_images == images) return;
    m_images = images;
    emit imagesChanged();
    scheduleLayout("remote");
}

void MailDocument::setDefaultFont(const QFont& font)
{
    if (m_defaultFont == font) return;
    m_defaultFont = font;
    emit defaultFontChanged();
    scheduleLayout("font");
}

void MailDocument::setTextZoom(qreal zoom)
{
    if (qFuzzyCompare(m_textZoom, zoom)) return;
    m_textZoom = zoom;
    emit textZoomChanged();
    scheduleLayout("zoom");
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

LayoutWorker::LayoutWorker(QObject* parent) : QObject(parent) {}

LayoutResultPtr LayoutWorker::take()
{
    QMutexLocker lock(&m_lock);
    return std::exchange(m_ready, nullptr);
}

void LayoutWorker::run(LayoutJobPtr job)
{
    auto result = std::make_shared<LayoutResult>();
    result->generation = job->generation;
    result->why = job->why;
    result->job = job;
    result->waitedMs = job->sent.elapsed();
    QElapsedTimer clock;
    clock.start();
    // The page's own document and container, when only the width, the viewport or the zoom
    // changed: the document lays out again as it is, with its fonts and their word widths.
    std::shared_ptr<HtmlContainer> container = job->container ? job->container : std::make_shared<HtmlContainer>();
    std::shared_ptr<litehtml::document> document = job->document;
    HtmlContainer& c = *container;
    c.html = job->html;
    c.defaultFont = job->defaultFont;
    c.defaultFontSize = job->defaultFont.pixelSize() > 0 ? job->defaultFont.pixelSize()
                                                          : qRound(job->defaultFont.pointSizeF() * 96 / 72);
    c.remoteImages = job->remoteImages;
    c.screen = job->screen;
    c.sources = job->sources;
    c.measures = 0;
    c.measureNs = 0;
    c.fetchImage = [&result](const QUrl& url) { result->wanted.append(url); };
    // A page laid out at the item's width over the zoom: the zoom then scales it back up. A page
    // wider than that (a fixed-width newsletter) scales down to fit instead, so it is never cut.
    qreal fit = job->keepScale ? job->fitScale : job->textZoom;
    qreal layoutWidth = job->width / fit;
    const auto lay = [&](qreal at) {
        const QRectF viewport(0, 0, at, job->viewportHeight / fit);
        const bool moved = viewport != c.viewport;
        c.viewport = viewport;
        c.ops.clear();
        QElapsedTimer part;
        part.start();
        // A media query that answers otherwise at this width (the page crossed its breakpoint)
        // gives the elements new styles, but litehtml's render tree keeps each one's old display;
        // a length in viewport units (`100vw`) was computed for the old viewport, and litehtml's
        // `refresh_styles` loses the styles of the attributes (`width=900`, `cellspacing`): such a
        // page parses again.
        if (document && (document->media_changed() || (moved && document->uses_viewport_units()))) document.reset();
        if (!document) {
            c.fonts.clear();
            // The page is UTF-8 for certain (the app decoded the mail): a `<meta charset>` of the
            // mail's own (windows-1256, iso-8859-1) must not make litehtml decode it a second time.
            document = litehtml::document::createFromString(
                litehtml::estring(job->html.toStdString(), litehtml::encoding::utf_8, litehtml::confidence::certain), &c);
            result->parsed = true;
            result->parseMs += part.restart();
        }
        if (!document) return 0.0;
        document->render(float(at));
        result->renderMs += part.restart();
        const qreal height = document->height();
        litehtml::position clip(0, 0, float(at), float(height));
        document->draw(0, 0, 0, &clip);
        result->drawMs += part.elapsed();
        return height;
    };
    qreal height = lay(layoutWidth);
    if (document) {
        // The widest box drawn: a page wider than its layout width (a fixed-width table) is laid
        // out again at the width it needs and scaled down to fit. A draw inside a clip (a
        // background image centered in its box) counts up to the clip's edge only.
        qreal needed = 0;
        std::vector<qreal> clips;
        for (const auto& op : c.ops) {
            if (op.op == HtmlContainer::Op::ClipPop) {
                if (!clips.empty()) clips.pop_back();
                continue;
            }
            qreal right = op.rect.right();
            if (!clips.empty()) right = qMin(right, clips.back());
            if (op.op == HtmlContainer::Op::ClipPush) clips.push_back(clips.empty() ? right : qMin(right, clips.back()));
            needed = qMax(needed, right);
        }
        if (!job->keepScale && needed > layoutWidth + 0.5) {
            // The log names the widest draw: what makes a page wider than its card.
            const auto widest = std::max_element(c.ops.begin(), c.ops.end(), [](const auto& a, const auto& b) {
                return (a.op == HtmlContainer::Op::ClipPop || a.op == HtmlContainer::Op::Image ? 0 : a.rect.right())
                    < (b.op == HtmlContainer::Op::ClipPop || b.op == HtmlContainer::Op::Image ? 0 : b.rect.right());
            });
            qCDebug(lcPage).nospace() << "page needs " << needed << " px of " << layoutWidth << ": widest draw at " << widest->rect
                                      << (widest->text.isEmpty() ? QString() : QStringLiteral(" \"") + widest->text.left(40) + QLatin1Char('"'));
            fit = qMax(MIN_FIT, qMin(job->textZoom, job->width / needed));
            layoutWidth = job->width / fit;
            height = lay(layoutWidth);
        }
    }
    c.fetchImage = nullptr;
    if (document && job->restore) {
        // The page draws already: only the document comes back, for links, clicks and the next
        // layout. Its images and runs would be a second copy of what the page shows.
        result->container = container;
        result->document = document;
        result->fit = fit;
        result->height = qMax<qreal>(1, height * fit);
    } else if (document) {
        QElapsedTimer after;
        after.start();
        c.decodeDrawn(fit * job->devicePixelRatio, job->decoded);
        result->drawMs += after.restart();
        auto drawing = std::make_shared<Drawing>();
        drawing->shaped = c.shapeText(job->shaped);
        result->shapeMs = after.elapsed();
        drawing->ops = std::move(c.ops);
        // The words' widths serve the next layout of this document; the drawing keeps none of
        // them (about 1 MB for a long newsletter).
        drawing->fonts = c.fonts;
        for (auto& font : drawing->fonts) font.widths = {};
        drawing->images = std::move(c.images);
        if (!job->markAttribute.isEmpty() && document->root()) collectMarks(document->root(), job->markAttribute.constData(), drawing->marks);
        result->drawing = std::move(drawing);
        result->container = container;
        result->document = document;
        result->fit = fit;
        result->height = qMax<qreal>(1, height * fit);
        result->measures = c.measures;
        result->measureNs = c.measureNs;
    }
    result->ms = clock.elapsed();
    {
        QMutexLocker lock(&m_lock);
        m_ready = std::move(result);
    }
    emit done();
}

void MailDocument::scheduleLayout(const char* why)
{
    ++m_generation;
    m_layoutDue = true;
    if (!m_why.isEmpty()) m_why += '+';
    m_why += why;
    polish();
}

void MailDocument::updatePolish()
{
    takeResult();
    if (m_layoutDue) layout();
    else if (m_restoreDue) restore();
}

void MailDocument::takeResult()
{
    if (const LayoutResultPtr result = m_worker->take()) applyLayout(result);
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
    scheduleLayout("width");
}

void MailDocument::deleteTextures(const QList<QSGTexture*>& textures)
{
    liveTextureCount -= int(textures.size());
    qDeleteAll(textures);
}

int MailDocument::liveTextures() const
{
    return liveTextureCount;
}

void MailDocument::releaseResources()
{
    if (m_textures.isEmpty()) return;
    window()->scheduleRenderJob(new TextureCleanup(m_textures.values()), QQuickWindow::BeforeSynchronizingStage);
    m_textures.clear();
}

void MailDocument::invalidateSceneGraph()
{
    deleteTextures(m_textures.values());
    m_textures.clear();
}

void MailDocument::itemChange(ItemChange change, const ItemChangeData& value)
{
    QQuickItem::itemChange(change, value);
    if (change == ItemSceneChange && value.window && (m_layoutDue || m_restoreDue)) polish();
    if (change == ItemVisibleHasChanged) {
        if (value.boolValue) {
            touch();
            restoreDocument();
        }
        trimMemory();
    }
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

// Hands the worker a layout; one at a time, the next waits for its result.
void MailDocument::layout()
{
    m_layoutDue = false;
    const qreal width = this->width();
    if (m_html.isEmpty() || width <= 0) return;
    if (m_running) {
        m_pending = true;
        return;
    }
    auto job = std::make_shared<LayoutJob>();
    job->generation = m_generation;
    job->why = std::exchange(m_why, {});
    job->html = documentWithOpenQuotes();
    job->width = width;
    job->viewportHeight = m_viewportHeight;
    job->textZoom = m_textZoom;
    job->keepScale = m_keepScale;
    job->fitScale = m_fitScale;
    job->defaultFont = m_defaultFont;
    job->remoteImages = m_images;
    job->markAttribute = m_markAttribute.toUtf8();
    windowMetrics(job->screen, job->devicePixelRatio);
    job->sources = m_sources;
    if (m_drawing) {
        job->decoded = m_drawing->images;
        job->shaped = m_drawing->shaped;
    }
    // The parsed document lays out again when what it was parsed from is the same (the width,
    // the viewport or the zoom changed): the worker holds it and its container until the result
    // comes back, and the pointer finds no link in between.
    if (m_document && m_container && m_container->html == job->html && m_container->defaultFont == job->defaultFont
        && m_container->remoteImages == job->remoteImages && m_container->screen == job->screen) {
        job->document = std::move(m_document);
        job->container = std::move(m_container);
    }
    m_running = true;
    m_pending = false;
    job->sent.start();
    qCDebug(lcPage).nospace() << "job [" << job->why.constData() << ", page " << static_cast<const void*>(this) << "] " << width << " px"
                              << (job->document ? "" : ", parse");
    QMetaObject::invokeMethod(m_worker, [worker = m_worker, job] { worker->run(job); }, Qt::QueuedConnection);
}

void MailDocument::restoreDocument()
{
    if (m_document || !m_drawing || m_html.isEmpty() || idle()) return;
    m_restoreDue = true;
    polish();
}

// Parses the document of the drawing the page shows, at the width and scale it was laid out at:
// the same layout, so the document's boxes are the drawing's.
void MailDocument::restore()
{
    if (m_document || !m_drawing || m_html.isEmpty() || idle()) {
        m_restoreDue = false;
        return;
    }
    // The running layout brings a document; the restore waits for it (`applyLayout`).
    if (m_running) return;
    m_restoreDue = false;
    auto job = std::make_shared<LayoutJob>();
    job->generation = m_generation;
    job->why = "restore";
    job->restore = true;
    job->html = documentWithOpenQuotes();
    job->width = m_layoutWidth;
    job->viewportHeight = m_viewportHeight;
    job->textZoom = m_textZoom;
    job->keepScale = true;
    job->fitScale = m_fitScale;
    job->defaultFont = m_defaultFont;
    job->remoteImages = m_images;
    job->markAttribute = m_markAttribute.toUtf8();
    windowMetrics(job->screen, job->devicePixelRatio);
    job->sources = m_sources;
    m_running = true;
    job->sent.start();
    qCDebug(lcPage).nospace() << "job [restore, page " << static_cast<const void*>(this) << "] " << job->width << " px, parse";
    QMetaObject::invokeMethod(m_worker, [worker = m_worker, job] { worker->run(job); }, Qt::QueuedConnection);
}

void MailDocument::adoptDocument(const LayoutResultPtr& result)
{
    m_container = result->container;
    m_document = result->document;
    m_container->anchorClicked = [this](const QUrl& url) { emit linkClicked(url); };
    m_container->quoteToggled = [this](int index) {
        m_openQuotes.insert(index);
        scheduleLayout("quote");
    };
}

void MailDocument::applyLayout(const LayoutResultPtr& result)
{
    m_running = false;
    const LayoutJob& job = *result->job;
    const bool current = result->generation == m_generation;
    // A late result (the width moved on while it laid out) shows when its inputs are still the
    // page's: the page is then one layout behind the item, never stuck until the width settles.
    // A result for another document, font, zoom, image policy or screen is dropped.
    QSizeF screen;
    qreal devicePixelRatio = 1;
    windowMetrics(screen, devicePixelRatio);
    const bool same = job.html == documentWithOpenQuotes() && job.defaultFont == m_defaultFont && job.remoteImages == m_images
        && qFuzzyCompare(job.textZoom, m_textZoom) && job.screen == screen && qFuzzyCompare(job.devicePixelRatio, devicePixelRatio);
    if (job.restore) {
        // Only the document, for the drawing on show: none other came meanwhile.
        if (result->container && same && !m_document && qFuzzyCompare(job.fitScale, m_fitScale)
            && qFuzzyCompare(job.width, m_layoutWidth)) {
            adoptDocument(result);
        } else {
            QMetaObject::invokeMethod(m_worker, [result] {}, Qt::QueuedConnection);
        }
        qCDebug(lcPage).nospace() << "restore " << result->ms << " ms [page " << static_cast<const void*>(this) << "]"
                                  << (m_document == result->document ? "" : ": dropped");
        if (m_pending) layout();
        else if (m_layoutDue) polish();
        trimMemory();
        return;
    }
    if (!result->container || !(current || same)) {
        // Its document goes in the worker, not in a frame here. The page's own document stays,
        // or went with this job (then the next layout parses the changed document anyway).
        QMetaObject::invokeMethod(m_worker, [result] {}, Qt::QueuedConnection);
        qCDebug(lcPage).nospace() << "dropped layout " << result->ms << " ms [" << result->why.constData() << ", page "
                                  << static_cast<const void*>(this) << "]: " << (result->container ? "another document" : "no document");
    } else {
        // The old document and drawing go with the result's job in the worker, not in a frame
        // here; a layout of the same document brings the page's own back.
        if (m_container != result->container) {
            auto old = std::make_shared<LayoutResult>();
            old->container = std::move(m_container);
            old->document = std::move(m_document);
            old->drawing = std::move(m_drawing);
            QMetaObject::invokeMethod(m_worker, [old] {}, Qt::QueuedConnection);
        }
        adoptDocument(result);
        m_drawing = result->drawing;
        m_imagesDropped = false;
        m_restoreDue = false;
        m_texturesStale = true;
        for (const QUrl& url : result->wanted) m_wanted.insert(url.toString());
        requestImages();
        // On the shelf meanwhile (its body let go while this laid out): the caches go, as they
        // did when it went there.
        if (!m_listened) shelve();
        const bool scaleChanged = !qFuzzyCompare(m_fitScale, result->fit);
        m_fitScale = result->fit;
        if (scaleChanged) emit fitScaleChanged();
        if (m_loaded != m_html) {
            m_loaded = m_html;
            emit loadedChanged();
        }
        const bool heightChanged = !qFuzzyCompare(m_pageHeight, result->height);
        m_pageHeight = result->height;
        setImplicitHeight(result->height);
        if (heightChanged) emit pageHeightChanged();
        if (!m_measured) {
            m_measured = true;
            emit measuredChanged();
        }
        if (hasSelection()) clearSelection();
        emit marksChanged();
        ++m_layouts;
        m_layoutWidth = job.width;
        emit layoutsChanged();
        emit pageMeasured(result->height);
        qCDebug(lcPage).nospace() << "layout " << result->ms << " ms [" << result->why.constData() << (current ? "" : ", late")
                                  << (result->parsed ? "" : ", no parse") << ", page " << static_cast<const void*>(this) << ", "
                                  << m_sources.size() << " images] (waited " << result->waitedMs << ", back "
                                  << job.sent.elapsed() - result->waitedMs - result->ms << "; parse " << result->parseMs << ", render " << result->renderMs
                                  << ", draw " << result->drawMs << ", shape " << result->shapeMs << "; " << result->measures
                                  << " text measures " << result->measureNs / 1000000 << " ms): " << m_html.size() << " chars, "
                                  << m_drawing->ops.size() << " ops, " << job.width << " px wide, " << result->height
                                  << " px tall, scale " << result->fit;
        m_nodesDirty = true;
        update();
    }
    // The layout that waited starts now, not at the next polish: the width it needs is here.
    if (m_pending) {
        if (!m_why.isEmpty()) m_why += '+';
        m_why += "pending";
        layout();
    } else if (!current) {
        scheduleLayout("stale");
    } else if (m_restoreDue) {
        polish();
    }
    if (!idle()) touch();
    trimMemory();
}

void MailDocument::windowMetrics(QSizeF& screen, qreal& devicePixelRatio) const
{
    screen = QSizeF();
    devicePixelRatio = 1;
    if (QQuickWindow* w = window()) {
        if (QScreen* s = w->screen()) screen = s->size();
        devicePixelRatio = w->devicePixelRatio();
    }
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
    const size_t total = m_drawing ? m_drawing->ops.size() : 0;
    if (!m_nodesDirty && m_buildAt >= total) return root;
    QElapsedTimer clock;
    clock.start();
    if (m_nodesDirty) {
        m_nodesDirty = false;
        while (QSGNode* child = root->firstChild()) {
            root->removeChildNode(child);
            delete child;
        }
        if (m_texturesStale) {
            m_texturesStale = false;
            deleteTextures(m_textures.values());
            m_textures.clear();
        }
        QMatrix4x4 matrix;
        matrix.scale(float(m_fitScale));
        root->setMatrix(matrix);
        m_buildAt = 0;
        m_buildParents = { root };
    }
    if (!m_drawing || !window()) return root;

    // The sync runs with the GUI thread blocked. The nodes of a long page (the first time its
    // fonts and glyphs reach the scene graph's caches, 95 ms for 700 runs) are built over as many
    // frames as `budget` allows, in document order: the top of the page shows first, under its
    // fade-in. A new text node starts each frame; a node already drawn is not added to.
    const qreal refresh = window()->screen() ? window()->screen()->refreshRate() : 60;
    const qint64 budget = qint64(qBound<qreal>(2, 0.4 * 1000 / qMax<qreal>(1, refresh), 6)) * 1000000;
    bool needsImages = false;
    QSGTextNode* text = nullptr;
    QColor textColor;
    const auto textType = m_nativeText && qFuzzyCompare(m_fitScale, 1) ? QSGTextNode::NativeRendering
                                                                       : QSGTextNode::QtRendering;
    const auto& ops = m_drawing->ops;
    const size_t from = m_buildAt;
    for (; m_buildAt < total; ++m_buildAt) {
        if (m_buildAt > from && clock.nsecsElapsed() > budget) break;
        const size_t i = m_buildAt;
        const auto& op = ops[i];
        QSGNode* parent = m_buildParents.back();
        switch (op.op) {
        case HtmlContainer::Op::Fill: {
            // The QML Rectangle's own node: rounded corners, a gradient and a pen, antialiased.
            QSGInternalRectangleNode* node = QQuickWindowPrivate::get(window())->context->sceneGraphContext()->createInternalRectangleNode();
            node->setRect(op.rect);
            node->setColor(op.color);
            node->setRadius(op.radius);
            node->setPenColor(op.penColor.isValid() ? op.penColor : Qt::transparent);
            node->setPenWidth(op.penWidth);
            node->setAligned(false);
            node->setAntialiasing(true);
            if (!op.stops.isEmpty()) {
                node->setGradientStops(op.stops);
                node->setGradientVertical(op.vertical);
            }
            node->update();
            parent->appendChildNode(node);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::Image: {
            const QString key = op.radius > 0 ? QStringLiteral("%1@%2x%3 %4").arg(op.radius).arg(op.rect.width()).arg(op.rect.height()).arg(op.image)
                                              : op.image;
            QSGTexture* texture = m_textures.value(key);
            if (!texture) {
                const auto decoded = m_drawing->images.constFind(op.image);
                if (decoded == m_drawing->images.constEnd()) {
                    // Its texture went (the scene graph stopped while the page was on the shelf,
                    // its decoded images gone with it): a layout decodes it again. Not for an
                    // image the layout could not decode: that one has no texture to lose.
                    if (m_imagesDropped) needsImages = true;
                    break;
                }
                // A texture of its own, never in the atlas: an atlas texture has no mipmaps,
                // and a mipmapped sampler then reads it as black.
                texture = window()->createTextureFromImage(rounded(*decoded, op.radius, op.rect.size()));
                ++liveTextureCount;
                m_textures.insert(key, texture);
            }
            QSGImageNode* node = window()->createImageNode();
            node->setTexture(texture);
            node->setOwnsTexture(false);
            node->setFiltering(QSGTexture::Linear);
            node->setMipmapFiltering(QSGTexture::Linear);
            node->setRect(op.rect);
            parent->appendChildNode(node);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::Text: {
            if (op.font < 0 || op.font >= int(m_drawing->fonts.size())) break;
            if (!op.layout) {
                ++m_shapedInSync;
                break;
            }
            // One text node per run of the same color (a node has one color), inside the clip.
            if (!text || textColor != op.color) {
                text = window()->createTextNode();
                text->setRenderType(textType);
                text->setColor(op.color);
                text->setSelectionColor(m_selectionColor);
                text->setSelectionTextColor(op.color);
                textColor = op.color;
                parent->appendChildNode(text);
            }
            int selectionStart = -1, selectionEnd = -1;
            const int index = int(i);
            if (hasSelection() && index >= m_selectionStart && index <= m_selectionEnd) {
                selectionStart = index == m_selectionStart ? m_selectionStartChar : 0;
                const int end = index == m_selectionEnd ? m_selectionEndChar : op.text.length();
                selectionEnd = end - selectionStart;
            }
            text->addTextLayout(op.rect.topLeft(), op.layout.get(), selectionStart, selectionEnd);
            break;
        }
        case HtmlContainer::Op::ClipPush: {
            QSGClipNode* clip = clipNode(op.rect);
            parent->appendChildNode(clip);
            m_buildParents.push_back(clip);
            text = nullptr;
            break;
        }
        case HtmlContainer::Op::ClipPop:
            if (m_buildParents.size() > 1) m_buildParents.pop_back();
            text = nullptr;
            break;
        }
    }
    if (needsImages) QMetaObject::invokeMethod(this, [this] { scheduleLayout("images"); }, Qt::QueuedConnection);
    const bool done = m_buildAt >= total;
    if (done) {
        ++m_syncs;
        // Queued: the sync runs on the render thread, and the signal reaches the GUI thread after it.
        QMetaObject::invokeMethod(this, &MailDocument::syncsChanged, Qt::QueuedConnection);
        // The textures are made: a page on the shelf drops its decoded images now (`shelve`), and
        // the images of all pages go back into their budget (`trimMemory`).
        QMetaObject::invokeMethod(this, [this] {
            if (!m_listened) shelve();
            else trimMemory();
        }, Qt::QueuedConnection);
    } else {
        // The rest in the next frame (`update` belongs to the GUI thread).
        QMetaObject::invokeMethod(this, [this] { update(); }, Qt::QueuedConnection);
    }
    qCDebug(lcPage).nospace() << "nodes " << clock.elapsed() << " ms: ops " << from << ".." << m_buildAt << " of " << total << ", "
                              << m_textures.size() << " textures";
    return root;
}

// Images

void MailDocument::listenForImages(bool listened)
{
    m_listened = listened;
    if (listened) {
        requestImages();
        touch();
        restoreDocument();
        return;
    }
    // An answer for a request on its way reaches no one now: it is asked again later.
    for (const QString& key : std::as_const(m_requested))
        if (!m_sources.contains(key)) m_wanted.insert(key);
    m_requested.clear();
    shelve();
}

void MailDocument::shelve()
{
    // On the shelf, the page keeps its nodes and their textures, which draw it at once when a
    // card takes it back; the decoded images only make textures again, so they go (a newsletter
    // holds 20 MB of them at its drawn size) and come back from the bytes in a layout when a
    // texture is missing (`updatePaintNode`). A page shelved right after a layout keeps them until
    // the sync has made the textures from them (it drops them then): dropped before, the sync
    // found no image and laid the page out again for them. The fonts' word widths (about 1 MB
    // for a long newsletter) served the layouts while the page showed; the next one measures again.
    dropImages();
    if (m_container)
        for (auto& font : m_container->fonts) font.widths.clear();
    trimMemory();
}

// Page memory

void MailDocument::touch()
{
    auto& pages = pageOrder();
    const auto at = std::find(pages.begin(), pages.end(), this);
    if (at != pages.end()) std::rotate(at, at + 1, pages.end());
}

qint64 MailDocument::decodedBytes() const
{
    qint64 bytes = 0;
    if (m_drawing)
        for (const QImage& image : std::as_const(m_drawing->images)) bytes += image.sizeInBytes();
    return bytes;
}

void MailDocument::dropImages()
{
    if (!built() || m_drawing->images.isEmpty()) return;
    m_drawing->images.clear();
    m_imagesDropped = true;
}

void MailDocument::dropDocument()
{
    // A layout has the document in the worker (`m_running`): its result brings it back, and the
    // trim after it drops it then.
    if (!m_document && !m_container) return;
    auto old = std::make_shared<LayoutResult>();
    old->container = std::move(m_container);
    old->document = std::move(m_document);
    QMetaObject::invokeMethod(m_worker, [old] {}, Qt::QueuedConnection);
    setHoveredLink(QUrl());
}

void MailDocument::trimMemory()
{
    // A copy: a dropped document clears the hovered link, and a handler of that may make or
    // delete a page.
    const std::vector<MailDocument*> pages = pageOrder();
    // A page that does not show keeps only its drawing and its textures, which show it at once
    // when it comes back: its parsed document (with its fonts, styles and boxes, 5 to 10 MB for a
    // long newsletter) comes back from the worker then, and its images once their textures exist.
    // Reading real mail held 107 MB of documents at the peak (2026-12-09), most of them for pages
    // on the shelf and in closed cards.
    for (MailDocument* page : pages) {
        if (!page->idle()) continue;
        page->dropDocument();
        page->dropImages();
    }
    qint64 decoded = 0;
    for (const MailDocument* page : pages) decoded += page->decodedBytes();
    for (MailDocument* page : pages) {
        if (decoded <= DECODED_IMAGES_BUDGET) break;
        if (!page->built()) continue;
        decoded -= page->decodedBytes();
        page->dropImages();
    }
}

void MailDocument::releaseAll()
{
    QList<QPointer<MailDocument>> pages;
    for (MailDocument* page : pageOrder()) {
        page->dropImages();
        pages.append(page);
    }
    trimMemory();
    // A handler may destroy its page (later, as QML's `destroy` does) or touch others.
    for (const QPointer<MailDocument>& page : std::as_const(pages)) {
        if (page && !page->m_listened) emit page->released();
    }
}

extern "C" void hyperbox_render_release_memory()
{
    MailDocument::releaseAll();
}

int MailDocument::decodedImages() const
{
    return m_drawing ? int(m_drawing->images.size()) : 0;
}

void MailDocument::requestImages()
{
    if (!m_listened) return;
    const QSet<QString> wanted = std::exchange(m_wanted, {});
    for (const QString& key : wanted) {
        if (m_requested.contains(key) || m_sources.contains(key)) continue;
        m_requested.insert(key);
        emit imageRequested(QUrl(key));
    }
}

void MailDocument::supplyImage(const QUrl& url, const QByteArray& bytes)
{
    // Only an image this page asked for: the host answers every page of the thread, and a page
    // laid out again for each image of the others.
    const QString key = url.toString();
    if (m_sources.contains(key) || !(m_requested.contains(key) || m_wanted.contains(key))) return;
    // The bytes, or a `data:` URL of them (a host that holds the image as text, the tests). The
    // next layout decodes them, in the worker.
    QByteArray raw = bytes;
    if (bytes.startsWith("data:")) {
        const int comma = bytes.indexOf(',');
        const QByteArray body = comma < 0 ? QByteArray() : bytes.mid(comma + 1);
        raw = bytes.left(qMax(comma, 0)).contains(";base64") ? QByteArray::fromBase64(body)
                                                              : QByteArray::fromPercentEncoding(body);
    }
    m_sources.insert(key, raw);
    // The page lays out once for the images that come together. Images answer one by one over the
    // network, and each layout of a long newsletter holds the layout thread for 100 ms or more:
    // while some are still on their way, the layout waits for them up to `IMAGES_WAIT` after the
    // first answer; once all have answered, it runs after a short settle.
    const bool outstanding = std::any_of(m_requested.cbegin(), m_requested.cend(),
                                         [this](const QString& asked) { return !m_sources.contains(asked); });
    if (raw.isEmpty()) {
        // An image that could not be fetched draws nothing: no layout for it alone, and a layout
        // that waits for the others comes sooner when it was the last one on its way.
        if (!outstanding && m_imagesSettle->isActive()) m_imagesSettle->start(IMAGES_SETTLE);
        return;
    }
    if (!outstanding) {
        m_imagesSettle->start(IMAGES_SETTLE);
    } else if (!m_imagesSettle->isActive()) {
        m_imagesSettle->start(IMAGES_WAIT);
    }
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
    m_pressed = hitText(p, true);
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

MailDocument::Hit MailDocument::hitText(const QPointF& point, bool pressed) const
{
    Hit hit;
    if (!m_drawing) return hit;
    const auto& ops = m_drawing->ops;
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
    if (point.x() >= op.rect.right() || point.y() >= op.rect.bottom()) {
        hit.character = op.text.length();
    } else if (point.x() > op.rect.left() && op.layout) {
        // From the run's shaped glyphs (a ligature such as "fi" splits its width between its
        // letters): a press starts at the letter under the pointer, so a press inside a word's
        // first letter selects from the word; the pointer's other end is the nearest boundary.
        hit.character = op.layout->lineAt(0).xToCursor(point.x() - op.rect.left(),
                                                        pressed ? QTextLine::CursorOnCharacter : QTextLine::CursorBetweenCharacters);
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
    if (!m_drawing) return;
    const auto& ops = m_drawing->ops;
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
    if (!m_drawing || text.isEmpty()) return false;
    const auto& ops = m_drawing->ops;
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
    if (!hasSelection() || !m_drawing) return {};
    const auto& ops = m_drawing->ops;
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
    if (!m_drawing) return out;
    for (const auto& op : m_drawing->ops) {
        if (op.op != HtmlContainer::Op::Text) continue;
        const int at = op.text.indexOf(needle);
        if (at < 0) continue;
        const auto& entry = m_drawing->fonts[op.font];
        if (!op.layout) continue;
        // The box of `needle` inside the run, as the run is laid out (a right-to-left run reads
        // from its right end, and its words sit in bidirectional order).
        const QTextLine line = op.layout->lineAt(0);
        const qreal start = line.cursorToX(at), end = line.cursorToX(at + needle.length());
        const QRectF r = toItem(QRectF(op.rect.x() + qMin(start, end), op.rect.y(), qAbs(end - start), op.rect.height()));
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
    if (!m_drawing) return out;
    for (const auto& op : m_drawing->ops) {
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

namespace {

void walkTree(const std::shared_ptr<litehtml::render_item>& item, int depth, QString& out)
{
    const auto el = item->src_el();
    const litehtml::position pos = item->get_placement();
    QString name = QString::fromStdString(el->dump_get_name());
    // A part of a word that broke inside shows its own letters.
    if (const auto part = std::dynamic_pointer_cast<litehtml::render_item_text>(item); part && part->is_part()) {
        const auto* text = static_cast<litehtml::el_text*>(el.get());
        name = QStringLiteral("text: \"") + QString::fromStdString(litehtml::get_escaped_string(text->part(part->part_from(), part->part_count()))) + QLatin1Char('"');
    }
    if (name.length() > 48) name = name.left(48) + QStringLiteral("…");
    if (const char* id = el->get_attr("id")) name += QLatin1Char('#') + QString::fromUtf8(id);
    if (const char* cls = el->get_attr("class"))
        name += QLatin1Char('.') + QString::fromUtf8(cls).simplified().replace(QLatin1Char(' '), QLatin1Char('.'));
    out += QString(depth * 2, QLatin1Char(' ')) + name + QStringLiteral(" %1,%2 %3x%4\n").arg(pos.x).arg(pos.y).arg(pos.width).arg(pos.height);
    for (const auto& child : item->children()) walkTree(child, depth + 1, out);
}

} // namespace

QString MailDocument::tree() const
{
    QString out;
    if (m_document && m_document->root_render()) walkTree(m_document->root_render(), 0, out);
    return out;
}

int MailDocument::textRuns() const
{
    if (!m_drawing) return 0;
    return int(std::count_if(m_drawing->ops.begin(), m_drawing->ops.end(),
                             [](const HtmlContainer::DrawOp& op) { return op.op == HtmlContainer::Op::Text; }));
}
