#include "richtextformatter.h"

#include <QtCore/QMimeData>
#include <QtGui/QAbstractTextDocumentLayout>
#include <QtGui/QClipboard>
#include <QtGui/QFontDatabase>
#include <QtGui/QFontInfo>
#include <QtGui/QGuiApplication>
#include <QtGui/QTextBlock>
#include <QtGui/QTextDocument>
#include <QtGui/QTextDocumentFragment>
#include <QtGui/QTextList>

#include <algorithm>

namespace {

// Blocks keep no margins of their own: the editor's lines sit at the line height, as the mail's
// divs do.
const char *StyleSheet = "p, div, ul, ol, li, pre, h1, h2, h3, h4, h5, h6 { margin-top: 0; margin-bottom: 0; }"
                         " blockquote { margin: 0 0 0 14px; }";

bool isOrdered(QTextListFormat::Style style)
{
    switch (style) {
    case QTextListFormat::ListDecimal:
    case QTextListFormat::ListLowerAlpha:
    case QTextListFormat::ListUpperAlpha:
    case QTextListFormat::ListLowerRoman:
    case QTextListFormat::ListUpperRoman:
        return true;
    default:
        return false;
    }
}

// Bullets change shape and numbers change kind with the level, as mail programs draw nested lists.
QTextListFormat::Style listStyle(bool ordered, int level)
{
    if (ordered)
        return level == 1 ? QTextListFormat::ListDecimal : level == 2 ? QTextListFormat::ListLowerAlpha : QTextListFormat::ListLowerRoman;
    return level == 1 ? QTextListFormat::ListDisc : level == 2 ? QTextListFormat::ListCircle : QTextListFormat::ListSquare;
}

const char *cssStyle(QTextListFormat::Style style)
{
    switch (style) {
    case QTextListFormat::ListDecimal: return "decimal";
    case QTextListFormat::ListLowerAlpha: return "lower-alpha";
    case QTextListFormat::ListUpperAlpha: return "upper-alpha";
    case QTextListFormat::ListLowerRoman: return "lower-roman";
    case QTextListFormat::ListUpperRoman: return "upper-roman";
    case QTextListFormat::ListCircle: return "circle";
    case QTextListFormat::ListSquare: return "square";
    default: return "disc";
    }
}

QTextListFormat listFormat(bool ordered, int level)
{
    QTextListFormat format;
    format.setStyle(listStyle(ordered, level));
    format.setIndent(level);
    return format;
}

bool isQuote(const QTextBlockFormat &format)
{
    return format.property(QTextFormat::BlockQuoteLevel).toInt() > 0;
}

QTextBlockFormat quoted(QTextBlockFormat format, bool on)
{
    if (on) {
        format.setProperty(QTextFormat::BlockQuoteLevel, 1);
        format.setLeftMargin(RichTextFormatter::QuoteMargin);
    } else {
        format.clearProperty(QTextFormat::BlockQuoteLevel);
        format.clearProperty(QTextFormat::BlockLeftMargin);
    }
    return format;
}

QString escaped(const QString &text)
{
    QString out = text;
    out.replace(QLatin1Char('&'), QLatin1String("&amp;"))
        .replace(QLatin1Char('<'), QLatin1String("&lt;"))
        .replace(QLatin1Char('>'), QLatin1String("&gt;"))
        .replace(QLatin1Char('"'), QLatin1String("&quot;"));
    return out;
}

} // namespace

RichTextFormatter::RichTextFormatter(QObject *parent)
    : QObject(parent)
    , m_codeFamily(QFontDatabase::systemFont(QFontDatabase::FixedFont).family())
{
}

QTextDocument *RichTextFormatter::doc() const
{
    return m_document ? m_document->textDocument() : nullptr;
}

void RichTextFormatter::setDocument(QQuickTextDocument *document)
{
    if (m_document == document)
        return;
    QObject::disconnect(m_contents);
    QObject::disconnect(m_layout);
    m_document = document;
    if (QTextDocument *d = doc()) {
        d->setIndentWidth(IndentWidth);
        d->setDefaultStyleSheet(QString::fromLatin1(StyleSheet));
        m_contents = connect(d, &QTextDocument::contentsChange, this, &RichTextFormatter::onContentsChange);
        if (QAbstractTextDocumentLayout *layout = d->documentLayout())
            m_layout = connect(layout, &QAbstractTextDocumentLayout::documentSizeChanged, this, &RichTextFormatter::scheduleBars);
    }
    emit documentChanged();
    emit formatChanged();
    scheduleBars();
}

void RichTextFormatter::clearPending()
{
    const bool had = !m_pending.isEmpty();
    m_pending.clear();
    m_pendingAt = -1;
    if (had)
        emit pendingChanged();
}

