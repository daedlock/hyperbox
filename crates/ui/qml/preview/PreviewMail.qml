import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// An attached message in the previewer (attachments.md P6): read-only, as a card (subject, From,
// To, date, its text, its own files as tiles), at most 760px wide, at the top of the stage. Its
// files preview in the same overlay, one level down (`previewRequested`); "Back" returns.
//     PreviewMail { mail: { from, to, date, subject, text, files: [{ name, size, info, path }] } }
FocusScope {
    id: root

    property var mail: null
    readonly property string selectedText: body.selectedText
    signal previewRequested(int index)

    // The previewer's viewer interface.
    readonly property bool failed: mail === null
    readonly property bool needsPassword: false
    readonly property bool wrongPassword: false
    readonly property bool tooLarge: false
    function copySelection() { body.copy() }
    function pageDown() { view.contentY = Math.max(0, Math.min(view.contentHeight - view.height, view.contentY + view.height * 0.9)) }
    function pageUp() { view.contentY = Math.max(0, view.contentY - view.height * 0.9) }

    Flickable {
        id: view
        anchors.fill: parent
        clip: true
        contentHeight: card.height + 48
        boundsBehavior: Flickable.StopAtBounds
        interactive: false

        // .hb-qv__content--mail: max-width 760px; the card is a MessageCard's look.
        Surface {
            id: card
            x: Math.round((view.width - width) / 2) // a modal places its content (docs/adr/0003)
            y: 24
            width: Math.min(view.width - 48, 760)
            height: column.implicitHeight + 36
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: Theme.surfaceCard

            ColumnLayout {
                id: column
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 18 }
                spacing: 6

                Label {
                    Layout.fillWidth: true
                    style: Theme.text.subtitle
                    wrapMode: Text.WordWrap
                    text: root.mail?.subject ?? ""
                }
                GridLayout {
                    Layout.fillWidth: true
                    Layout.bottomMargin: 8
                    columns: 2
                    columnSpacing: 12
                    rowSpacing: 2
                    Repeater {
                        model: root.mail ? [
                            [qsTr("From"), root.mail.from],
                            [qsTr("To"), root.mail.to],
                            [qsTr("Date"), root.mail.date > 0 ? Format.exactTime(root.mail.date) : ""]
                        ].filter(r => r[1] !== "") : []
                        delegate: RowLayout {
                            required property var modelData
                            Layout.columnSpan: 2
                            Layout.fillWidth: true
                            spacing: 12
                            Label {
                                Layout.preferredWidth: 44
                                style: Theme.text.caption
                                color: Theme.fgSubtle
                                text: modelData[0]
                            }
                            Label {
                                Layout.fillWidth: true
                                style: Theme.text.row
                                color: Theme.fgMuted
                                elide: Text.ElideRight
                                text: modelData[1]
                            }
                        }
                    }
                }
                Separator { Layout.fillWidth: true }
                TextEdit {
                    id: body
                    Layout.fillWidth: true
                    Layout.topMargin: 12
                    Layout.maximumWidth: 60 * metrics.ch // the 60ch measure of plain-text mail
                    readOnly: true
                    selectByMouse: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.WordWrap
                    font.family: Theme.fontSans
                    font.pixelSize: 14
                    color: Theme.fg
                    selectionColor: Theme.highlight
                    selectedTextColor: Theme.fg
                    text: root.mail?.text ?? ""
                }
                StyleMetrics {
                    id: metrics
                    style: Theme.text.body
                }
                Flow {
                    visible: (root.mail?.files.length ?? 0) > 0
                    Layout.fillWidth: true
                    Layout.topMargin: 14
                    spacing: 8
                    Repeater {
                        model: root.mail?.files.length ?? 0
                        AttachmentTile {
                            required property int index
                            readonly property var file: root.mail.files[index]
                            name: file.name
                            size: Format.size(file.size)
                            kind: file.info.kind
                            source: file.info.damaged ? "" : "file://" + file.path.split("/").map(encodeURIComponent).join("/")
                            runsCode: file.info.kind === "program"
                            previewOnly: true
                            onPreviewClicked: root.previewRequested(index)
                        }
                    }
                }
            }
        }
    }
    WheelScroller {
        flickable: view
    }
}
