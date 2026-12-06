#pragma once

#include <QtCore/QHash>
#include <QtCore/QRectF>
#include <QtCore/QSet>
#include <QtCore/QString>
#include <QtCore/QUrl>
#include <QtGui/QColor>
#include <QtGui/QFont>
#include <QtGui/QFontMetricsF>
#include <QtGui/QGradient>
#include <QtGui/QImage>
#include <QtGui/QTextLayout>

#include <litehtml.h>

#include <functional>
#include <memory>
#include <vector>

// What litehtml asks of its host while it lays out and draws a mail (docs/adr/0022). Fonts and
// text metrics come from Qt's font engine, so the page measures as the rest of the app does;
// an image is its bytes (a `data:` URL's, or the host's for the rest: `sources`), measured from its
// header and decoded only after a draw, at the size it shows (`decodeDrawn`); drawing records a
// list of operations (`ops`) in document order, which MailDocument turns into
// scene graph nodes. The container never paints by itself.
class HtmlContainer : public litehtml::document_container {
public:
    struct Font {
        QFont font;
        QFontMetricsF metrics;
        // Each word's advance, measured once: litehtml asks for a word's width on every pass of
        // a layout (a table lays its cells out three times). By the word's UTF-8 bytes, as
        // litehtml gives them: a lookup then makes no string (40,000 lookups lay out a long
        // newsletter).
        QHash<QByteArray, float> widths;
        // A font under 1 px (`font-size: 0`, how mail closes the gaps between columns) measures
        // at its own size: Qt has no font smaller than 1 px, so its metrics scale by this.
        qreal scale = 1;
    };
    enum class Op { Text, Fill, Image, ClipPush, ClipPop };
    struct DrawOp {
        Op op = Op::Fill;
        QRectF rect;
        QColor color;
        qreal radius = 0;
        // Fill: a gradient over the box in place of the color (empty: the color), and a pen (a
        // border of one width and color on all sides, 0: none).
        QGradientStops stops;
        bool vertical = true;
        qreal penWidth = 0;
        QColor penColor;
        // Text: the run and its font (an index into `fonts`), `rect` is the run's box; `rtl`
        // when its block reads right to left (the run's words then come in reading order,
        // each placed left of the one before).
        QString text;
        int font = -1;
        bool rtl = false;
        // The run shaped (`shapeText`): its glyphs, ready for a text node, a hit test or a probe.
        std::shared_ptr<QTextLayout> layout;
        // Image: the key in `sources` and `images`.
        QString image;
    };

    HtmlContainer();
    ~HtmlContainer() override;

    // The document this container parsed, and the page's own settings (what a layout of the same
    // document at another width may reuse).
    QString html;
    QFont defaultFont;
    int defaultFontSize = 14;
    // The width the document lays out at, and the viewport the media queries see.
    QRectF viewport;
    QSizeF screen;
    // Remote images may load (`http:`, `https:`). Without this, only `data:` images exist.
    bool remoteImages = false;
    // A remote image the page needs and `sources` does not hold (once per URL in a layout).
    std::function<void(const QUrl&)> fetchImage;
    // A link the user clicked.
    std::function<void(const QUrl&)> anchorClicked;
    // The user clicked a quote fold's summary (the n-th `details.hb-quote` of the document).
    std::function<void(int)> quoteToggled;

    // The document's direction (`dir="rtl"` on html or body): the lines' base direction.
    bool rtl = false;
    // The recorded drawing of the last `draw`.
    std::vector<DrawOp> ops;
    // How often litehtml measured text, and how long that took (the layout log).
    int measures = 0;
    qint64 measureNs = 0;
    std::vector<Font> fonts;
    // The images by key (a `data:` URL or the resolved URL): their bytes, the size their file
    // gives (invalid: no image), and after `decodeDrawn` the drawn ones decoded.
    QHash<QString, QByteArray> sources;
    QHash<QString, QSize> sizes;
    QHash<QString, QImage> images;

