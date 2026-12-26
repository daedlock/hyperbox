#include "htmlcontainer.h"

#include <QtCore/QBuffer>
#include <QtCore/QByteArray>
#include <QtCore/QElapsedTimer>
#include <QtCore/QStringList>
#include <QtCore/QTextBoundaryFinder>
#include <QtCore/QtMath>
#include <QtGui/QFontDatabase>
#include <QtGui/QFontInfo>
#include <QtGui/QImageReader>

#include <algorithm>
#include <cstring>

namespace {

// `data:[<media>][;base64],<data>`: the bytes.
QByteArray dataUrlBytes(const QString& url)
{
    const int comma = url.indexOf(QLatin1Char(','));
    if (comma < 0) return {};
    const QString head = url.left(comma);
    const QByteArray body = url.mid(comma + 1).toUtf8();
    if (head.contains(QLatin1String(";base64"), Qt::CaseInsensitive))
        return QByteArray::fromBase64(body);
    return QByteArray::fromPercentEncoding(body);
}

} // namespace

HtmlContainer::HtmlContainer() = default;
HtmlContainer::~HtmlContainer() = default;

QColor HtmlContainer::color(const litehtml::web_color& c)
{
    return QColor(c.red, c.green, c.blue, c.alpha);
}

QRectF HtmlContainer::rect(const litehtml::position& p)
{
    return QRectF(p.x, p.y, p.width, p.height);
}

void HtmlContainer::fill(const QRectF& r, const QColor& c, qreal radius)
{
    if (c.alpha() == 0 || r.isEmpty()) return;
    DrawOp op;
    op.op = Op::Fill;
    op.rect = r;
    op.color = c;
    op.radius = radius;
    ops.push_back(op);
}

// Fonts

namespace {

// Fonts with the metrics of a font the mail names (fontconfig's metric aliases, as Chromium takes
// them): the page keeps its line breaks when the named font is not installed.
const QHash<QString, QStringList>& metricAliases()
{
    static const QHash<QString, QStringList> aliases = [] {
        const QStringList sans{ "Liberation Sans", "Arimo", "Nimbus Sans", "TeX Gyre Heros", "Albany" };
        const QStringList narrow{ "Liberation Sans Narrow", "Nimbus Sans Narrow" };
        const QStringList serif{ "Liberation Serif", "Tinos", "Nimbus Roman", "TeX Gyre Termes", "Thorndale" };
        const QStringList mono{ "Liberation Mono", "Cousine", "Nimbus Mono PS", "TeX Gyre Cursor", "Cumberland" };
        return QHash<QString, QStringList>{
            { "arial", sans }, { "helvetica", sans }, { "arial narrow", narrow }, { "helvetica narrow", narrow },
            { "times new roman", serif }, { "times", serif }, { "courier new", mono }, { "courier", mono },
            { "cambria", { "Caladea" } }, { "calibri", { "Carlito" } }, { "georgia", { "Gelasio" } },
            { "palatino", { "TeX Gyre Pagella", "P052" } }, { "palatino linotype", { "TeX Gyre Pagella", "P052" } },
            { "book antiqua", { "TeX Gyre Pagella", "P052" } }, { "bookman", { "URW Bookman", "TeX Gyre Bonum" } },
            { "century schoolbook", { "C059", "TeX Gyre Schola" } }, { "avant garde", { "URW Gothic", "TeX Gyre Adventor" } },
        };
    }();
    return aliases;
}

} // namespace

// The system's font for a generic family (`sans-serif`, `serif`, `monospace`). Only fontconfig
// (Linux) knows these as family names; macOS and Windows have no such family, so Qt searched its
// aliases for each one (about half a second, once per name) and then drew it, serif too, in the
// default font. The style hint's default family is the system's answer on every platform.
QString generic(QFont::StyleHint hint)
{
    QFont font;
    font.setStyleHint(hint);
    return font.defaultFamily();
}