void RichTextFormatter::setCursorPosition(int position)
{
    if (m_cursor == position)
        return;
    m_cursor = position;
    if (m_pendingAt != position)
        clearPending();
    emit selectionChanged();
    emit formatChanged();
}

void RichTextFormatter::setSelectionStart(int position)
{
    if (m_start == position)
        return;
    m_start = position;
    if (hasSelection())
        clearPending();
    emit selectionChanged();
    emit formatChanged();
}

void RichTextFormatter::setSelectionEnd(int position)
{
    if (m_end == position)
        return;
    m_end = position;
    if (hasSelection())
        clearPending();
    emit selectionChanged();
    emit formatChanged();
}

void RichTextFormatter::setLinkColor(const QColor &color)
{
    if (m_linkColor == color)
        return;
    m_linkColor = color;
    emit lookChanged();
}

void RichTextFormatter::setCodeFamily(const QString &family)
{
    if (m_codeFamily == family || family.isEmpty())
        return;
    m_codeFamily = family;
    emit lookChanged();
}

QTextCursor RichTextFormatter::selection() const
{
    QTextCursor cursor(doc());
    const int last = doc()->characterCount() - 1;
    cursor.setPosition(std::clamp(m_start, 0, last));
    cursor.setPosition(std::clamp(m_end, 0, last), QTextCursor::KeepAnchor);
    return cursor;
}

QTextBlock RichTextFormatter::caretBlock() const
{
    return doc()->findBlock(std::clamp(m_cursor, 0, doc()->characterCount() - 1));
}

QList<QTextBlock> RichTextFormatter::selectedBlocks() const
{
    QList<QTextBlock> blocks;
    const QTextCursor range = selection();
    QTextBlock block = doc()->findBlock(range.selectionStart());
    const QTextBlock last = doc()->findBlock(range.selectionEnd());
    for (; block.isValid(); block = block.next()) {
        blocks.append(block);
        if (block == last)
            break;
    }
    return blocks;
}

QTextCharFormat RichTextFormatter::typingFormat() const
{
    QTextCursor cursor(doc());
    cursor.setPosition(std::clamp(m_cursor, 0, doc()->characterCount() - 1));
    QTextCharFormat format = cursor.charFormat();
    for (const Edit &edit : m_pending)
        edit(format);
    return format;
}

bool RichTextFormatter::all(const std::function<bool(const QTextCharFormat &)> &test) const
{
    if (!doc())
        return false;
    if (!hasSelection())
        return test(typingFormat());
    const QTextCursor range = selection();
    const int from = range.selectionStart(), to = range.selectionEnd();
    bool any = false;
    for (QTextBlock block = doc()->findBlock(from); block.isValid() && block.position() < to; block = block.next()) {
        for (auto it = block.begin(); !it.atEnd(); ++it) {
            const QTextFragment fragment = it.fragment();
            if (fragment.position() >= to || fragment.position() + fragment.length() <= from)
                continue;
            if (fragment.charFormat().isImageFormat())
                continue;
            any = true;
            if (!test(fragment.charFormat()))
                return false;
        }
    }
    return any ? true : test(typingFormat());
}

bool RichTextFormatter::isCode(const QTextCharFormat &format) const
{
    if (format.fontFixedPitch())
        return true;
    if (!format.hasProperty(QTextFormat::FontFamilies) && !format.hasProperty(QTextFormat::FontFamily))
        return false;
    // Qt reads <code> and <tt> as the system's fixed font.
    const QStringList families = format.fontFamilies().toStringList();
    if (families.contains(m_codeFamily) || families.contains(QFontDatabase::systemFont(QFontDatabase::FixedFont).family()))
        return true;
    return QFontInfo(format.font()).fixedPitch();
}

void RichTextFormatter::setCode(QTextCharFormat &format) const
{
    format.setFontFamilies(QStringList{m_codeFamily});
    format.setFontFixedPitch(true);
}

void RichTextFormatter::setLinkLook(QTextCharFormat &format, const QString &href) const
{
    format.setAnchor(true);
    format.setAnchorHref(href);
    format.setFontUnderline(true);
    if (m_linkColor.isValid())
        format.setForeground(m_linkColor);
}

bool RichTextFormatter::bold() const
{
    return all([](const QTextCharFormat &f) { return f.fontWeight() >= QFont::DemiBold; });
}

bool RichTextFormatter::italic() const
{
    return all([](const QTextCharFormat &f) { return f.fontItalic(); });
}

bool RichTextFormatter::underline() const
{
    return all([](const QTextCharFormat &f) { return f.fontUnderline() && !f.isAnchor(); });
}

bool RichTextFormatter::strike() const
{
    return all([](const QTextCharFormat &f) { return f.fontStrikeOut(); });
}

bool RichTextFormatter::code() const
{
    return all([this](const QTextCharFormat &f) { return isCode(f); });
}

