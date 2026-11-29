import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// What a list or reader shows when there is nothing in it, in the pane where content would be:
//     EmptyState {
//         Layout.fillWidth: true
//         icon: "check"; title: qsTr("Inbox clear"); body: qsTr("Nothing new since 09:41.")
//         actions: [{ label: qsTr("Compose"), icon: "pencil", kbd: "C" }]
//     }
// An action is { label, icon, kbd, primary, ghost } (secondary by default), at most two.
// `extra` goes between the body and the actions (CalendarConnected: the calendars found).
// `emptyBox` shows the brand's empty box, 128 px, in place of the icon: the "Inbox clear" states
// (Hyperbox Brand hand-off: hyperbox-empty.svg; "The icon in use", empty state 128 px).
T.Control {
    id: root

    property string icon: "check"
    property bool emptyBox: false
    property string title
    property string body
    property var actions: []
    property Component extra: null

    signal actionClicked(int index)

    // .hb-empty__body: max-width 280px.
    readonly property int bodyMaxWidth: 280
    // CSS text-wrap: balance: the narrowest width that keeps the line count of a full-width wrap.
    readonly property int bodyWidth: balancedWidth(body, bodyMetrics.font, bodyMaxWidth)

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-empty: padding 48px 24px, gap 8px.
    topPadding: 48
    bottomPadding: 48
    leftPadding: 24
    rightPadding: 24
    spacing: 8
    Accessible.role: Accessible.Grouping
    Accessible.name: title
    Accessible.description: body

    // The lines a greedy word wrap at `width` makes, as Text.WordWrap breaks them.
    function wrappedLines(words, width) {
        let lines = 1
        let line = ""
        for (const word of words) {
            const next = line === "" ? word : line + " " + word
            if (line !== "" && bodyMetrics.advanceWidth(next) > width) {
                lines += 1
                line = word
            } else {
                line = next
            }
        }
        return lines
    }
    // `font` is an argument so the binding follows font changes.
    function balancedWidth(text, font, maxWidth) {
        const words = text.split(" ").filter(w => w !== "")
        const lines = wrappedLines(words, maxWidth)
        if (lines < 2)
            return maxWidth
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

    FontMetrics {
        id: bodyMetrics
        font.family: Theme.text.row.font.family
        font.pixelSize: Theme.text.row.font.pixelSize
        font.weight: Theme.text.row.font.weight
        font.letterSpacing: Theme.text.row.font.letterSpacing
    }

    contentItem: ColumnLayout {
        spacing: root.spacing

        Image {
            visible: root.emptyBox
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: 6
            Layout.preferredWidth: 128
            Layout.preferredHeight: 128
            source: root.emptyBox ? "../images/hyperbox-empty.png" : ""
            sourceSize: Qt.size(128, 128)
            smooth: true
            mipmap: true
            Accessible.ignored: true
        }
        Rectangle {
            // .hb-empty__icon: a 40 px tile, margin-bottom 6px.
            visible: !root.emptyBox
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: 6
            implicitWidth: 40
            implicitHeight: 40
            radius: Theme.radiusLg
            color: Theme.surfaceSelected
            Icon {
                anchors.centerIn: parent
                name: root.icon
                size: 20
            }
        }
        Label {
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: true
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.heading
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            text: root.title
        }
        Label {
            visible: root.body !== ""
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: true
            Layout.maximumWidth: root.bodyWidth
            style: Theme.text.row
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            text: root.body
        }
        Loader {
            active: root.extra !== null
            visible: active
            Layout.alignment: Qt.AlignHCenter
            sourceComponent: root.extra
        }
        Row {
            // .hb-empty__actions: gap 8px, margin-top 10px.
            visible: root.actions.length > 0
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: 10
            spacing: 8
            Repeater {
                model: root.actions
                Button {
                    required property var modelData
                    required property int index
                    variant: modelData.primary ? "primary" : modelData.ghost ? "ghost" : "secondary"
                    icon.name: modelData.icon ?? ""
                    text: modelData.label
                    kbd: modelData.kbd ?? ""
                    onClicked: root.actionClicked(index)
                }
            }
        }
    }
}