// The font a CSS family list picks, as Chromium picks it: the first family that is installed (or
// the app's own), or one with the same metrics; a generic family ends the list. Qt would take the
// first name's nearest substitute instead (any sans for an uninstalled "Open Sans"), before a
// later name that exists. A list with no family to be had ("Open Sans", Verdana on a Linux desktop)
// reads in the browser's standard font, Times New Roman or its metric twin (Chromium's default
// for a page that names no usable font, headless Chrome measured 2026-12-06), never in the app's
// own font: the page's default stays for a mail that names no font at all.
QString HtmlContainer::family(const QString& list)
{
    const auto known = m_families.constFind(list);
    if (known != m_families.constEnd()) return *known;
    QString chosen;
    for (QString name : list.split(QLatin1Char(','))) {
        name = name.trimmed();
        if (name.startsWith(QLatin1Char('"')) || name.startsWith(QLatin1Char('\'')))
            name = name.mid(1, name.length() - 2).trimmed();
        if (name.isEmpty()) continue;
        const QString lower = name.toLower();
        if (lower == QLatin1String("monospace") || lower == QLatin1String("ui-monospace")) {
            chosen = QFontDatabase::hasFamily(QStringLiteral("Geist Mono")) ? QStringLiteral("Geist Mono") : generic(QFont::Monospace);
            break;
        }
        // A generic family is what Chromium takes for it: Arial and Times New Roman (its
        // defaults on Linux and Windows; macOS has Helvetica and Times), or their metric
        // twins, and the system's font only when neither is installed. The app's own font
        // comes through the page's `--hb-font` only.
        if (lower == QLatin1String("sans-serif") || lower == QLatin1String("system-ui") || lower == QLatin1String("ui-sans-serif")
            || lower == QLatin1String("-apple-system") || lower == QLatin1String("blinkmacsystemfont")) {
            chosen = sansFont();
            break;
        }
        if (lower == QLatin1String("serif") || lower == QLatin1String("ui-serif")) {
            chosen = standardFont();
            break;
        }
        if (QFontDatabase::hasFamily(name)) {
            chosen = name;
            break;
        }
        chosen = metricTwin(lower);
        if (!chosen.isEmpty()) break;
    }
    if (chosen.isEmpty()) chosen = list.trimmed().isEmpty() ? defaultFont.family() : standardFont();
    m_families.insert(list, chosen);
    return chosen;
}

// The installed font with the metrics of `lower` (a family name in lower case), or empty.
QString HtmlContainer::metricTwin(const QString& lower)
{
    const QStringList substitutes = metricAliases().value(lower);
    const auto found = std::find_if(substitutes.begin(), substitutes.end(), [](const QString& f) { return QFontDatabase::hasFamily(f); });
    return found != substitutes.end() ? *found : QString();
}

// The browser's standard (and serif) font: Times New Roman, its metric twin, or the system's serif.
QString HtmlContainer::standardFont()
{
    if (QFontDatabase::hasFamily(QStringLiteral("Times New Roman"))) return QStringLiteral("Times New Roman");
    const QString twin = metricTwin(QStringLiteral("times new roman"));
    return twin.isEmpty() ? generic(QFont::Serif) : twin;
}

// The browser's sans-serif font: Arial, its metric twin, or the system's sans.
QString HtmlContainer::sansFont()
{
    if (QFontDatabase::hasFamily(QStringLiteral("Arial"))) return QStringLiteral("Arial");
    const QString twin = metricTwin(QStringLiteral("arial"));
    return twin.isEmpty() ? generic(QFont::SansSerif) : twin;
}

litehtml::uint_ptr HtmlContainer::create_font(const litehtml::font_description& descr, const litehtml::document*,
                                              litehtml::font_metrics* fm)
{
    QFont font = defaultFont;
    font.setFamily(family(QString::fromStdString(descr.family)));
    font.setPixelSize(qMax(1, qRound(descr.size)));
    font.setWeight(QFont::Weight(qBound(100, descr.weight, 900)));
    font.setItalic(descr.style == litehtml::font_style_italic);
    font.setUnderline((descr.decoration_line & litehtml::text_decoration_line_underline) != 0);
    font.setStrikeOut((descr.decoration_line & litehtml::text_decoration_line_line_through) != 0);
    if (descr.letter_spacing != 0) font.setLetterSpacing(QFont::AbsoluteSpacing, descr.letter_spacing);
    Font entry{ font, QFontMetricsF(font) };
    entry.scale = descr.size < 1 ? qMax<qreal>(0, descr.size) : 1;
    const QFontMetricsF& m = entry.metrics;
    const qreal k = entry.scale;
    if (fm) {
        fm->font_size = descr.size;
        fm->ascent = m.ascent() * k;
        fm->descent = m.descent() * k;
        fm->height = (m.ascent() + m.descent()) * k;
        fm->x_height = m.xHeight() * k;
        fm->ch_width = m.horizontalAdvance(QLatin1Char('0')) * k;
        // Spaces come as their own runs, so a line's words merge into one text run with them.
        fm->draw_spaces = true;
        fm->sub_shift = m.descent() / 2 * k;
        fm->super_shift = -m.ascent() / 3 * k;
    }
    fonts.push_back(entry);
    return litehtml::uint_ptr(fonts.size()); // 1-based: 0 is litehtml's "no font"
}

