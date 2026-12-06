#include "htmlcontainer.h"

#include <QtCore/QByteArray>
#include <QtCore/QElapsedTimer>
#include <QtCore/QStringList>
#include <QtGui/QFontDatabase>
#include <QtGui/QFontInfo>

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

litehtml::uint_ptr HtmlContainer::create_font(const litehtml::font_description& descr, const litehtml::document*,
                                              litehtml::font_metrics* fm)
{
    QFont font = defaultFont;
    QStringList families;
    for (QString family : QString::fromStdString(descr.family).split(QLatin1Char(','))) {
        family = family.trimmed();
        if (family.startsWith(QLatin1Char('"')) || family.startsWith(QLatin1Char('\'')))
            family = family.mid(1, family.length() - 2).trimmed();
        if (family.isEmpty()) continue;
        const QString lower = family.toLower();
        // The generic families map to the app's own and the system's.
        if (lower == QLatin1String("monospace") || lower == QLatin1String("ui-monospace"))
            families << QStringLiteral("Geist Mono") << QStringLiteral("monospace");
        // A generic family is the system's, as a browser resolves it; the app's own font comes
        // through the page's `--hb-font` only.
        else if (lower == QLatin1String("sans-serif") || lower == QLatin1String("system-ui")
                 || lower == QLatin1String("ui-sans-serif"))
            families << QStringLiteral("sans-serif");
        else if (lower == QLatin1String("serif"))
            families << QStringLiteral("serif");
        else
            families << family;
    }
    if (families.isEmpty()) families << defaultFont.family();
    font.setFamilies(families);
    font.setPixelSize(qMax(1, qRound(descr.size)));
    font.setWeight(QFont::Weight(qBound(100, descr.weight, 900)));
    font.setItalic(descr.style == litehtml::font_style_italic);
    font.setUnderline((descr.decoration_line & litehtml::text_decoration_line_underline) != 0);
    font.setStrikeOut((descr.decoration_line & litehtml::text_decoration_line_line_through) != 0);
    if (descr.letter_spacing != 0) font.setLetterSpacing(QFont::AbsoluteSpacing, descr.letter_spacing);
    Font entry{ font, QFontMetricsF(font) };
    const QFontMetricsF& m = entry.metrics;
    if (fm) {
        fm->font_size = descr.size;
        fm->ascent = m.ascent();
        fm->descent = m.descent();
        fm->height = m.ascent() + m.descent();
        fm->x_height = m.xHeight();
        fm->ch_width = m.horizontalAdvance(QLatin1Char('0'));
        // Spaces come as their own runs, so a line's words merge into one text run with them.
        fm->draw_spaces = true;
        fm->sub_shift = m.descent() / 2;
        fm->super_shift = -m.ascent() / 3;
    }
    fonts.push_back(entry);
    return litehtml::uint_ptr(fonts.size()); // 1-based: 0 is litehtml's "no font"
}

void HtmlContainer::delete_font(litehtml::uint_ptr) {}

litehtml::pixel_t HtmlContainer::text_width(const char* text, litehtml::uint_ptr hFont)
{
    if (hFont == 0 || hFont > fonts.size()) return 0;
    Font& font = fonts[hFont - 1];
    const QString word = QString::fromUtf8(text);
    const auto known = font.widths.constFind(word);
    if (known != font.widths.constEnd()) return *known;
    QElapsedTimer clock;
    clock.start();
    const float width = float(font.metrics.horizontalAdvance(word));
    ++measures;
    measureNs += clock.nsecsElapsed();
    font.widths.insert(word, width);
    return width;
}