QString RichTextFormatter::link() const
{
    if (!doc())
        return {};
    QString href;
    const bool same = all([&href](const QTextCharFormat &f) {
        if (!f.isAnchor() || f.anchorHref().isEmpty())
            return false;
        if (href.isEmpty())
            href = f.anchorHref();
        return f.anchorHref() == href;
    });
    return same ? href : QString();
}

QString RichTextFormatter::list() const
{
    if (!doc())
        return {};
    const QTextList *list = caretBlock().textList();
    return !list ? QString() : isOrdered(list->format().style()) ? QStringLiteral("number") : QStringLiteral("bullet");
}

bool RichTextFormatter::quote() const
{
    return doc() && isQuote(caretBlock().blockFormat());
}

bool RichTextFormatter::canOutdent() const
{
    if (!doc())
        return false;
    const QTextBlock block = caretBlock();
    return block.textList() || block.blockFormat().indent() > 0 || isQuote(block.blockFormat());
}

void RichTextFormatter::editChars(QTextCursor range, const Edit &edit)
{
    const int from = range.selectionStart(), to = range.selectionEnd();
    struct Part { int from, to; QTextCharFormat format; };
    QList<Part> parts;
    for (QTextBlock block = doc()->findBlock(from); block.isValid() && block.position() < to; block = block.next()) {
        for (auto it = block.begin(); !it.atEnd(); ++it) {
            const QTextFragment fragment = it.fragment();
            const int start = std::max(from, fragment.position());
            const int end = std::min(to, fragment.position() + fragment.length());
            if (start >= end || fragment.charFormat().isImageFormat())
                continue;
            QTextCharFormat format = fragment.charFormat();
            edit(format);
            parts.append({start, end, format});
        }
    }
    QTextCursor cursor(doc());
    for (const Part &part : parts) {
        cursor.setPosition(part.from);
        cursor.setPosition(part.to, QTextCursor::KeepAnchor);
        cursor.setCharFormat(part.format);
    }
}

void RichTextFormatter::toggleMark(bool on, const Edit &set, const Edit &clear)
{
    if (!doc())
        return;
    if (hasSelection()) {
        QTextCursor cursor(doc());
        cursor.beginEditBlock();
        editChars(selection(), on ? set : clear);
        cursor.endEditBlock();
    } else {
        m_pending.append(on ? set : clear);
        m_pendingAt = m_cursor;
        emit pendingChanged();
    }
    emit formatChanged();
}

void RichTextFormatter::toggleBold()
{
    toggleMark(!bold(), [](QTextCharFormat &f) { f.setFontWeight(QFont::Bold); },
               [](QTextCharFormat &f) { f.clearProperty(QTextFormat::FontWeight); });
}

void RichTextFormatter::toggleItalic()
{
    toggleMark(!italic(), [](QTextCharFormat &f) { f.setFontItalic(true); },
               [](QTextCharFormat &f) { f.clearProperty(QTextFormat::FontItalic); });
}

void RichTextFormatter::toggleUnderline()
{
    toggleMark(!underline(), [](QTextCharFormat &f) { f.setFontUnderline(true); },
               [](QTextCharFormat &f) { f.clearProperty(QTextFormat::TextUnderlineStyle); });
}

void RichTextFormatter::toggleStrike()
{
    toggleMark(!strike(), [](QTextCharFormat &f) { f.setFontStrikeOut(true); },
               [](QTextCharFormat &f) { f.clearProperty(QTextFormat::FontStrikeOut); });
}

void RichTextFormatter::toggleCode()
{
    toggleMark(!code(), [this](QTextCharFormat &f) { setCode(f); }, [](QTextCharFormat &f) {
        f.clearProperty(QTextFormat::FontFamilies);
        f.clearProperty(QTextFormat::FontFamily);
        f.clearProperty(QTextFormat::FontFixedPitch);
    });
}

void RichTextFormatter::setLevel(QTextBlock block, const QString &kind, int level)
{
    level = std::min(level, int(MaxLevel));
    QTextList *current = block.textList();
    if (level <= 0 || kind.isEmpty()) {
        if (current) {
            current->remove(block);
            QTextBlockFormat format = block.blockFormat();
            format.setIndent(0);
            QTextCursor(block).setBlockFormat(format);
        }
        return;
    }
    const QTextListFormat target = listFormat(kind == QLatin1String("number"), level);
    auto fits = [&target](const QTextList *list) {
        return list && list->format().indent() == target.indent() && list->format().style() == target.style();
    };
    if (fits(current))
        return;
    // It joins the list of its level above it, so numbering goes on (1, 2 around a nested a, b).
    for (QTextBlock above = block.previous(); above.isValid() && above.textList(); above = above.previous()) {
        if (fits(above.textList())) {
            above.textList()->add(block);
            return;
        }
    }
    QTextBlockFormat format = block.blockFormat();
    format.setIndent(0);
    QTextCursor cursor(block);
    cursor.setBlockFormat(format);
    cursor.createList(target);
}

