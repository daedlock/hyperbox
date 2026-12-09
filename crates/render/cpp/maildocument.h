#pragma once

#include <QtCore/QElapsedTimer>
#include <QtCore/QHash>
#include <QtCore/QList>
#include <QtCore/QMutex>
#include <QtCore/QSet>
#include <QtCore/QTimer>
#include <QtCore/QUrl>
#include <QtCore/QVariantMap>
#include <QtGui/QColor>
#include <QtGui/QFont>
#include <QtGui/QImage>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>
#include <QtQuick/QSGTexture>

#include <memory>
#include <vector>

#include "htmlcontainer.h"

namespace litehtml {
class document;
}

// One layout of a mail, as the page asks for it: everything the worker needs, no pointer back.
struct LayoutJob {
    quint64 generation = 0;
    // Since the page sent the job (the log: how long it waited for the worker and for the page).
    QElapsedTimer sent;
    // What asked for this layout (the log): the inputs that changed since the last one.
    QByteArray why;
    // The document, with the opened quotes marked.
    QString html;
    // The item's width and the viewport the media queries see.
    qreal width = 0;
    qreal viewportHeight = 800;
    qreal textZoom = 1;
    // Keep the page's scale (the width is moving) instead of fitting it again.
    bool keepScale = false;
    qreal fitScale = 1;
    // Only the parsed document for the page's current drawing (the page dropped it while it did
    // not show): no image decode, no shaping, no drawing in the result.
    bool restore = false;
    QFont defaultFont;
    bool remoteImages = false;
    // The attribute whose elements the page reports (`marks`), empty for none.
    QByteArray markAttribute;
    QSizeF screen;
    // Device px per item px: the images decode at the size they show.
    qreal devicePixelRatio = 1;
    // The bytes of the remote images the host fetched, and what the last layout made that this
    // one may reuse: the images it decoded (at the same size) and the runs it shaped.
    QHash<QString, QByteArray> sources;
    QHash<QString, QImage> decoded;
    HtmlContainer::ShapedRuns shaped;
    // The page's parsed document and its container, when only the width, the viewport or the
    // zoom changed since they were parsed: the document lays out again as it is. Null: the
    // worker parses. The document after its container: a document's destructor still calls its
    // container, so the document must go first (members go in reverse order).
    std::shared_ptr<HtmlContainer> container;
    std::shared_ptr<litehtml::document> document;
};
using LayoutJobPtr = std::shared_ptr<LayoutJob>;

// An element that carries the page's mark attribute: the attribute's value and the box of its
// content (the union of its text and images, so the box fits the words), in page px.
struct Mark {
    QString name;
    QRectF rect;
};

// What a layout drew, apart from the document that drew it: the page reads it on the GUI thread
// (hit tests) and in the scene graph's sync while the worker may lay the same document out again.
struct Drawing {
    std::vector<HtmlContainer::DrawOp> ops;
    std::vector<HtmlContainer::Font> fonts;
    QHash<QString, QImage> images;
    HtmlContainer::ShapedRuns shaped;
    std::vector<Mark> marks;
};

// What a layout made: the drawing, and the container with the document for hit tests and the
// next layout; a null container when the HTML gave no document.
struct LayoutResult {
    quint64 generation = 0;
    QByteArray why;
    // The job, for its inputs: a late result still shows when they are the page's.
    LayoutJobPtr job;
    std::shared_ptr<Drawing> drawing;
    // The document after its container (see LayoutJob).
    std::shared_ptr<HtmlContainer> container;
    std::shared_ptr<litehtml::document> document;
    // The page's height in item px, and its scale.
    qreal height = 1;
    qreal fit = 1;
    // Remote images the page wants and does not have.
    QList<QUrl> wanted;
    // What the layout took, all and in its parts, and whether it parsed the document (the log).
    qint64 ms = 0;
    qint64 parseMs = 0;
    qint64 renderMs = 0;
    qint64 drawMs = 0;
    qint64 shapeMs = 0;
    bool parsed = false;
    int measures = 0;
    qint64 measureNs = 0;
    // How long the job waited in the layout thread's queue before it ran.
    qint64 waitedMs = 0;
};
using LayoutResultPtr = std::shared_ptr<LayoutResult>;

