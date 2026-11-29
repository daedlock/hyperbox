import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Centered text that wraps as CSS `text-wrap: balance` with a max-width: the narrowest width that
// keeps the line count of a wrap at `maximumWidth`. In a layout:
//     BalancedLabel { Layout.alignment: Qt.AlignHCenter; maximumWidth: 280; text: qsTr("…") }
Label {
    id: root

    property int maximumWidth: 280
    // `font` is an argument so the binding follows font changes.
    readonly property int balancedWidth: balance(text, font, maximumWidth)

    // The lines a greedy word wrap at `width` makes, as Text.WordWrap breaks them.
    function wrappedLines(words, width) {
        let lines = 1
        let line = ""
        for (const word of words) {
            const next = line === "" ? word : line + " " + word
            if (line !== "" && metrics.advanceWidth(next) > width) {
                lines += 1
                line = word
            } else {
                line = next
            }
        }
        return lines
    }
    function balance(text, font, maxWidth) {
        const words = text.split(" ").filter(w => w !== "")
        const lines = wrappedLines(words, maxWidth)
        if (lines < 2)
            return Math.min(maxWidth, Math.ceil(metrics.advanceWidth(text)))
        let low = 0
        let high = maxWidth
        while (high - low > 1) {
            const mid = Math.floor((low + high) / 2)
            if (wrappedLines(words, mid) > lines)
                low = mid
            else
                high = mid
        }
        return high
    }

    Layout.fillWidth: true
    Layout.maximumWidth: balancedWidth
    wrapMode: Text.WordWrap
    horizontalAlignment: Text.AlignHCenter

    FontMetrics {
        id: metrics
        font: root.font
    }
}