void HtmlContainer::delete_font(litehtml::uint_ptr) {}

// A word ends at a space and at every other place a line may break (Unicode line breaking, as
// browsers do): after a hyphen or a dash, after a slash or a question mark in a link, between CJK
// letters. litehtml breaks lines only between its words, so with spaces alone a compound such as
// "state-of-the-art" or a long address moved down whole and left a ragged right edge, or broke
// at any letter once it was wider than the line. A soft hyphen is no break: the line would end
// without the hyphen a browser shows there.
void HtmlContainer::split_text(const char* text, const std::function<void(const char*)>& on_word,
                               const std::function<void(const char*)>& on_space)
{
    const QString s = QString::fromUtf8(text);
    const auto isSpace = [](QChar c) {
        return c == u' ' || c == u'\t' || c == u'\n' || c == u'\r' || c == u'\f';
    };
    // Every space splits too, as before: a break may be barred after one ("word !").
    qsizetype start = 0;
    const auto split = [&](qsizetype end) {
        for (qsizetype i = start; i < end; ++i) {
            if (!isSpace(s[i])) continue;
            if (i > start) on_word(s.sliced(start, i - start).toUtf8().constData());
            on_space(QString(s[i]).toUtf8().constData());
            start = i + 1;
        }
        if (end > start) on_word(s.sliced(start, end - start).toUtf8().constData());
        start = end;
    };
    QTextBoundaryFinder breaks(QTextBoundaryFinder::Line, s);
    for (qsizetype at = breaks.toNextBoundary(); at > 0 && at < s.size(); at = breaks.toNextBoundary()) {
        if (s[at - 1] != QChar(0x00AD)) split(at);
    }
    split(s.size());
}

litehtml::pixel_t HtmlContainer::text_width(const char* text, litehtml::uint_ptr hFont)
{
    if (hFont == 0 || hFont > fonts.size()) return 0;
    Font& font = fonts[hFont - 1];
    const QByteArray bytes = QByteArray::fromRawData(text, int(strlen(text)));
    const auto known = font.widths.constFind(bytes);
    if (known != font.widths.constEnd()) return *known;
    QElapsedTimer clock;
    clock.start();
    const float width = float(font.metrics.horizontalAdvance(QString::fromUtf8(bytes)) * font.scale);
    ++measures;
    measureNs += clock.nsecsElapsed();
    // A copy of the bytes as the key: litehtml's own go with the element.
    font.widths.insert(QByteArray(text, bytes.size()), width);
    return width;
}

void HtmlContainer::draw_text(litehtml::uint_ptr, const char* text, litehtml::uint_ptr hFont,
                              litehtml::web_color c, const litehtml::position& pos, bool rtl)
{
    if (hFont == 0 || hFont > fonts.size()) return;
    const QString run = QString::fromUtf8(text);
    if (run.isEmpty() || fonts[hFont - 1].scale <= 0) return;
    const int font = int(hFont) - 1;
    const QColor fill = color(c);
    // The words of a line come one by one in reading order, spaces included: contiguous runs in
    // the same font and color join, so a line is one text layout, and its shaping and its
    // bidirectional order cross the words. In a right-to-left line each word sits left of the
    // one before it.
    if (!ops.empty()) {
        DrawOp& last = ops.back();
        // litehtml places words on whole pixels, so a join may be off by one.
        const bool next = qAbs(last.rect.right() - pos.x) <= 1.5;
        const bool before = qAbs(last.rect.left() - (pos.x + pos.width)) <= 1.5;
        if (last.op == Op::Text && last.font == font && last.color == fill && last.rtl == rtl
            && qAbs(last.rect.top() - pos.y) < 0.5 && (rtl ? before || next : next)) {
            last.text += run;
            last.rect = last.rect.united(rect(pos));
            return;
        }
    }
    DrawOp op;
    op.op = Op::Text;
    op.rect = rect(pos);
    op.color = fill;
    op.text = run;
    op.font = font;
    op.rtl = rtl;
    ops.push_back(op);
}

