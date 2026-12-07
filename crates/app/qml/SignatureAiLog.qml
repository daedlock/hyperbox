import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The AI run's log in the signature sheet (opened with Log in the tool row): what the tool did
// (each tool call and how it ended), each image and why one was not used, Hyperbox's check, and
// the answer as the tool writes it. Selectable, so a line can be copied; it follows the end while
// the run writes, unless the person scrolled up.
Surface {
    id: root

    required property QtObject editor
    signal closeRequested()

    readonly property string text: {
        const log = editor.aiLog
        const answer = editor.aiStream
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
                font: Qt.font({ family: Theme.fontMono, pixelSize: 11 })
                color: Theme.fg
                selectionColor: Theme.accentSoft
                selectedTextColor: Theme.accentOnSoft
                text: root.text === "" ? qsTr("Nothing yet. The log shows the next AI run.") : root.text
            }
        }
    }
}
