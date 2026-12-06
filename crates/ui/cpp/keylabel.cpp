#include "keylabel.h"

#include <QtGui/QKeySequence>
#include <algorithm>
#include <array>

namespace {

struct Modifier {
    QStringView word;
    Qt::Modifier flag;
};
constexpr std::array<Modifier, 4> modifiers = {
    Modifier{u"Ctrl", Qt::CTRL}, Modifier{u"Alt", Qt::ALT},
    Modifier{u"Shift", Qt::SHIFT}, Modifier{u"Meta", Qt::META}};

// The design's words for the keys that have a name, and Qt's key for each.
struct NamedKey {
    QStringView word;
    Qt::Key key;
};
constexpr std::array<NamedKey, 13> namedKeys = {
    NamedKey{u"Enter", Qt::Key_Return},   NamedKey{u"Esc", Qt::Key_Escape},
    NamedKey{u"Backspace", Qt::Key_Backspace}, NamedKey{u"Tab", Qt::Key_Tab},
    NamedKey{u"Delete", Qt::Key_Delete},  NamedKey{u"Left", Qt::Key_Left},
    NamedKey{u"Right", Qt::Key_Right},    NamedKey{u"Up", Qt::Key_Up},
    NamedKey{u"Down", Qt::Key_Down},      NamedKey{u"Home", Qt::Key_Home},
    NamedKey{u"End", Qt::Key_End},        NamedKey{u"Page Up", Qt::Key_PageUp},
    NamedKey{u"Page Down", Qt::Key_PageDown}};

QString nativeText(int key)
{
    return QKeySequence(key).toString(QKeySequence::NativeText);
}

// A modifier's own label. Qt writes it with the separator that joins it to its key ("Ctrl+");
// macOS writes the symbol alone.
QString modifierLabel(Qt::Modifier flag)
{
    QString label = nativeText(int(flag));
    if (label.endsWith(u'+'))
        label.chop(1);
    return label;
}

// A named key's label: the platform's symbol when it has one (macOS: ↩ ⎋ ⌫ ⇥), otherwise the
// word the design writes, which is the word on the keyboard.
QString keyLabel(const QString &word)
{
    for (const auto &named : namedKeys) {
        if (named.word != word)
            continue;
        const QString name = nativeText(int(named.key));
        if (name.size() == 1 && !name.front().isLetterOrNumber())
            return name;
    }
    return word;
}

} // namespace

QStringList KeyLabel::caps(const QString &keys) const
{
    Qt::KeyboardModifiers flags;
    QStringList keyWords;
    for (const QString &word : keys.split(u' ', Qt::SkipEmptyParts)) {
        const auto modifier = std::find_if(modifiers.begin(), modifiers.end(),
                                           [&](const Modifier &m) { return m.word == word; });
        if (modifier != modifiers.end()) {
            flags |= Qt::KeyboardModifier(int(modifier->flag));
        } else if (!keyWords.isEmpty() && keyWords.last() == u"Page"
                   && (word == u"Up" || word == u"Down")) {
            keyWords.last() += u' ' + word;
        } else {
            keyWords.append(word);
        }
    }

    // The modifiers in the platform's order: where each sits in Qt's text of all of them.
    QStringList result;
    const QString all = nativeText(int(flags.toInt()));
    QList<QString> labels;
    for (const auto &m : modifiers)
        if (flags & Qt::KeyboardModifier(int(m.flag)))
            labels.append(modifierLabel(m.flag));
    std::sort(labels.begin(), labels.end(),
              [&](const QString &a, const QString &b) { return all.indexOf(a) < all.indexOf(b); });
    result.append(labels);
    for (const QString &word : keyWords)
        result.append(keyLabel(word));
    return result;
}

QString KeyLabel::text(const QString &keys) const
{
    return caps(keys).join(u' ');
}

QString KeyLabel::native(const QString &portable) const
{
    return QKeySequence::fromString(portable, QKeySequence::PortableText)
        .toString(QKeySequence::NativeText);
}