litehtml::pixel_t HtmlContainer::pt_to_px(float pt) const
{
    return pt * 96.0f / 72.0f;
}

litehtml::pixel_t HtmlContainer::get_default_font_size() const
{
    return float(defaultFontSize);
}

const char* HtmlContainer::get_default_font_name() const
{
    const_cast<HtmlContainer*>(this)->m_defaultFamily = defaultFont.family().toStdString();
    return m_defaultFamily.c_str();
}

void HtmlContainer::draw_list_marker(litehtml::uint_ptr, const litehtml::list_marker& marker)
{
    const QColor c = color(marker.color);
    const QRectF box = rect(marker.pos);
    switch (marker.marker_type) {
    case litehtml::list_style_type_none:
        return;
    case litehtml::list_style_type_circle:
    case litehtml::list_style_type_disc:
        fill(box, c, box.width() / 2);
        return;
    case litehtml::list_style_type_square:
        fill(box, c, 0);
        return;
    default:
        break;
    }
    // Numbers and letters: a text run in the marker's font.
    if (marker.font == 0 || marker.font > fonts.size()) return;
    DrawOp op;
    op.op = Op::Text;
    op.text = QString::number(marker.index) + QLatin1Char('.');
    op.font = int(marker.font) - 1;
    op.color = c;
    const qreal width = fonts[op.font].metrics.horizontalAdvance(op.text);
    op.rect = QRectF(box.right() - width, box.top(), width, box.height());
    ops.push_back(op);
}

// Images

namespace {

// A part of the mail itself (`cid:`, RFC 2392): the host finds it in the mail or, for a quote, in
// an earlier mail of the thread.
bool isPart(const QString& key)
{
    return key.startsWith(QLatin1String("cid:"), Qt::CaseInsensitive);
}

// The box of a part the host could not find, when the page gives the image no size.
constexpr QSize PART_PLACEHOLDER(120, 80);

} // namespace

bool HtmlContainer::partMissing(const QString& key)
{
    // No bytes measure 0 x 0, a valid size.
    return isPart(key) && sources.contains(key) && imageSize(key).isEmpty();
}

QUrl HtmlContainer::resolve(const QString& src, const QString& base) const
{
    const QUrl url(src.trimmed());
    if (!url.isRelative() || base.isEmpty()) return url;
    return QUrl(base).resolved(url);
}

QString HtmlContainer::imageKey(const char* src, const char* baseurl) const
{
    const QString source = QString::fromUtf8(src);
    if (source.startsWith(QLatin1String("data:"), Qt::CaseInsensitive)) return source;
    return resolve(source, baseurl ? QString::fromUtf8(baseurl) : QString::fromStdString(m_baseUrl)).toString();
}

void HtmlContainer::load_image(const char* src, const char* baseurl, bool)
{
    const QString key = imageKey(src, baseurl);
    if (key.isEmpty() || sources.contains(key) || m_requested.contains(key)) return;
    if (key.startsWith(QLatin1String("data:"), Qt::CaseInsensitive)) {
        sources.insert(key, dataUrlBytes(key));
        return;
    }
    const QUrl url(key);
    // The mail's own part: whatever the remote image policy, as it loads nothing from the network.
    if (isPart(key)) {
        m_requested.insert(key);
        if (fetchImage) fetchImage(url);
        return;
    }
    const QString scheme = url.scheme().toLower();
    // Nothing but images, and those only when the user allows them (html.rs: the content policy).
    if (!remoteImages || (scheme != QLatin1String("http") && scheme != QLatin1String("https"))) return;
    m_requested.insert(key);
    if (fetchImage) fetchImage(url);
}

// A phone that was held upright saves its photo on its side, with a note that says how to turn it.
// Qt gives and takes the sizes of the file, before the turn.
static bool liesOnSide(const QImageReader& reader)
{
    return reader.transformation().testFlag(QImageIOHandler::TransformationRotate90);
}

QSize HtmlContainer::imageSize(const QString& key)
{
    const auto known = sizes.constFind(key);
    if (known != sizes.constEnd()) return *known;
    const auto bytes = sources.constFind(key);
    if (bytes == sources.constEnd()) return {};
    QBuffer header;
    header.setData(*bytes);
    QImageReader reader(&header);
    QSize size = reader.size();
    if (liesOnSide(reader)) size.transpose();
    if (!size.isValid()) {
        // A format that gives no size before it decodes.
        QBuffer whole;
        whole.setData(*bytes);
        size = QImageReader(&whole).read().size();
    }
    sizes.insert(key, size);
    return size;
}