    // The font family a CSS family list resolves to (see the .cpp), cached per list.
    QString family(const QString& list);
    // The size the image's file gives, read from its header once; invalid when it is no image.
    QSize imageSize(const QString& key);
    // Decodes each image the last draw used, at the size it shows at `scale` (device px per
    // page px), never above its own: a 1200 px picture drawn at 600 holds a quarter of the
    // memory. One premultiplied 32-bit format, whatever the file had. An image `decoded` holds
    // at that size already (the last layout's) is taken as it is: a page lays out again for
    // each image that comes, and decoding every image each time was the layout's largest part.
    void decodeDrawn(qreal scale, const QHash<QString, QImage>& decoded = {});
    // The shaped runs by font, direction and text.
    using ShapedRuns = QHash<QString, std::shared_ptr<QTextLayout>>;
    // Shapes every text run of the last draw into its `layout`, here in the layout thread: the
    // scene graph's sync then only turns glyphs into nodes, and a 700-run page no longer holds
    // the GUI thread for 70 ms (`updatePaintNode` runs with the GUI thread blocked). A run the
    // last layout shaped (`previous`) keeps its glyphs: a new width moves the runs of a
    // fixed-width page and changes few of a flowing one. Returns this draw's runs.
    ShapedRuns shapeText(const ShapedRuns& previous = {});
    QString baseUrl() const { return QString::fromStdString(m_baseUrl); }
    QUrl resolve(const QString& src, const QString& base) const;
    // The link of an element or of its nearest ancestor anchor; empty when none.
    QUrl linkOf(const litehtml::element::ptr& el) const;

    // litehtml::document_container
    litehtml::uint_ptr create_font(const litehtml::font_description& descr, const litehtml::document* doc,
                                   litehtml::font_metrics* fm) override;
    void delete_font(litehtml::uint_ptr hFont) override;
    litehtml::pixel_t text_width(const char* text, litehtml::uint_ptr hFont) override;
    void draw_text(litehtml::uint_ptr hdc, const char* text, litehtml::uint_ptr hFont, litehtml::web_color color,
                   const litehtml::position& pos, bool rtl) override;
    litehtml::pixel_t pt_to_px(float pt) const override;
    litehtml::pixel_t get_default_font_size() const override;
    const char* get_default_font_name() const override;
    void draw_list_marker(litehtml::uint_ptr hdc, const litehtml::list_marker& marker) override;
    void load_image(const char* src, const char* baseurl, bool redraw_on_ready) override;
    void get_image_size(const char* src, const char* baseurl, litehtml::size& sz) override;
    bool image_missing(const char* src, const char* baseurl) override;
    void draw_image(litehtml::uint_ptr hdc, const litehtml::background_layer& layer, const std::string& url,
                    const std::string& base_url) override;
    void draw_solid_fill(litehtml::uint_ptr hdc, const litehtml::background_layer& layer,
                         const litehtml::web_color& color) override;
    void draw_linear_gradient(litehtml::uint_ptr hdc, const litehtml::background_layer& layer,
                              const litehtml::background_layer::linear_gradient& gradient) override;
    void draw_radial_gradient(litehtml::uint_ptr hdc, const litehtml::background_layer& layer,
                              const litehtml::background_layer::radial_gradient& gradient) override;
    void draw_conic_gradient(litehtml::uint_ptr hdc, const litehtml::background_layer& layer,
                             const litehtml::background_layer::conic_gradient& gradient) override;
    void draw_borders(litehtml::uint_ptr hdc, const litehtml::borders& borders, const litehtml::position& draw_pos,
                      bool root) override;
    void set_caption(const char* caption) override;
    void set_base_url(const char* base_url) override;
    void link(const std::shared_ptr<litehtml::document>& doc, const litehtml::element::ptr& el) override;
    void on_anchor_click(const char* url, const litehtml::element::ptr& el) override;
    bool on_element_click(const litehtml::element::ptr& el) override;
    void on_mouse_event(const litehtml::element::ptr& el, litehtml::mouse_event event) override;
    void set_cursor(const char* cursor) override;
    void transform_text(litehtml::string& text, litehtml::text_transform tt) override;
    void import_css(litehtml::string& text, const litehtml::string& url, litehtml::string& baseurl) override;
    void set_clip(const litehtml::position& pos, const litehtml::border_radiuses& bdr_radius) override;
    void del_clip() override;
    void get_viewport(litehtml::position& viewport) const override;
    litehtml::element::ptr create_element(const char* tag_name, const litehtml::string_map& attributes,
                                          const std::shared_ptr<litehtml::document>& doc) override;
    void get_media_features(litehtml::media_features& media) const override;
    void get_language(litehtml::string& language, litehtml::string& culture) const override;

private:
    static QColor color(const litehtml::web_color& c);
    static QRectF rect(const litehtml::position& p);
    void fill(const QRectF& r, const QColor& c, qreal radius);
    static qreal radiusOf(const litehtml::border_radiuses& r);
    QString imageKey(const char* src, const char* baseurl) const;
    static QString metricTwin(const QString& lower);
    static QString standardFont();
    static QString sansFont();

    std::string m_baseUrl;
    std::string m_defaultFamily;
    QSet<QString> m_requested;
    QHash<QString, QString> m_families;
    int m_quoteClicks = 0;
};