void RichTextFormatter::toggleList(const QString &kind)
{
    if (!doc())
        return;
    const QList<QTextBlock> blocks = selectedBlocks();
    const bool ordered = kind == QLatin1String("number");
    const bool inAll = std::all_of(blocks.begin(), blocks.end(), [ordered](const QTextBlock &b) {
        return b.textList() && isOrdered(b.textList()->format().style()) == ordered;
    });
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    for (const QTextBlock &block : blocks)
        setLevel(block, inAll ? QString() : kind, block.textList() ? block.textList()->format().indent() : 1);
    cursor.endEditBlock();
    emit formatChanged();
}

void RichTextFormatter::indent()
{
    if (!doc())
        return;
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    for (const QTextBlock &block : selectedBlocks()) {
        if (const QTextList *list = block.textList()) {
            setLevel(block, isOrdered(list->format().style()) ? QStringLiteral("number") : QStringLiteral("bullet"),
                     list->format().indent() + 1);
        } else {
            QTextBlockFormat format = block.blockFormat();
            format.setIndent(std::min(format.indent() + 1, int(MaxLevel)));
            QTextCursor(block).setBlockFormat(format);
        }
    }
    cursor.endEditBlock();
    emit formatChanged();
}

void RichTextFormatter::outdent()
{
    if (!doc())
        return;
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    for (const QTextBlock &block : selectedBlocks()) {
        if (const QTextList *list = block.textList()) {
            setLevel(block, isOrdered(list->format().style()) ? QStringLiteral("number") : QStringLiteral("bullet"),
                     list->format().indent() - 1);
        } else if (block.blockFormat().indent() > 0) {
            QTextBlockFormat format = block.blockFormat();
            format.setIndent(format.indent() - 1);
            QTextCursor(block).setBlockFormat(format);
        } else if (isQuote(block.blockFormat())) {
            QTextCursor(block).setBlockFormat(quoted(block.blockFormat(), false));
        }
    }
    cursor.endEditBlock();
    emit formatChanged();
}

void RichTextFormatter::toggleQuote()
{
    if (!doc())
        return;
    const QList<QTextBlock> blocks = selectedBlocks();
    const bool on = !std::all_of(blocks.begin(), blocks.end(), [](const QTextBlock &b) { return isQuote(b.blockFormat()); });
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    for (const QTextBlock &block : blocks)
        QTextCursor(block).setBlockFormat(quoted(block.blockFormat(), on));
    cursor.endEditBlock();
    emit formatChanged();
    scheduleBars();
}

QPair<int, int> RichTextFormatter::linkRange() const
{
    if (!doc())
        return {-1, -1};
    // The link of the character before the caret: the caret is in it or at its end.
    const QTextBlock block = caretBlock();
    const int at = std::clamp(m_cursor, 0, doc()->characterCount() - 1);
    if (at <= block.position())
        return {-1, -1};
    QTextCursor cursor(doc());
    cursor.setPosition(at);
    const QTextCharFormat before = cursor.charFormat();
    if (!before.isAnchor() || before.anchorHref().isEmpty())
        return {-1, -1};
    // The run of fragments with that link around the caret (a link can hold several marks).
    int start = -1, end = -1;
    for (auto it = block.begin(); !it.atEnd(); ++it) {
        const QTextFragment fragment = it.fragment();
        const bool same = fragment.charFormat().isAnchor() && fragment.charFormat().anchorHref() == before.anchorHref();
        if (!same) {
            if (start >= 0 && end >= at)
                break;
            start = end = -1;
            continue;
        }
        if (start < 0)
            start = fragment.position();
        end = fragment.position() + fragment.length();
    }
    return start >= 0 && start < at && at <= end ? qMakePair(start, end) : qMakePair(-1, -1);
}

QString RichTextFormatter::linkText() const
{
    if (!doc())
        return {};
    QTextCursor cursor(doc());
    if (hasSelection()) {
        cursor = selection();
    } else {
        const QPair<int, int> range = linkRange();
        if (range.first < 0)
            return {};
        cursor.setPosition(range.first);
        cursor.setPosition(range.second, QTextCursor::KeepAnchor);
    }
    return cursor.selectedText().replace(QChar::ParagraphSeparator, QLatin1Char(' ')).replace(QChar::LineSeparator, QLatin1Char(' '));
}

