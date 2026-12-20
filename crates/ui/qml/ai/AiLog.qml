import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// An AI run's log, for any AI feature (the app's `ai_run` fills it): what the agent did (each
// tool call and how it ended), the feature's own lines (an image and why it was not used, the
// check of the answer), and the answer as the backend writes it. Selectable, so a line can be
// copied; it follows the end while the run writes, unless the person scrolled up.
//     AiLog { log: editor.aiLog; stream: editor.aiStream; onCloseRequested: … }
Surface {
    id: root

    // The run's log lines, and the answer so far.
    property string log: ""
    property string stream: ""
    signal closeRequested()

    readonly property string text: {
        const log = root.log
        const answer = root.stream
        if (log === "" && answer === "") return ""
        return log + (answer === "" ? "" : (log === "" ? "" : "\n\n") + qsTr("Answer so far:") + "\n" + answer)
    }

    level: Theme.shadow.popover
    radius: Theme.radiusLg
    color: Theme.surfaceRaised
    implicitHeight: 260

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Icon { name: "list"; size: 13; color: Theme.fgMuted }
            Label { style: Theme.text.label; text: qsTr("AI log"); Layout.fillWidth: true }
            IconButton {
                objectName: "signatureAiLogCopy"
                size: "sm"
                icon.name: "copy"
                text: qsTr("Copy the log")
                enabled: root.text !== ""
                onClicked: {
                    logText.selectAll()
                    logText.copy()
                    logText.deselect()
                }
            }
            IconButton {
                objectName: "signatureAiLogClose"
                size: "sm"
                icon.name: "x"
                text: qsTr("Close the log")
                onClicked: root.closeRequested()
            }
        }

        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentHeight: logText.implicitHeight
            boundsBehavior: Flickable.StopAtBounds
            // Follows the end while it is there.
            property bool atEnd: true
            onContentYChanged: atEnd = contentY + height >= contentHeight - 4
            onContentHeightChanged: if (atEnd) contentY = Math.max(0, contentHeight - height)
            WheelScroller { flickable: scroller }

            TextEdit {
                id: logText
                objectName: "signatureAiLogText"
                width: scroller.width
                readOnly: true
                selectByMouse: true
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                font: Qt.font({ family: Theme.fontMono, pixelSize: Theme.px(11) })
                color: Theme.fg
                selectionColor: Theme.accentSoft
                selectedTextColor: Theme.accentOnSoft
                text: root.text === "" ? qsTr("Nothing yet. The log shows the next AI run.") : root.text
            }
        }
    }
}
