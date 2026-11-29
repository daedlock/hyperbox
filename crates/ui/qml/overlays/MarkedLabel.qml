import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// One line of text with the parts that match `query` marked (mark.hb-mark: the highlight fill,
// radius 2px, padding 0 1px), ignoring case; cut at the end when it is too wide.
//     MarkedLabel { text: "Lina Haddad"; query: "li"; style: Theme.text.control }
Item {
    id: root

    property string text
    property string query
    property QtObject style: Theme.text.control
    property color color: Theme.fg

    // The text split around the matches of `query`: [{ text, match }].
    function parts(text, query) {
        if (query === "")
            return [{ text: text, match: false }]
        const escaped = query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
        return text.split(new RegExp("(" + escaped + ")", "i")).map((t, i) => ({ text: t, match: i % 2 === 1 }))
            .filter(part => part.text !== "")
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
