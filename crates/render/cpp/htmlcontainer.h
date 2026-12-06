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

#include <litehtml.h>

#include <functional>
#include <memory>
#include <vector>

// What litehtml asks of its host while it lays out and draws a mail (docs/adr/0022). Fonts and
// text metrics come from Qt's font engine, so the page measures as the rest of the app does;
// images decode from `data:` URLs at once and come from the host for the rest (`supplyImage`);
// drawing records a list of operations (`ops`) in document order, which MailDocument turns into
// scene graph nodes. The container never paints by itself.
class HtmlContainer : public litehtml::document_container {
public:
    struct Font {
        QFont font;
        QFontMetricsF metrics;
        // Each word's advance, measured once: litehtml asks for a word's width on every pass of
        // a layout (a table lays its cells out three times).
        QHash<QString, float> widths;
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
        // Text: the run and its font (an index into `fonts`), `rect` is the run's box.
        QString text;
        int font = -1;
        // Image: the key in `images`.
        QString image;
    };

    HtmlContainer();
    ~HtmlContainer() override;

    // The page's own settings.
    QFont defaultFont;
    int defaultFontSize = 14;
    // The width the document lays out at, and the viewport the media queries see.
    QRectF viewport;
    QSizeF screen;
    // Remote images may load (`http:`, `https:`). Without this, only `data:` images exist.
    bool remoteImages = false;
    // A remote image the page needs and `images` does not hold (once per URL in a layout).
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
    QHash<QString, QImage> images;

    // Decoded for the scene graph: one premultiplied 32-bit format, whatever the file had; null
    // when the bytes are no image.
    static QImage decoded(const QByteArray& bytes);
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
                   const litehtml::position& pos) override;
    litehtml::pixel_t pt_to_px(float pt) const override;
    litehtml::pixel_t get_default_font_size() const override;
    const char* get_default_font_name() const override;
    void draw_list_marker(litehtml::uint_ptr hdc, const litehtml::list_marker& marker) override;
    void load_image(const char* src, const char* baseurl, bool redraw_on_ready) override;
    void get_image_size(const char* src, const char* baseurl, litehtml::size& sz) override;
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
    void split_text(const char* text, const std::function<void(const char*)>& on_word,
                    const std::function<void(const char*)>& on_space) override;

private:
    static QColor color(const litehtml::web_color& c);
    static QRectF rect(const litehtml::position& p);
    void fill(const QRectF& r, const QColor& c, qreal radius);
    static qreal radiusOf(const litehtml::border_radiuses& r);
    QString imageKey(const char* src, const char* baseurl) const;

    std::string m_baseUrl;
    std::string m_defaultFamily;
    QSet<QString> m_requested;
    int m_quoteClicks = 0;
};