int RichTextFormatter::setLink(const QString &text, const QString &url)
{
    if (!doc())
        return m_cursor;
    const QString href = url.trimmed();
    if (href.isEmpty()) {
        removeLink();
        return m_cursor;
    }
    QPair<int, int> range = hasSelection() ? qMakePair(selection().selectionStart(), selection().selectionEnd()) : linkRange();
    if (range.first < 0)
        range = {m_cursor, m_cursor};
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    cursor.setPosition(range.first);
    cursor.setPosition(range.second, QTextCursor::KeepAnchor);
    const QString shown = text.isEmpty() ? (cursor.hasSelection() ? QString() : href) : text;
    int end = range.second;
    if (!shown.isEmpty() && shown != cursor.selectedText()) {
        QTextCursor at(doc());
        at.setPosition(range.first);
        QTextCharFormat format = at.charFormat();
        format.setAnchor(false);
        format.clearProperty(QTextFormat::AnchorHref);
        setLinkLook(format, href);
        cursor.removeSelectedText();
        cursor.insertText(shown, format);
        end = cursor.position();
    } else {
        editChars(cursor, [this, &href](QTextCharFormat &f) { setLinkLook(f, href); });
    }
    cursor.endEditBlock();
    // Text typed after the link is not part of it.
    clearPending();
    m_pending.append([](QTextCharFormat &f) {
        f.setAnchor(false);
        f.clearProperty(QTextFormat::AnchorHref);
        f.clearForeground();
        f.clearProperty(QTextFormat::TextUnderlineStyle);
    });
    m_pendingAt = end;
    emit pendingChanged();
    emit formatChanged();
    return end;
}

void RichTextFormatter::removeLink()
{
    if (!doc())
        return;
    QTextCursor range(doc());
    if (hasSelection()) {
        range = selection();
    } else {
        const QPair<int, int> link = linkRange();
        if (link.first < 0)
            return;
        range.setPosition(link.first);
        range.setPosition(link.second, QTextCursor::KeepAnchor);
    }
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    editChars(range, [](QTextCharFormat &f) {
        if (!f.isAnchor())
            return;
        f.setAnchor(false);
        f.clearProperty(QTextFormat::AnchorHref);
        f.clearForeground();
        f.clearProperty(QTextFormat::TextUnderlineStyle);
    });
    cursor.endEditBlock();
    emit formatChanged();
}

void RichTextFormatter::clearFormatting()
{
    if (!doc())
        return;
    const Edit plain = [this](QTextCharFormat &f) {
        const bool anchor = f.isAnchor();
        const QString href = f.anchorHref();
        f = QTextCharFormat();
        if (anchor)
            setLinkLook(f, href);
    };
    if (!hasSelection()) {
        m_pending.append(plain);
        m_pendingAt = m_cursor;
        emit pendingChanged();
        emit formatChanged();
        return;
    }
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    editChars(selection(), plain);
    for (const QTextBlock &block : selectedBlocks()) {
        setLevel(block, QString(), 0);
        QTextBlockFormat format = quoted(block.blockFormat(), false);
        format.setIndent(0);
        QTextCursor(block).setBlockFormat(format);
    }
    cursor.endEditBlock();
    emit formatChanged();
    scheduleBars();
}

bool RichTextFormatter::lineShortcut()
{
    if (!doc() || hasSelection())
        return false;
    const QTextBlock block = caretBlock();
    const QString head = block.text().left(m_cursor - block.position());
    const bool bullet = head == QLatin1String("-") || head == QLatin1String("*");
    const bool number = head == QLatin1String("1.");
    const bool quote = head == QLatin1String(">");
    if (!(bullet || number || quote) || (quote && isQuote(block.blockFormat())) || ((bullet || number) && block.textList()))
        return false;
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    cursor.setPosition(block.position());
    cursor.setPosition(m_cursor, QTextCursor::KeepAnchor);
    cursor.removeSelectedText();
    if (quote)
        QTextCursor(block).setBlockFormat(quoted(block.blockFormat(), true));
    else
        setLevel(block, number ? QStringLiteral("number") : QStringLiteral("bullet"), 1);
    cursor.endEditBlock();
    emit formatChanged();
    scheduleBars();
    return true;
}

bool RichTextFormatter::leaveEmptyBlock()
{
    if (!doc() || hasSelection())
        return false;
    const QTextBlock block = caretBlock();
    if (block.length() > 1)
        return false;
    QTextCursor cursor(doc());
    if (const QTextList *list = block.textList()) {
        const int level = list->format().indent();
        cursor.beginEditBlock();
        setLevel(block, isOrdered(list->format().style()) ? QStringLiteral("number") : QStringLiteral("bullet"), level - 1);
        cursor.endEditBlock();
    } else if (isQuote(block.blockFormat())) {
        QTextCursor(block).setBlockFormat(quoted(block.blockFormat(), false));
    } else {
        return false;
    }
    emit formatChanged();
    scheduleBars();
    return true;
}

