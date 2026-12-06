#pragma once

#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtCore/QStringList>
#include <QtQml/qqmlregistration.h>

// The platform's names for keys. A key hint is written as the design writes it ("Ctrl Shift L":
// space-separated caps, the modifiers first), and each platform shows its own: macOS its symbols
// in its order (⇧ ⌘ L), the others the words on the keyboard (Ctrl Shift L). Qt knows both
// (QKeySequence's native text), so no code asks which system it runs on.
//     Kbd { keys: "Ctrl Enter" }      // ⌘ ↩ on macOS, Ctrl Enter elsewhere
//     KeyLabel.text("Ctrl ;")         // "⌘ ;" or "Ctrl ;", for a sentence or a spoken description
//     KeyLabel.native("Ctrl+N")       // "⌘N" or "Ctrl+N", Qt's own text of a key sequence
class KeyLabel : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
public:
    // The caps of a hint, in the platform's order and words.
    Q_INVOKABLE QStringList caps(const QString &keys) const;
    // The caps joined with spaces.
    Q_INVOKABLE QString text(const QString &keys) const;
    // Qt's native text of a portable key sequence.
    Q_INVOKABLE QString native(const QString &portable) const;
};
