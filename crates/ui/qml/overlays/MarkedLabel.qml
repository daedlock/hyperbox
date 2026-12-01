import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// One line of text with the parts that match `query` marked (mark.hb-mark: the highlight fill,
// radius 2px, padding 0 1px). Each word of `query` is marked on its own, ignoring case and
// accents, as the composer's suggestions match: "jo sm" marks "Jo" and "Sm" in "José Smith".
// Cut at the end when it is too wide.
//     MarkedLabel { text: "Lina Haddad"; query: "li"; style: Theme.text.control }
Item {
    id: root

    property string text
    property string query
    property QtObject style: Theme.text.control
    property color color: Theme.fg

    // Letters that lose no mark in NFD but match their plain spelling.
    readonly property var plain: ({ "ß": "ss", "æ": "ae", "œ": "oe", "þ": "th", "ø": "o", "ł": "l", "đ": "d", "ð": "d", "ı": "i" })

    // `text` in lower case without accents.
    function fold(text) {
        return Array.from(text.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, ""))
            .map(c => plain[c] ?? c).join("")
    }

    // The text split around the matches of the words of `query`: [{ text, match }].
    function parts(text, query) {
        const words = fold(query).split(/\s+/).filter(w => w !== "")
        if (words.length === 0)
            return [{ text: text, match: false }]
        // Each character folds on its own, so a match in the folded text maps back to it.
        const chars = Array.from(text)
        const folded = chars.map(c => fold(c))
        const starts = []
        let flat = ""
        for (const f of folded) {
            starts.push(flat.length)
            flat += f
        }
        const marked = chars.map(() => false)
        for (const word of words) {
            for (let at = flat.indexOf(word); at >= 0; at = flat.indexOf(word, at + word.length)) {
                for (let i = 0; i < chars.length; ++i) {
                    if (starts[i] < at + word.length && starts[i] + folded[i].length > at)
                        marked[i] = true
                }
            }
        }
        const out = []
        chars.forEach((c, i) => {
            // A combining mark folds to nothing: it stays with the letter before it.
            const match = folded[i] === "" && i > 0 ? marked[i - 1] : marked[i]
            marked[i] = match
            if (out.length > 0 && out[out.length - 1].match === match)
                out[out.length - 1].text += c
            else
                out.push({ text: c, match: match })
        })
        return out
    }

    implicitWidth: row.implicitWidth
    implicitHeight: row.implicitHeight
    clip: row.implicitWidth > width
    Accessible.role: Accessible.StaticText
    Accessible.name: text

    Row {
        id: row
        anchors.verticalCenter: parent.verticalCenter

        Repeater {
            model: root.parts(root.text, root.query)
            delegate: T.Control {
                id: part
                required property var modelData
                anchors.verticalCenter: parent ? parent.verticalCenter : undefined
                implicitWidth: implicitContentWidth + leftPadding + rightPadding
                implicitHeight: implicitContentHeight
                leftPadding: modelData.match ? 1 : 0
                rightPadding: modelData.match ? 1 : 0
                background: Rectangle {
                    visible: part.modelData.match
                    radius: 2
                    color: Theme.highlight
                }
                contentItem: Label {
                    style: root.style
                    color: root.color
                    text: part.modelData.text
                }
            }
        }
    }
}
