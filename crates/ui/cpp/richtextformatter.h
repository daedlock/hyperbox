#pragma once

#include <QtCore/QHash>
#include <QtCore/QObject>
#include <QtCore/QPointer>
#include <QtCore/QUrl>
#include <QtCore/QVariantList>
#include <QtGui/QImage>
#include <QtGui/QColor>
#include <QtGui/QTextCharFormat>
#include <QtGui/QTextCursor>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickTextDocument>

#include <functional>

class QTextBlock;
class QTextDocument;
class QTextDocumentFragment;
class QTextImageFormat;
class QTextList;

// The formats of a rich text TextEdit's document: the marks and blocks a mail keeps (bold,
// italic, underline, strikethrough, code, links, bulleted and numbered lists, indents, a quote
// block, the composition's own images) and nothing else. The TextEdit binds its document, caret and selection here; every
// change runs on the document's undo stack. `html()` writes the document as simple HTML, which
// `load()` reads back the same, and the app turns into the mail's parts.
//     RichTextFormatter {
//         document: area.textDocument
//         cursorPosition: area.cursorPosition
//         selectionStart: area.selectionStart
//         selectionEnd: area.selectionEnd
//     }
// With no selection a mark applies to the next typed text at the caret, as in a word processor.
// An image is `<img src="cid:<id>">`, a part of the mail; the host gives each id its file
// (addImage), which decodes off the GUI thread. Each image is Small, Best fit (the default) or
// Original size; the editor never shows one wider than its text. Any other image is left out.
class RichTextFormatter : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickTextDocument *document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(int cursorPosition READ cursorPosition WRITE setCursorPosition NOTIFY selectionChanged)
    Q_PROPERTY(int selectionStart READ selectionStart WRITE setSelectionStart NOTIFY selectionChanged)
    Q_PROPERTY(int selectionEnd READ selectionEnd WRITE setSelectionEnd NOTIFY selectionChanged)
    // The look of links and of code: text made or loaded after a change gets the new one.
    Q_PROPERTY(QColor linkColor READ linkColor WRITE setLinkColor NOTIFY lookChanged)
    Q_PROPERTY(QString codeFamily READ codeFamily WRITE setCodeFamily NOTIFY lookChanged)
    // What the caret or the whole selection has, for the toolbar's on states.
    Q_PROPERTY(bool bold READ bold NOTIFY formatChanged)
    Q_PROPERTY(bool italic READ italic NOTIFY formatChanged)
    Q_PROPERTY(bool underline READ underline NOTIFY formatChanged)
    Q_PROPERTY(bool strike READ strike NOTIFY formatChanged)
    Q_PROPERTY(bool code READ code NOTIFY formatChanged)
    // The link's address under the caret, or "".
    Q_PROPERTY(QString link READ link NOTIFY formatChanged)
    // "bullet", "number" or "" for the caret's block.
    Q_PROPERTY(QString list READ list NOTIFY formatChanged)
    Q_PROPERTY(bool quote READ quote NOTIFY formatChanged)
    // The caret's block can go one level out: a list item, an indent or a quote.
    Q_PROPERTY(bool canOutdent READ canOutdent NOTIFY formatChanged)
    // A mark waits for the next typed text at the caret (a toggle with no selection).
    Q_PROPERTY(bool pending READ pending NOTIFY pendingChanged)
    // The quote blocks' left bars, [{ y, height }] in document pixels: the TextEdit draws them.
    Q_PROPERTY(QVariantList quoteBars READ quoteBars NOTIFY quoteBarsChanged)