// Lays out mail pages off the GUI thread (docs/adr/0022): one worker per page, all in one
// layout thread, so a long mail never holds a frame. Fonts and metrics are Qt's, made in the
// thread; the result moves to the page whole. The page takes it (`take`) in its polish or when
// `done` reaches it: while a window resizes, the threaded render loop waits for the render
// thread most of each frame, and a result sent as an event reached the page frames later (up
// to 450 ms behind, growing), while the polish runs on every frame of the resize.
class LayoutWorker : public QObject {
    Q_OBJECT
public:
    explicit LayoutWorker(QObject* parent = nullptr);
    // The finished result, once; null when none waits.
    LayoutResultPtr take();

public slots:
    void run(LayoutJobPtr job);

signals:
    // A result waits in `take`.
    void done();

private:
    QMutex m_lock;
    LayoutResultPtr m_ready;
};

// One mail's HTML, laid out by litehtml and drawn as scene graph nodes (docs/adr/0022): text in
// Qt's own text engine, images as textures, fills as rectangles. The item is as tall as the page
// at its width; the reader scrolls, the page never does. A page wider than the item scales down
// to fit (`fitScale`), never cut and never scrolled sideways; `textZoom` scales the whole page the
// same way. Links hover and click, text selects with the pointer, a right click asks the host for
// its menu with the selection and the link under the pointer. Nothing runs: no script, no form,
// no navigation, no network but the images the host allows and fetches.
class MailDocument : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString html READ html WRITE setHtml NOTIFY htmlChanged)
    Q_PROPERTY(bool images READ images WRITE setImages NOTIFY imagesChanged)
    Q_PROPERTY(QFont defaultFont READ defaultFont WRITE setDefaultFont NOTIFY defaultFontChanged)
    Q_PROPERTY(qreal textZoom READ textZoom WRITE setTextZoom NOTIFY textZoomChanged)
    Q_PROPERTY(qreal viewportHeight READ viewportHeight WRITE setViewportHeight NOTIFY viewportHeightChanged)
    Q_PROPERTY(QColor selectionColor READ selectionColor WRITE setSelectionColor NOTIFY selectionColorChanged)
    Q_PROPERTY(bool nativeText READ nativeText WRITE setNativeText NOTIFY nativeTextChanged)
    Q_PROPERTY(qreal pageHeight READ pageHeight NOTIFY pageHeightChanged)
    Q_PROPERTY(qreal fitScale READ fitScale NOTIFY fitScaleChanged)
    Q_PROPERTY(bool measured READ measured NOTIFY measuredChanged)
    Q_PROPERTY(QString loaded READ loaded NOTIFY loadedChanged)
    // For tests: how many node builds the page finished in the scene graph's sync (one may take
    // several frames), and how many text runs those builds had to shape themselves (the layout
    // thread shapes them: always 0).
    Q_PROPERTY(int syncs READ syncs NOTIFY syncsChanged)
    Q_PROPERTY(int shapedInSync READ shapedInSync NOTIFY syncsChanged)
    // How many layouts this page applied (for tests: one per real change), and the item width
    // the current one was laid out for: while the width moves, at most one layout behind it.
    Q_PROPERTY(int layouts READ layouts NOTIFY layoutsChanged)
    Q_PROPERTY(qreal layoutWidth READ layoutWidth NOTIFY layoutsChanged)
    Q_PROPERTY(QUrl hoveredLink READ hoveredLink NOTIFY hoveredLinkChanged)
    Q_PROPERTY(bool hasSelection READ hasSelection NOTIFY selectionChanged)
    // The elements that carry this attribute (`data-hb` in the signature window) are reported in
    // `marks` after each layout: [{ name, x, y, width, height }] in item coordinates, in document
    // order, each box fitted to the element's text and images. The boxes are measured in the
    // layout thread with the layout; empty: none.
    Q_PROPERTY(QString markAttribute READ markAttribute WRITE setMarkAttribute NOTIFY markAttributeChanged)
    Q_PROPERTY(QVariantList marks READ marks NOTIFY marksChanged)

