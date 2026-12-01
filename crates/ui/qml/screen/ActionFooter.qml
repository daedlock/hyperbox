import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The bar under a page with steps or unsaved changes (.bk-foot, Booking app setup and editor): a
// note on the left with its mark, the actions on the right, in the page's column, a line above.
//     ActionFooter { mark: "warn"; note: qsTr("Unsaved changes")
//                    Button { variant: "ghost"; text: qsTr("Discard") } Button { variant: "primary"; text: qsTr("Save") } }
// `mark`: an icon name (fg-subtle, or `markColor`), "warn" or "bad" for a 6 px dot in warning or
// danger, "" for none. The note is a polite status for screen readers.
Rectangle {
    id: root

    property string mark
    property color markColor: Theme.fgSubtle
    property string note
    // The page's column: at most `columnWidth`, centered, 48 px sides (24 px when narrow), as the
    // Settings pages.
    property int columnWidth: 720
    readonly property int sideMargin: width < 640 ? 24 : 48
    default property alias actions: actionRow.data

    implicitHeight: 60
    color: Theme.pageGround

    Separator { anchors { left: parent.left; right: parent.right; top: parent.top } }

    RowLayout {
        anchors { top: parent.top; bottom: parent.bottom }
        width: Math.min(root.columnWidth, parent.width - 2 * root.sideMargin)
        x: Math.max(root.sideMargin, (parent.width - width) / 2)
        spacing: 8

        // .bk-foot__note: 400 12px/16px fg-muted, its mark 8 px before it, 24 px before the actions.
        RowLayout {
            Layout.fillWidth: true
            Layout.rightMargin: 24
            spacing: 8
            Icon {
                visible: root.note !== "" && root.mark !== "" && root.mark !== "warn" && root.mark !== "bad"
                name: visible ? root.mark : ""
                size: 14
                color: root.markColor
            }
            Rectangle {
                visible: root.note !== "" && (root.mark === "warn" || root.mark === "bad")
                implicitWidth: 6
                implicitHeight: 6
                radius: 3
                color: root.mark === "bad" ? Theme.danger : Theme.warning
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: root.note
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
        }
        RowLayout {
            id: actionRow
            spacing: 8
        }
    }
}