bool RichTextFormatter::backspaceAtStart()
{
    if (!doc() || hasSelection())
        return false;
    const QTextBlock block = caretBlock();
    if (m_cursor != block.position())
        return false;
    QTextCursor cursor(doc());
    cursor.beginEditBlock();
    bool done = true;
    if (block.textList()) {
        setLevel(block, QString(), 0);
    } else if (isQuote(block.blockFormat())) {
        QTextCursor(block).setBlockFormat(quoted(block.blockFormat(), false));
    } else if (block.blockFormat().indent() > 0) {
        QTextBlockFormat format = block.blockFormat();
        format.setIndent(format.indent() - 1);
        QTextCursor(block).setBlockFormat(format);
    } else {
        done = false;
    }
    cursor.endEditBlock();
    if (done) {
        emit formatChanged();
        scheduleBars();
    }
    return done;
}

int RichTextFormatter::typePending(const QString &text)
{
    if (!doc() || m_pending.isEmpty() || hasSelection())
        return m_cursor;
    QTextCursor cursor(doc());
    cursor.setPosition(std::clamp(m_cursor, 0, doc()->characterCount() - 1));
    const QTextCharFormat format = typingFormat();
    m_applying = true;
    cursor.insertText(text, format);
    m_applying = false;
    clearPending();
    emit formatChanged();
    return cursor.position();
}

bool RichTextFormatter::tabInList(bool back)
{
    if (!doc() || !caretBlock().textList())
        return false;
    back ? outdent() : indent();
    return true;
}

QTextCharFormat RichTextFormatter::allowed(const QTextCharFormat &format) const
{
    QTextCharFormat out;
    if (format.fontWeight() >= QFont::DemiBold)
        out.setFontWeight(QFont::Bold);
    if (format.fontItalic())
        out.setFontItalic(true);
    const bool anchor = format.isAnchor() && !format.anchorHref().isEmpty();
    if (format.fontUnderline() && !anchor)
        out.setFontUnderline(true);
    if (format.fontStrikeOut())
        out.setFontStrikeOut(true);
    if (isCode(format))
        setCode(out);
    if (anchor)
        setLinkLook(out, format.anchorHref());
    return out;
}

void RichTextFormatter::normalize(QTextDocument *document) const
{
    QTextCursor cursor(document);
    QList<QPair<int, int>> images;
    QList<QTextList *> lists;
    for (QTextBlock block = document->begin(); block.isValid(); block = block.next()) {
        const QTextBlockFormat old = block.blockFormat();
        QTextBlockFormat format = old;
        for (int property : {QTextFormat::BlockTopMargin, QTextFormat::BlockBottomMargin, QTextFormat::BlockLeftMargin,
                             QTextFormat::BlockRightMargin, QTextFormat::BlockAlignment, QTextFormat::TextIndent,
                             QTextFormat::LineHeight, QTextFormat::LineHeightType, QTextFormat::HeadingLevel,
                             QTextFormat::BlockNonBreakableLines, QTextFormat::BlockTrailingHorizontalRulerWidth,
                             QTextFormat::BackgroundBrush, QTextFormat::LayoutDirection, QTextFormat::BlockMarker})
            format.clearProperty(property);
        format.setIndent(std::clamp(old.indent(), 0, int(MaxLevel)));
        format = quoted(format, isQuote(old));
        cursor.setPosition(block.position());
        cursor.setBlockFormat(format);
        cursor.setBlockCharFormat(allowed(block.charFormat()));
        if (QTextList *list = block.textList(); list && !lists.contains(list))
            lists.append(list);
        struct Part { int from, to; QTextCharFormat format; };
        QList<Part> parts;
        for (auto it = block.begin(); !it.atEnd(); ++it) {
            const QTextFragment fragment = it.fragment();
            if (fragment.charFormat().isImageFormat())
                images.append({fragment.position(), fragment.length()});
            else
                parts.append({fragment.position(), fragment.position() + fragment.length(), allowed(fragment.charFormat())});
        }
        for (const Part &part : parts) {
            cursor.setPosition(part.from);
            cursor.setPosition(part.to, QTextCursor::KeepAnchor);
            cursor.setCharFormat(part.format);
        }
    }
    for (QTextList *list : lists) {
        const QTextListFormat format = list->format();
        list->setFormat(listFormat(isOrdered(format.style()), std::clamp(format.indent(), 1, int(MaxLevel))));
    }
    std::sort(images.begin(), images.end(), [](auto a, auto b) { return a.first > b.first; });
    for (const auto &[at, length] : images) {
        cursor.setPosition(at);
        cursor.setPosition(at + length, QTextCursor::KeepAnchor);
        cursor.removeSelectedText();
    }
}

int RichTextFormatter::insertHtml(const QString &html, int from, int to)
{
    if (!doc())
        return to;
    QTextDocument source;
    source.setDefaultFont(doc()->defaultFont());
    source.setDefaultStyleSheet(doc()->defaultStyleSheet());
    source.setIndentWidth(IndentWidth);
    source.setHtml(html);
    normalize(&source);
    QTextCursor cursor(doc());
    const int last = doc()->characterCount() - 1;
    cursor.setPosition(std::clamp(std::min(from, to), 0, last));
    cursor.setPosition(std::clamp(std::max(from, to), 0, last), QTextCursor::KeepAnchor);
    cursor.beginEditBlock();
    cursor.insertFragment(QTextDocumentFragment(&source));
    cursor.endEditBlock();
    scheduleBars();
    return cursor.position();
}