void HtmlContainer::draw_text(litehtml::uint_ptr, const char* text, litehtml::uint_ptr hFont,
                              litehtml::web_color c, const litehtml::position& pos)
{
    if (hFont == 0 || hFont > fonts.size()) return;
    const QString run = QString::fromUtf8(text);
    if (run.isEmpty()) return;
    const int font = int(hFont) - 1;
    const QColor fill = color(c);
    // The words of a line come one by one, spaces included: contiguous runs in the same font and
    // color join, so a line is one text layout, and its shaping crosses the words.
    if (!ops.empty()) {
        DrawOp& last = ops.back();
        // litehtml places words on whole pixels, so a join may be off by one.
        if (last.op == Op::Text && last.font == font && last.color == fill && qAbs(last.rect.top() - pos.y) < 0.5
            && qAbs(last.rect.right() - pos.x) <= 1.5) {
            last.text += run;
            last.rect.setRight(pos.x + pos.width);
            return;
        }
    }
    DrawOp op;
    op.op = Op::Text;
    op.rect = rect(pos);
    op.color = fill;
    op.text = run;
    op.font = font;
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
    if (key.isEmpty() || images.contains(key) || m_requested.contains(key)) return;
    if (key.startsWith(QLatin1String("data:"), Qt::CaseInsensitive)) {
        images.insert(key, decoded(dataUrlBytes(key)));
        return;
    }
    const QUrl url(key);
    const QString scheme = url.scheme().toLower();
    // Nothing but images, and those only when the user allows them (html.rs: the content policy).
    if (!remoteImages || (scheme != QLatin1String("http") && scheme != QLatin1String("https"))) return;
    m_requested.insert(key);
    if (fetchImage) fetchImage(url);
}

// One premultiplied 32-bit format, whatever the file had (a palette PNG with transparency, a
// grayscale one), so every texture draws with its alpha.
QImage HtmlContainer::decoded(const QByteArray& bytes)
{
    const QImage image = QImage::fromData(bytes);
    if (image.isNull()) return image;
    return image.convertToFormat(QImage::Format_ARGB32_Premultiplied);
}

void HtmlContainer::get_image_size(const char* src, const char* baseurl, litehtml::size& sz)
{
    const auto it = images.constFind(imageKey(src, baseurl));
    if (it == images.constEnd() || it->isNull()) {
        sz.width = 0;
        sz.height = 0;
        return;
    }
    sz.width = float(it->width());
    sz.height = float(it->height());
}

void HtmlContainer::draw_image(litehtml::uint_ptr, const litehtml::background_layer& layer, const std::string& url,
                               const std::string& base_url)
{
    const QString key = imageKey(url.c_str(), base_url.empty() ? nullptr : base_url.c_str());
    const auto it = images.constFind(key);
    if (it == images.constEnd() || it->isNull()) return;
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

// litehtml's own split, with one change: a word longer than a line's worth of letters comes as
// pieces, which lay out as one word while they fit and break between pieces when they do not
// (`overflow-wrap: break-word`, which litehtml does not do). Only plain Latin text is cut: a word
// in a script that joins its letters (Arabic) keeps its shape. As litehtml does, every whitespace
// character is a space of its own (a newline breaks a `pre-wrap` line), and a CJK letter is a
// word of its own.
void HtmlContainer::split_text(const char* text, const std::function<void(const char*)>& on_word,
                               const std::function<void(const char*)>& on_space)
{
    constexpr int LONG = 24, PIECE = 8;
    const QString all = QString::fromUtf8(text);
    QString word;
    const auto flushWord = [&] {
        if (word.isEmpty()) return;
        const bool latin = word.length() > LONG && std::all_of(word.cbegin(), word.cend(), [](QChar c) { return c.unicode() < 0x250; });
        if (!latin) {
            on_word(word.toUtf8().constData());
        } else {
            for (int at = 0; at < word.length(); at += PIECE) on_word(word.mid(at, PIECE).toUtf8().constData());
        }
        word.clear();
    };
    for (QChar c : all) {
        const ushort u = c.unicode();
        if (u == ' ' || u == '\t' || u == '\n' || u == '\r' || u == '\f') {
            flushWord();
            on_space(QString(c).toUtf8().constData());
        } else if (u >= 0x4E00 && u <= 0x9FCC) {
            flushWord();
            on_word(QString(c).toUtf8().constData());
        } else {
            word += c;
        }
    }
    flushWord();
}

void HtmlContainer::get_language(litehtml::string& language, litehtml::string& culture) const
{
    language = "en";
    culture = "";
}