void HtmlContainer::decodeDrawn(qreal scale, const QHash<QString, QImage>& decoded)
{
    QHash<QString, QSizeF> shown;
    for (const auto& op : ops) {
        if (op.op != Op::Image) continue;
        QSizeF& size = shown[op.image];
        size = size.expandedTo(op.rect.size() * scale);
    }
    images.clear();
    for (auto it = shown.cbegin(); it != shown.cend(); ++it) {
        const QSize natural = imageSize(it.key());
        if (!natural.isValid() || it->isEmpty()) continue;
        const qreal factor = qMin<qreal>(1, qMax(it->width() / natural.width(), it->height() / natural.height()));
        const QSize target = factor < 1 ? QSize(qMax(1, qCeil(natural.width() * factor)), qMax(1, qCeil(natural.height() * factor)))
                                        : natural;
        const auto kept = decoded.constFind(it.key());
        if (kept != decoded.constEnd() && kept->size() == target) {
            images.insert(it.key(), *kept);
            continue;
        }
        QBuffer buffer;
        buffer.setData(sources.value(it.key()));
        QImageReader reader(&buffer);
        reader.setAutoTransform(true);
        if (factor < 1) reader.setScaledSize(liesOnSide(reader) ? target.transposed() : target);
        QImage image = reader.read();
        if (image.isNull()) continue;
        // A palette PNG with transparency or a grayscale one draws with its alpha, as the rest.
        image.convertTo(QImage::Format_ARGB32_Premultiplied);
        images.insert(it.key(), image);
    }
}

HtmlContainer::ShapedRuns HtmlContainer::shapeText(const ShapedRuns& previous)
{
    ShapedRuns shaped;
    for (auto& op : ops) {
        if (op.op != Op::Text || op.font < 0 || op.font >= int(fonts.size())) continue;
        const QFont& font = fonts[op.font].font;
        const QString key = font.key() + QLatin1Char(op.rtl ? 'r' : 'l') + op.text;
        if (const auto kept = previous.constFind(key); kept != previous.constEnd()) {
            op.layout = *kept;
            shaped.insert(key, op.layout);
            continue;
        }
        auto layout = std::make_shared<QTextLayout>(op.text, font);
        // The shaped glyphs stay: without the cache, every reader of the layout shapes again.
        layout->setCacheEnabled(true);
        // A line's words are one run: Qt orders its scripts by the block's direction, as a
        // browser does; left to itself it would take the first word's.
        QTextOption option;
        option.setTextDirection(op.rtl ? Qt::RightToLeft : Qt::LeftToRight);
        layout->setTextOption(option);
        layout->beginLayout();
        QTextLine line = layout->createLine();
        line.setLineWidth(1e6);
        line.setPosition(QPointF(0, 0));
        layout->endLayout();
        op.layout = std::move(layout);
        shaped.insert(key, op.layout);
    }
    return shaped;
}

void HtmlContainer::get_image_size(const char* src, const char* baseurl, litehtml::size& sz)
{
    const QString key = imageKey(src, baseurl);
    const QSize size = partMissing(key) ? PART_PLACEHOLDER : imageSize(key);
    sz.width = size.isValid() ? float(size.width()) : 0;
    sz.height = size.isValid() ? float(size.height()) : 0;
}

// A scheme the page never loads and a `data:` URL that is no image: the element shows its alt
// text. A remote image is blocked or on its way, never missing: nothing shows in its place. A
// `cid:` part is on its way, and one the host cannot find draws a placeholder (`draw_image`), never
// its alt text: Outlook's is the part's file name (image001.png), which says nothing.
bool HtmlContainer::image_missing(const char* src, const char* baseurl)
{
    const QString key = imageKey(src, baseurl);
    if (key.startsWith(QLatin1String("data:"), Qt::CaseInsensitive)) {
        load_image(src, baseurl, false);
        return !imageSize(key).isValid();
    }
    const QString scheme = QUrl(key).scheme().toLower();
    return scheme != QLatin1String("http") && scheme != QLatin1String("https") && !isPart(key);
}