int RichTextFormatter::insertPlain(const QString &text, int from, int to)
{
    if (!doc())
        return to;
    QTextCursor cursor(doc());
    const int last = doc()->characterCount() - 1;
    cursor.setPosition(std::clamp(std::min(from, to), 0, last));
    cursor.setPosition(std::clamp(std::max(from, to), 0, last), QTextCursor::KeepAnchor);
    QTextCursor before(doc());
    before.setPosition(cursor.selectionStart());
    QTextCharFormat format = allowed(before.charFormat());
    format.setAnchor(false);
    format.clearProperty(QTextFormat::AnchorHref);
    format.clearForeground();
    format.clearProperty(QTextFormat::TextUnderlineStyle);
    QString clean = text;
    clean.replace(QLatin1String("\r\n"), QLatin1String("\n")).replace(QLatin1Char('\r'), QLatin1Char('\n'));
    cursor.beginEditBlock();
    cursor.insertText(clean, format);
    cursor.endEditBlock();
    return cursor.position();
}

QString RichTextFormatter::clipboardHtml() const
{
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    return data && data->hasHtml() ? data->html() : QString();
}

QString RichTextFormatter::clipboardText() const
{
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    return data && data->hasText() ? data->text() : QString();
}

void RichTextFormatter::inlines(const QTextBlock &block, QString &out) const
{
    QString open;
    // A space at the start of a line or after another space shows only as a no-break space.
    bool afterSpace = true;
    for (auto it = block.begin(); !it.atEnd(); ++it) {
        const QTextFragment fragment = it.fragment();
        const QTextCharFormat format = fragment.charFormat();
        if (format.isImageFormat())
            continue;
        const QString href = format.isAnchor() ? format.anchorHref() : QString();
        if (href != open) {
            if (!open.isEmpty())
                out += QLatin1String("</a>");
            if (!href.isEmpty())
                out += QLatin1String("<a href=\"") + escaped(href) + QLatin1String("\">");
            open = href;
        }
        const bool marks[] = {format.fontWeight() >= QFont::DemiBold, format.fontItalic(),
                              format.fontUnderline() && href.isEmpty(), format.fontStrikeOut(), isCode(format)};
        static const char *const tags[] = {"b", "i", "u", "s", "code"};
        for (int i = 0; i < 5; ++i) {
            if (marks[i])
                out += QLatin1Char('<') + QLatin1String(tags[i]) + QLatin1Char('>');
        }
        for (const QChar c : fragment.text()) {
            if (c == QChar::LineSeparator) {
                out += QLatin1String("<br>");
                afterSpace = true;
                continue;
            }
            if (c == QChar::ObjectReplacementCharacter)
                continue;
            if (c == QLatin1Char(' ')) {
                out += afterSpace ? QLatin1String("&nbsp;") : QLatin1String(" ");
                afterSpace = true;
                continue;
            }
            afterSpace = false;
            if (c == QChar::Nbsp)
                out += QLatin1String("&nbsp;");
            else if (c == QLatin1Char('\t'))
                out += QLatin1String("&nbsp;&nbsp;&nbsp;&nbsp;");
            else if (c == QLatin1Char('&'))
                out += QLatin1String("&amp;");
            else if (c == QLatin1Char('<'))
                out += QLatin1String("&lt;");
            else if (c == QLatin1Char('>'))
                out += QLatin1String("&gt;");
            else if (c == QLatin1Char('"'))
                out += QLatin1String("&quot;");
            else
                out += c;
        }
        for (int i = 4; i >= 0; --i) {
            if (marks[i])
                out += QLatin1String("</") + QLatin1String(tags[i]) + QLatin1Char('>');
        }
    }
    if (!open.isEmpty())
        out += QLatin1String("</a>");
    // A line break at the end of a block shows only when another follows it.
    if (block.text().endsWith(QChar::LineSeparator))
        out += QLatin1String("<br>");
}