public:
    explicit RichTextFormatter(QObject *parent = nullptr);

    // Pixels per indent and list level, and the quote's left margin (it holds the bar).
    static constexpr int IndentWidth = 24;
    static constexpr int QuoteMargin = 14;
    static constexpr int MaxLevel = 8;
    // The width of a Small image, at most (the app's compose::rich writes the same).
    static constexpr int SmallImage = 240;
    // The widest image the editor keeps decoded: wider ones are scaled down for the screen only.
    static constexpr int ShownImage = 2048;

    QQuickTextDocument *document() const { return m_document; }
    void setDocument(QQuickTextDocument *document);
    int cursorPosition() const { return m_cursor; }
    void setCursorPosition(int position);
    int selectionStart() const { return m_start; }
    void setSelectionStart(int position);
    int selectionEnd() const { return m_end; }
    void setSelectionEnd(int position);
    QColor linkColor() const { return m_linkColor; }
    void setLinkColor(const QColor &color);
    QString codeFamily() const { return m_codeFamily; }
    void setCodeFamily(const QString &family);

    bool bold() const;
    bool italic() const;
    bool underline() const;
    bool strike() const;
    bool code() const;
    QString link() const;
    QString list() const;
    bool quote() const;
    bool canOutdent() const;
    QVariantList quoteBars() const { return m_quoteBars; }
    bool pending() const { return !m_pending.isEmpty(); }

    Q_INVOKABLE void toggleBold();
    Q_INVOKABLE void toggleItalic();
    Q_INVOKABLE void toggleUnderline();
    Q_INVOKABLE void toggleStrike();
    Q_INVOKABLE void toggleCode();
    // `kind`: "bullet" or "number". The selected blocks join that list, or leave it when they
    // all are in it already.
    Q_INVOKABLE void toggleList(const QString &kind);
    Q_INVOKABLE void indent();
    Q_INVOKABLE void outdent();
    Q_INVOKABLE void toggleQuote();
    // The text a link edit starts with: the selection, or the link under the caret.
    Q_INVOKABLE QString linkText() const;
    // Makes the selection (or the link under the caret) a link to `url` with `text`, or puts a
    // new link at the caret. Returns the position after it, for the caret.
    Q_INVOKABLE int setLink(const QString &text, const QString &url);
    Q_INVOKABLE void removeLink();
    // Removes the marks and the list, quote and indent of the selection; links stay. With no
    // selection, the next typed text is plain.
    Q_INVOKABLE void clearFormatting();
    // Markdown typing at the start of a line, on Space: "- " or "* " starts a bulleted list,
    // "1. " a numbered list, "> " a quote. True when it applied one (the Space is then used).
    Q_INVOKABLE bool lineShortcut();
    // Enter in an empty list item or quote line leaves it (a nested item moves one level out).
    Q_INVOKABLE bool leaveEmptyBlock();
    // Backspace at the start of a list item, quote or indented line removes that first.
    Q_INVOKABLE bool backspaceAtStart();
    // Typed `text` with the marks that wait for it, as one undo step with them. Returns the
    // position after it, for the caret.
    Q_INVOKABLE int typePending(const QString &text);
    // Tab and Shift Tab in a list item change its level. True when the caret is in one.
    Q_INVOKABLE bool tabInList(bool back);

    // HTML in place of `from`..`to`, with only the editor's formats (the app cleans clipboard
    // HTML first). Images other than `cid:` ones are left out. Returns the end position.
    Q_INVOKABLE int insertHtml(const QString &html, int from, int to);
    // HTML after the text, in lines of its own with an empty line before it, as one undo step:
    // an unfolded quote. Returns where it starts.
    Q_INVOKABLE int appendHtml(const QString &html);

    // The file that image `id` shows (a local file URL). False when there is no such file; the
    // image shows once it is decoded.
    Q_INVOKABLE bool addImage(const QString &id, const QUrl &file);
    // A new image `id` at `position`, Best fit. Returns the position after it.
    Q_INVOKABLE int insertImage(const QString &id, int position);
    // The image at `position`: { position, id, size: "small" | "fit" | "original", x, y, width,
    // height } with its box in document pixels, or an empty map.
    Q_INVOKABLE QVariantMap imageAt(int position) const;
    Q_INVOKABLE void setImageSize(int position, const QString &size);
    Q_INVOKABLE void removeImage(int position);
    // The ids of the images in the text, in order, once each.
    Q_INVOKABLE QStringList imageIds() const;
    // Plain text in place of `from`..`to`, in the caret's marks without a link.
    Q_INVOKABLE int insertPlain(const QString &text, int from, int to);
    // The clipboard's HTML, or "" when it has none.
    Q_INVOKABLE QString clipboardHtml() const;
    Q_INVOKABLE QString clipboardText() const;

    // The document as simple HTML (see the class comment), and back.
    Q_INVOKABLE QString html() const;
    Q_INVOKABLE void load(const QString &html);
    // Plain text, each line a block, with no formats.
    Q_INVOKABLE void loadPlain(const QString &text);

signals:
    void documentChanged();
    void selectionChanged();
    void lookChanged();
    void formatChanged();
    void quoteBarsChanged();
    void pendingChanged();

private:
    using Edit = std::function<void(QTextCharFormat &)>;

    QTextDocument *doc() const;
    QTextCursor selection() const;
    bool hasSelection() const { return m_start != m_end; }
    // Whether every character of the selection (or the caret's typing format) passes `test`.
    bool all(const std::function<bool(const QTextCharFormat &)> &test) const;
    QTextCharFormat typingFormat() const;
    void toggleMark(bool on, const Edit &set, const Edit &clear);
    void editChars(QTextCursor range, const Edit &edit);
    void setLevel(QTextBlock block, const QString &kind, int level);
    QTextCharFormat allowed(const QTextCharFormat &format) const;
    void normalize(QTextDocument *document) const;
    bool isCode(const QTextCharFormat &format) const;
    void setCode(QTextCharFormat &format) const;
    void setLinkLook(QTextCharFormat &format, const QString &href) const;
    QPair<int, int> linkRange() const;
    QList<QTextBlock> selectedBlocks() const;
    QTextBlock caretBlock() const;
    void onContentsChange(int position, int removed, int added);
    void inlines(const QTextBlock &block, QString &out) const;
    void clearPending();
    void scheduleBars();
    void updateBars();
    void setImageLook(QTextImageFormat &format, const QString &size) const;
    QTextDocumentFragment fragment(const QString &html);
    // Images that the text will show: each gets a resource before the first layout, as Qt Quick
    // would try to load a missing one from its URL.
    void expectImages(const QStringList &ids);
    void showImages(QTextDocument *document);
    void imageDecoded(const QString &id, const QImage &image);
    void updateSize();

    QPointer<QQuickTextDocument> m_document;
    QMetaObject::Connection m_contents, m_layout;
    int m_cursor = 0, m_start = 0, m_end = 0;
    QColor m_linkColor;
    QString m_codeFamily;
    // Marks for the next text typed at m_pendingAt (a toggle with no selection).
    QList<Edit> m_pending;
    int m_pendingAt = -1;
    bool m_applying = false;
    bool m_barsQueued = false;
    QVariantList m_quoteBars;
    // The decoded images by id; a null image waits for its decode.
    QHash<QString, QImage> m_images;
};