void HtmlContainer::draw_image(litehtml::uint_ptr, const litehtml::background_layer& layer, const std::string& url,
                               const std::string& base_url)
{
    const QString key = imageKey(url.c_str(), base_url.empty() ? nullptr : base_url.c_str());
    if (partMissing(key)) {
        // A quiet box in the image's place, readable on a light and a dark page.
        DrawOp box;
        box.op = Op::Fill;
        box.rect = rect(layer.border_box);
        box.radius = qMax<qreal>(6, radiusOf(layer.border_radius));
        box.color = QColor(128, 128, 128, 26);
        box.penWidth = 1;
        box.penColor = QColor(128, 128, 128, 77);
        ops.push_back(box);
        return;
    }
    if (!imageSize(key).isValid()) return;
    DrawOp op;
    op.op = Op::Image;
    op.image = key;
    op.rect = rect(layer.origin_box);
    // A background that repeats fills its box with the image at its size; a tiled draw is not
    // worth its cost for mail, so it shows once, stretched to the box (what Geary's CSS does to
    // most backgrounds anyway).
    const QRectF clip = rect(layer.clip_box);
    if (op.rect.isEmpty()) op.rect = clip;
    op.radius = radiusOf(layer.border_radius);
    DrawOp push;
    push.op = Op::ClipPush;
    push.rect = clip;
    DrawOp pop;
    pop.op = Op::ClipPop;
    ops.push_back(push);
    ops.push_back(op);
    ops.push_back(pop);
}

// Fills and borders

qreal HtmlContainer::radiusOf(const litehtml::border_radiuses& r)
{
    return qMax(qMax(r.top_left_x, r.top_right_x), qMax(r.bottom_left_x, r.bottom_right_x));
}

void HtmlContainer::draw_solid_fill(litehtml::uint_ptr, const litehtml::background_layer& layer,
                                    const litehtml::web_color& c)
{
    fill(rect(layer.border_box), color(c), radiusOf(layer.border_radius));
}

void HtmlContainer::draw_linear_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                                         const litehtml::background_layer::linear_gradient& gradient)
{
    // The stops along the box, vertical or horizontal (whichever the gradient's line is closer
    // to): the scene graph's rectangle draws those two directions.
    if (gradient.color_points.empty()) return;
    DrawOp op;
    op.op = Op::Fill;
    op.rect = rect(layer.border_box);
    op.radius = radiusOf(layer.border_radius);
    const float dx = gradient.end.x - gradient.start.x, dy = gradient.end.y - gradient.start.y;
    op.vertical = qAbs(dy) >= qAbs(dx);
    const bool reversed = op.vertical ? dy < 0 : dx < 0;
    for (const auto& point : gradient.color_points) {
        const qreal at = qBound<qreal>(0, point.offset, 1);
        op.stops.append({ reversed ? 1 - at : at, color(point.color) });
    }
    if (reversed) std::reverse(op.stops.begin(), op.stops.end());
    op.color = op.stops.first().second;
    ops.push_back(op);
}

void HtmlContainer::draw_radial_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                                         const litehtml::background_layer::radial_gradient& gradient)
{
    if (gradient.color_points.empty()) return;
    fill(rect(layer.border_box), color(gradient.color_points.front().color), 0);
}

void HtmlContainer::draw_conic_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                                        const litehtml::background_layer::conic_gradient& gradient)
{
    if (gradient.color_points.empty()) return;
    fill(rect(layer.border_box), color(gradient.color_points.front().color), 0);
}

void HtmlContainer::draw_borders(litehtml::uint_ptr, const litehtml::borders& b, const litehtml::position& pos,
                                 bool)
{
    const QRectF box = rect(pos);
    const auto drawn = [](const litehtml::border& edge) {
        return edge.width > 0 && edge.style != litehtml::border_style_none && edge.style != litehtml::border_style_hidden;
    };
    const auto same = [](const litehtml::border& a, const litehtml::border& b) {
        return a.width == b.width && a.color == b.color && a.style == b.style;
    };
    // One border all around with rounded corners: a pen on a rounded rectangle (a button, a card).
    if (drawn(b.top) && same(b.top, b.right) && same(b.top, b.bottom) && same(b.top, b.left) && radiusOf(b.radius) > 0) {
        DrawOp op;
        op.op = Op::Fill;
        op.rect = box;
        op.color = Qt::transparent;
        op.radius = radiusOf(b.radius);
        op.penWidth = b.top.width;
        op.penColor = color(b.top.color);
        ops.push_back(op);
        return;
    }
    const auto side = [&](const litehtml::border& edge, const QRectF& r) {
        if (edge.width <= 0 || edge.style == litehtml::border_style_none || edge.style == litehtml::border_style_hidden)
            return;
        fill(r, color(edge.color), 0);
    };
    side(b.top, QRectF(box.left(), box.top(), box.width(), b.top.width));
    side(b.bottom, QRectF(box.left(), box.bottom() - b.bottom.width, box.width(), b.bottom.width));
    side(b.left, QRectF(box.left(), box.top(), b.left.width, box.height()));
    side(b.right, QRectF(box.right() - b.right.width, box.top(), b.right.width, box.height()));
}