QString RichTextFormatter::html() const
{
    const QTextDocument *d = doc();
    if (!d)
        return {};
    QString out;
    struct Open { const QTextList *list; int level; bool ordered; bool item; };
    QList<Open> lists;
    int quote = 0;
    auto close = [&](qsizetype depth) {
        while (lists.size() > depth) {
            const Open open = lists.takeLast();
            if (open.item)
                out += QLatin1String("</li>");
            out += open.ordered ? QLatin1String("</ol>") : QLatin1String("</ul>");
        }
    };
    for (QTextBlock block = d->begin(); block.isValid(); block = block.next()) {
        const QTextBlockFormat format = block.blockFormat();
        const int q = isQuote(format) ? 1 : 0;
        const QTextList *list = block.textList();
        if (q != quote || !list)
            close(0);
        for (; quote < q; ++quote)
            out += QLatin1String("<blockquote>");
        for (; quote > q; --quote)
            out += QLatin1String("</blockquote>");
        if (list) {
            const QTextListFormat listFormat = list->format();
            const int level = std::clamp(listFormat.indent(), 1, int(MaxLevel));
            while (!lists.isEmpty() && (lists.last().level > level || (lists.last().level == level && lists.last().list != list)))
                close(lists.size() - 1);
            if (lists.isEmpty() || lists.last().list != list) {
                const bool ordered = isOrdered(listFormat.style());
                out += QStringLiteral("<%1 style=\"-qt-list-indent:%2;list-style-type:%3\">")
                           .arg(ordered ? QLatin1String("ol") : QLatin1String("ul"))
                           .arg(level)
                           .arg(QLatin1String(cssStyle(listFormat.style())));
                lists.append({list, level, ordered, false});
            } else if (lists.last().item) {
                out += QLatin1String("</li>");
            }
            lists.last().item = true;
            out += QLatin1String("<li>");
            inlines(block, out);
            continue;
        }
        const int indent = std::clamp(format.indent(), 0, int(MaxLevel));
        const bool empty = block.length() <= 1;
        QString style;
        if (indent > 0)
            style += QStringLiteral("-qt-block-indent:%1;").arg(indent);
        if (empty)
            style += QLatin1String("-qt-paragraph-type:empty;");
        out += style.isEmpty() ? QStringLiteral("<p>") : QStringLiteral("<p style=\"%1\">").arg(style);
        if (empty)
            out += QLatin1String("<br>");
        else
            inlines(block, out);
        out += QLatin1String("</p>");
    }
    close(0);
    for (; quote > 0; --quote)
        out += QLatin1String("</blockquote>");
    return out;
}

void RichTextFormatter::load(const QString &html)
{
    QTextDocument *d = doc();
    if (!d)
        return;
    clearPending();
    d->setHtml(html);
    normalize(d);
    d->clearUndoRedoStacks();
    emit formatChanged();
    scheduleBars();
}

void RichTextFormatter::loadPlain(const QString &text)
{
    QTextDocument *d = doc();
    if (!d)
        return;
    clearPending();
    QString clean = text;
    clean.replace(QLatin1String("\r\n"), QLatin1String("\n")).replace(QLatin1Char('\r'), QLatin1Char('\n'));
    d->setPlainText(clean);
    d->clearUndoRedoStacks();
    emit formatChanged();
    scheduleBars();
}

void RichTextFormatter::onContentsChange(int position, int removed, int added)
{
    if (m_applying)
        return;
    if (!m_pending.isEmpty()) {
        // Typed at the caret where a mark was toggled with no selection: the text takes the mark,
        // in the same undo step as the typing.
        if (position == m_pendingAt && removed == 0 && added > 0) {
            m_applying = true;
            const QList<Edit> edits = m_pending;
            QTextCursor cursor(doc());
            cursor.joinPreviousEditBlock();
            QTextCursor range(doc());
            range.setPosition(position);
            range.setPosition(std::min(position + added, doc()->characterCount() - 1), QTextCursor::KeepAnchor);
            editChars(range, [&edits](QTextCharFormat &f) {
                for (const Edit &edit : edits)
                    edit(f);
            });
            cursor.endEditBlock();
            m_applying = false;
        }
        clearPending();
    }
    emit formatChanged();
    scheduleBars();
}

void RichTextFormatter::scheduleBars()
{
    if (m_barsQueued)
        return;
    m_barsQueued = true;
    QMetaObject::invokeMethod(this, [this] {
        m_barsQueued = false;
        updateBars();
    }, Qt::QueuedConnection);
}

void RichTextFormatter::updateBars()
{
    QVariantList bars;
    QTextDocument *d = doc();
    if (d && d->documentLayout()) {
        QAbstractTextDocumentLayout *layout = d->documentLayout();
        qreal top = -1, bottom = 0;
        auto flush = [&] {
            if (top >= 0)
                bars.append(QVariantMap{{QStringLiteral("y"), top}, {QStringLiteral("height"), bottom - top}});
            top = -1;
        };
        for (QTextBlock block = d->begin(); block.isValid(); block = block.next()) {
            if (!isQuote(block.blockFormat())) {
                flush();
                continue;
            }
            const QRectF rect = layout->blockBoundingRect(block);
            if (top < 0)
                top = rect.top();
            bottom = rect.bottom();
        }
        flush();
    }
    if (bars != m_quoteBars) {
        m_quoteBars = bars;
        emit quoteBarsChanged();
    }
}