public:
    explicit MailDocument(QQuickItem* parent = nullptr);
    ~MailDocument() override;

    QString html() const { return m_html; }
    void setHtml(const QString& html);
    bool images() const { return m_images; }
    void setImages(bool images);
    QFont defaultFont() const { return m_defaultFont; }
    void setDefaultFont(const QFont& font);
    qreal textZoom() const { return m_textZoom; }
    void setTextZoom(qreal zoom);
    qreal viewportHeight() const { return m_viewportHeight; }
    void setViewportHeight(qreal height);
    QColor selectionColor() const { return m_selectionColor; }
    void setSelectionColor(const QColor& color);
    bool nativeText() const { return m_nativeText; }
    void setNativeText(bool native);
    qreal pageHeight() const { return m_pageHeight; }
    qreal fitScale() const { return m_fitScale; }
    bool measured() const { return m_measured; }
    QString loaded() const { return m_loaded; }
    int syncs() const { return m_syncs; }
    int shapedInSync() const { return m_shapedInSync; }
    int layouts() const { return m_layouts; }
    qreal layoutWidth() const { return m_layoutWidth; }
    QUrl hoveredLink() const { return m_hoveredLink; }
    bool hasSelection() const { return m_selectionStart >= 0 && m_selectionEnd >= 0; }
    QString markAttribute() const { return m_markAttribute; }
    void setMarkAttribute(const QString& attribute);
    QVariantList marks() const;

    // An image the host fetched for `imageRequested`: its bytes, or a `data:` URL of them (any
    // bytes: a failed decode shows nothing).
    // Whether someone fetches this page's images (`imageRequested`): a page made ahead of its
    // card or back on the reader's shelf has no one; its requests wait, and those still on
    // their way go back to waiting, until a body shows it again.
    Q_INVOKABLE void listenForImages(bool listened);
    Q_INVOKABLE void supplyImage(const QUrl& url, const QByteArray& bytes);
    // The selected text, with a line break where the selection crosses lines; empty when none.
    Q_INVOKABLE QString selection() const;
    Q_INVOKABLE void selectAll();
    // Selects `text` where it first occurs inside one text run; false when no run holds it.
    Q_INVOKABLE bool selectText(const QString& text);
    Q_INVOKABLE void clearSelection();
    // The selection to the clipboard.
    Q_INVOKABLE void copy();
    // The link at a point of the item, empty when none.
    Q_INVOKABLE QUrl linkAt(qreal x, qreal y) const;
    // The mark (see `markAttribute`) at a point of the item: the smallest box that holds it,
    // grown by `slop` px on each side; empty when none.
    Q_INVOKABLE QString markAt(qreal x, qreal y, qreal slop = 0) const;
    // For tests: `text` where a text run first holds it: { x, y, width, height, family,
    // pixelSize, weight, text (the whole run), color } in item coordinates, or an empty map.
    Q_INVOKABLE QVariantMap probe(const QString& text) const;
    // For tests: how many text runs the page drew.
    Q_INVOKABLE int textRuns() const;
    // For tests: how many decoded images the page holds (none on the shelf).
    Q_INVOKABLE int decodedImages() const;
    // For tests: whether the page holds its parsed document (a page that does not show has none).
    Q_INVOKABLE bool hasDocument() const { return m_document != nullptr; }
    // For tests: the image textures of every page together, made and not yet deleted.
    Q_INVOKABLE int liveTextures() const;
    // Every page gives back what it can without a change on screen: each page whose textures
    // exist drops its decoded images, a page that does not show drops its parsed document too,
    // and each page on the shelf (`listenForImages(false)`) says `released`, so its owner can let
    // it go with its drawing and textures. The app calls it when every window was hidden for a
    // while and on the system's memory pressure (`hyperbox_render::release_memory`); GUI thread.
    static void releaseAll();
    // For tests: `releaseAll`.
    Q_INVOKABLE void releaseMemory() { releaseAll(); }
    // For tests and the fidelity harness: the render tree, one line per box, indented by depth:
    // `tag#id.class x,y wxh` in page px, a text node as `text: "…"`.
    Q_INVOKABLE QString tree() const;
    // For tests: every drawing operation, in order: { op: "text" | "fill" | "image" | "clip",
    // x, y, width, height, color, text } in item coordinates.
    Q_INVOKABLE QVariantList ops() const;