// The document

void HtmlContainer::set_caption(const char*) {}

void HtmlContainer::set_base_url(const char* base_url)
{
    m_baseUrl = base_url ? base_url : "";
}

void HtmlContainer::link(const std::shared_ptr<litehtml::document>&, const litehtml::element::ptr&) {}

void HtmlContainer::on_anchor_click(const char* url, const litehtml::element::ptr&)
{
    if (anchorClicked) anchorClicked(resolve(QString::fromUtf8(url), QString::fromStdString(m_baseUrl)));
}

bool HtmlContainer::on_element_click(const litehtml::element::ptr& el)
{
    // A click on a folded quote's summary (html.rs: `details.hb-quote` with `id="hb-quote-N"`).
    for (litehtml::element::ptr at = el; at; at = at->parent()) {
        const char* tag = at->get_tagName();
        if (tag && std::strcmp(tag, "details") == 0) {
            const QString id = QString::fromUtf8(at->get_attr("id", ""));
            if (!id.startsWith(QLatin1String("hb-quote-"))) return false;
            bool ok = false;
            const int index = id.mid(9).toInt(&ok);
            if (ok && quoteToggled) quoteToggled(index);
            return ok;
        }
    }
    return false;
}

void HtmlContainer::on_mouse_event(const litehtml::element::ptr&, litehtml::mouse_event) {}

QUrl HtmlContainer::linkOf(const litehtml::element::ptr& el) const
{
    for (litehtml::element::ptr at = el; at; at = at->parent()) {
        const char* tag = at->get_tagName();
        if (tag && std::strcmp(tag, "a") == 0) {
            const char* href = at->get_attr("href");
            return href && *href ? resolve(QString::fromUtf8(href), QString::fromStdString(m_baseUrl)) : QUrl();
        }
    }
    return {};
}

void HtmlContainer::set_cursor(const char*) {}

void HtmlContainer::transform_text(litehtml::string& text, litehtml::text_transform tt)
{
    QString s = QString::fromStdString(text);
    switch (tt) {
    case litehtml::text_transform_capitalize:
        if (!s.isEmpty()) s[0] = s[0].toUpper();
        break;
    case litehtml::text_transform_uppercase:
        s = s.toUpper();
        break;
    case litehtml::text_transform_lowercase:
        s = s.toLower();
        break;
    default:
        return;
    }
    text = s.toStdString();
}

void HtmlContainer::import_css(litehtml::string& text, const litehtml::string&, litehtml::string&)
{
    // Nothing loads from the network but images (html.rs): an imported sheet stays empty.
    text.clear();
}

void HtmlContainer::set_clip(const litehtml::position& pos, const litehtml::border_radiuses& radius)
{
    DrawOp op;
    op.op = Op::ClipPush;
    op.rect = rect(pos);
    op.radius = radiusOf(radius);
    ops.push_back(op);
}

void HtmlContainer::del_clip()
{
    DrawOp op;
    op.op = Op::ClipPop;
    ops.push_back(op);
}

void HtmlContainer::get_viewport(litehtml::position& out) const
{
    out = litehtml::position(float(viewport.x()), float(viewport.y()), float(viewport.width()), float(viewport.height()));
}

litehtml::element::ptr HtmlContainer::create_element(const char*, const litehtml::string_map&,
                                                     const std::shared_ptr<litehtml::document>&)
{
    return nullptr;
}

void HtmlContainer::get_media_features(litehtml::media_features& media) const
{
    media.type = litehtml::media_type_screen;
    media.width = float(viewport.width());
    media.height = float(viewport.height());
    media.device_width = float(screen.width());
    media.device_height = float(screen.height());
    media.color = 8;
    media.monochrome = 0;
    media.color_index = 256;
    media.resolution = 96;
}

void HtmlContainer::get_language(litehtml::string& language, litehtml::string& culture) const
{
    language = "en";
    culture = "";
}