signals:
    void htmlChanged();
    void imagesChanged();
    void defaultFontChanged();
    void textZoomChanged();
    void viewportHeightChanged();
    void selectionColorChanged();
    void nativeTextChanged();
    void pageHeightChanged();
    void fitScaleChanged();
    void measuredChanged();
    void loadedChanged();
    void syncsChanged();
    void layoutsChanged();
    void hoveredLinkChanged();
    void selectionChanged();
    void markAttributeChanged();
    void marksChanged();
    // The page has its height (after each layout at a new width or zoom too).
    void pageMeasured(qreal height);
    void linkClicked(const QUrl& link);
    // A right click: `text` is the selection, `link` the link under the pointer ("" when none).
    void menuRequested(qreal x, qreal y, const QString& text, const QString& link);
    // A remote image the page needs; the host answers with `supplyImage` or not at all.
    void imageRequested(const QUrl& url);
    // The page is on the shelf and the app gives memory back (`releaseAll`): its owner may destroy
    // it, with its drawing and textures; a later open makes the page again.
    void released();

protected:
    QSGNode* updatePaintNode(QSGNode* old, UpdatePaintNodeData*) override;
    void updatePolish() override;
    void geometryChange(const QRectF& now, const QRectF& before) override;
    void hoverEnterEvent(QHoverEvent* event) override;
    void hoverMoveEvent(QHoverEvent* event) override;
    void hoverLeaveEvent(QHoverEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void itemChange(ItemChange change, const ItemChangeData& value) override;
    void releaseResources() override;

private slots:
    // Applies the worker's finished result, when one waits.
    void takeResult();
    // The scene graph went (render thread): so did the textures.
    void invalidateSceneGraph();

private:
    friend class TextureCleanup;
    struct Hit {
        int run = -1;
        int character = 0;
    };
    void layout();
    void applyLayout(const LayoutResultPtr& result);
    // `why` names the input that changed (the log); one layout runs per polish for all of them.
    void scheduleLayout(const char* why);
    QString documentWithOpenQuotes() const;
    // The text under a page point; `pressed` for the press that starts a selection.
    Hit hitText(const QPointF& point, bool pressed = false) const;
    void setSelection(const Hit& from, const Hit& to);
    QPointF toPage(const QPointF& point) const { return point / m_fitScale; }
    QRectF toItem(const QRectF& rect) const;
    void setHoveredLink(const QUrl& link);
    // On the shelf: the decoded images and the fonts' word widths go (they come back in a layout).
    void shelve();
    // The page memory of all pages (see the .cpp): a page that does not show keeps no parsed
    // document and no decoded image, and the decoded images of all pages stay in a byte budget,
    // the least recently shown page's first.
    static void trimMemory();
    // The page showed (it moves to the end of the order `trimMemory` drops from).
    void touch();
    // On the shelf, or hidden (a closed card that keeps its page).
    bool idle() const { return !m_listened || !isVisible(); }
    // The nodes of the current drawing are built, so are its textures.
    bool built() const { return m_drawing && !m_nodesDirty && m_buildAt >= m_drawing->ops.size(); }
    qint64 decodedBytes() const;
    void dropImages();
    void dropDocument();
    // A page that shows again with its drawing but no document parses it again in the worker.
    void restoreDocument();
    void restore();
    void adoptDocument(const LayoutResultPtr& result);
    // Deletes image textures (render thread) and counts them (`liveTextures`).
    static void deleteTextures(const QList<QSGTexture*>& textures);
    // The screen the window is on and its device pixel ratio (the layout's inputs).
    void windowMetrics(QSizeF& screen, qreal& devicePixelRatio) const;

    QString m_html;
    QString m_markAttribute;
    bool m_images = false;
    QFont m_defaultFont;
    qreal m_textZoom = 1;
    qreal m_viewportHeight = 800;
    QColor m_selectionColor = QColor(100, 100, 255, 80);
    bool m_nativeText = true;
    qreal m_pageHeight = 0;
    qreal m_fitScale = 1;
    bool m_measured = false;
    QString m_loaded;
    // Written on the render thread during the sync (the GUI thread waits), read by tests after.
    int m_syncs = 0;
    int m_shapedInSync = 0;
    int m_layouts = 0;
    qreal m_layoutWidth = 0;
    QUrl m_hoveredLink;
    bool m_layoutDue = false;
    // The page shows again with no document: a restore runs at the next polish.
    bool m_restoreDue = false;
    QByteArray m_why;
    bool m_nodesDirty = false;
    // The layout runs in the worker; a result counts only when nothing changed since it was
    // asked for (its generation), and one more runs after it when something did (`m_pending`).
    LayoutWorker* m_worker = nullptr;
    quint64 m_generation = 0;
    bool m_running = false;
    bool m_pending = false;
    // While the width moves, the page keeps its scale and the text its size; the scale is set
    // again once the width settles (`m_refit`).
    bool m_keepScale = false;
    QTimer* m_refit = nullptr;
    // Images that come one after the other (a newsletter's, as the network answers) lay the
    // page out once together, not once each (`supplyImage`).
    QTimer* m_imagesSettle = nullptr;

    // The current layout's drawing, and the document it drew with its container: the pointer
    // asks the document for links and clicks. A layout of the same document at another width
    // takes the document and its container to the worker and brings them back with its result;
    // until then the page has no document, and its drawing still shows.
    std::shared_ptr<Drawing> m_drawing;
    std::shared_ptr<HtmlContainer> m_container;
    std::shared_ptr<litehtml::document> m_document;
    QSet<int> m_openQuotes;
    // The bytes of the remote images the host gave, by resolved URL, and the URLs asked of the
    // host (once each).
    QHash<QString, QByteArray> m_sources;
    QSet<QString> m_requested;
    // Remote images a layout wanted that no one was asked for yet, and whether anyone listens.
    QSet<QString> m_wanted;
    bool m_listened = true;
    void requestImages();
    // The image textures of the current layout (render thread), by image and corner radius: a
    // node rebuild (a selection) reuses them. A texture the scene graph lost (the page left the
    // window) is made again from the layout's decoded images, or, when the page dropped them
    // (`trimMemory`), from a new layout.
    QHash<QString, QSGTexture*> m_textures;
    bool m_texturesStale = false;
    // The page dropped the decoded images of the current layout (the shelf, `trimMemory`).
    bool m_imagesDropped = false;
    // The node build in progress (render thread): the next op to build and the clip nodes open.
    size_t m_buildAt = 0;
    std::vector<QSGNode*> m_buildParents;

    // The selection: text run indexes into the container's ops and characters within them, in
    // document order (`m_selectionStart` first), -1 when none.
    int m_selectionStart = -1;
    int m_selectionStartChar = 0;
    int m_selectionEnd = -1;
    int m_selectionEndChar = 0;
    Hit m_pressed;
    QPointF m_pressPoint;
    bool m_dragging = false;
};
