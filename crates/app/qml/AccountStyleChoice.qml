import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// Settings › Appearance › Mail list › Account in the list (AccountMark README): three choice cards
// (ChoiceSurface, the theme picker's rule), each with a small list in that style, so the person sees
// what they choose, in the list's density (Comfortable: two lines and a larger avatar, as ThreadRow
// draws them). The preview's rows are the person's first three accounts in their own colors
// and icons; with fewer, sample accounts fill in. One tab stop on the chosen card; all four arrows,
// Home and End move the choice and the focus together; the list restyles at once.
T.Control {
    id: root

    // bar | dot | icon | avatar
    property string value: "bar"
    // [{ tone, iconPath, letter, avatar }], the person's accounts in sidebar order.
    property var accounts: []
    // compact | comfortable: the list's density (the Appearance setting).
    property string density: "compact"
    readonly property bool comfortable: density === "comfortable"

    signal activated(string value)

    readonly property var choices: [
        { value: "bar", label: qsTr("Bar"), detail: qsTr("A colored line at the left") },
        { value: "dot", label: qsTr("Dot"), detail: qsTr("A colored dot by the time") },
        { value: "icon", label: qsTr("Icon"), detail: qsTr("The account’s icon by the time") },
        { value: "avatar", label: qsTr("Avatar"), detail: qsTr("The account’s avatar by the time") }
    ]
    // Three rows: the first unread and selected, as a list shows one.
    readonly property var rows: {
        const samples = [{ tone: 1, letter: "W" }, { tone: 2, letter: "P" }, { tone: 4, letter: "S" }]
        const people = [
            { name: "Lina Haddad", time: "09:41", unread: true },
            { name: "Omar Farouk", time: "09:02", unread: false },
            { name: "Karim Saleh", time: qsTr("Mon"), unread: false }
        ]
        return people.map((p, i) => {
            const a = accounts.length >= 3 ? accounts[i] : samples[i]
            return Object.assign({}, p, { tone: a.tone, iconPath: a.iconPath ?? "", letter: a.letter ?? "", avatar: a.avatar ?? "" })
        })
    }
    // One card per row when there is no room for three readable previews.
    readonly property bool stacked: availableWidth < 560
    readonly property alias cards: cardRepeater

    function choose(index) {
        const choice = choices[Math.max(0, Math.min(choices.length - 1, index))]
        if (choice.value !== value) activated(choice.value)
    }

    implicitWidth: 560
    implicitHeight: grid.implicitHeight
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Account in the list")
    Keys.onPressed: event => {
        const at = choices.findIndex(c => c.value === value)
        switch (event.key) {
        case Qt.Key_Left:
        case Qt.Key_Up: choose(at - 1); break
        case Qt.Key_Right:
        case Qt.Key_Down: choose(at + 1); break
        case Qt.Key_Home: choose(0); break
        case Qt.Key_End: choose(choices.length - 1); break
        default: return
        }
        event.accepted = true
    }

    contentItem: GridLayout {
        id: grid
        columns: root.stacked ? 1 : 2
        columnSpacing: 8
        rowSpacing: 8
        Layout.maximumWidth: Number.POSITIVE_INFINITY

        Repeater {
            id: cardRepeater
            model: root.choices
            delegate: T.AbstractButton {
                id: card
                required property var modelData
                required property int index
                readonly property bool chosen: root.value === modelData.value
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                hoverEnabled: true
                focusPolicy: Qt.NoFocus
                Accessible.role: Accessible.RadioButton
                Accessible.name: modelData.label
                Accessible.description: modelData.detail
                Accessible.checked: chosen
                onClicked: {
                    root.forceActiveFocus(Qt.MouseFocusReason)
                    root.choose(index)
                }
                implicitHeight: content.implicitHeight

                background: ChoiceSurface {
                    selected: card.chosen
                    hovered: card.hovered
                    down: card.down
                    focused: card.chosen && root.visualFocus
                }

                contentItem: GridLayout {
                    id: content
                    columns: root.stacked ? 2 : 1
                    columnSpacing: 0
                    rowSpacing: 0

                    // The preview: three rows on the list's own ground.
                    Rectangle {
                        Layout.fillWidth: !root.stacked
                        Layout.preferredWidth: root.stacked ? 300 : -1
                        Layout.margins: 8
                        Layout.bottomMargin: root.stacked ? 8 : 0
                        implicitHeight: previewRows.implicitHeight + 12
                        radius: Theme.radiusSm
                        color: Theme.islands ? Theme.island : Theme.surface
                        border.width: 1
                        border.color: Theme.line
                        ColumnLayout {
                            id: previewRows
                            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter }
                            spacing: 1
                            Repeater {
                                model: root.rows
                                delegate: Item {
                                    id: previewRow
                                    required property var modelData
                                    required property int index
                                    Layout.fillWidth: true
                                    implicitHeight: root.comfortable ? 38 : 24
                                    // Selected: the row's fill, 12 px in, as in the list.
                                    Rectangle {
                                        anchors { fill: parent; leftMargin: 12; rightMargin: 6 }
                                        radius: Theme.radiusSm
                                        color: previewRow.index === 0 ? (Theme.islands ? Theme.islandSelected : Theme.surfaceSelected) : "transparent"
                                    }
                                    Rectangle {
                                        visible: card.modelData.value === "bar"
                                        x: 4
                                        y: root.comfortable ? 7 : 5
                                        width: 3
                                        height: parent.height - 2 * y
                                        radius: 1.5
                                        color: Theme.accountColor(previewRow.modelData.tone)
                                    }
                                    RowLayout {
                                        anchors { fill: parent; leftMargin: 14; rightMargin: 12 }
                                        spacing: 6
                                        Item {
                                            implicitWidth: 8
                                            implicitHeight: 8
                                            Rectangle {
                                                visible: previewRow.modelData.unread
                                                anchors.centerIn: parent
                                                width: 6
                                                height: 6
                                                radius: 3
                                                color: Theme.accentSolid
                                            }
                                        }
                                        Avatar {
                                            name: previewRow.modelData.name
                                            size: root.comfortable ? 24 : 16
                                        }
                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: 5
                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 6
                                                Label {
                                                    Layout.maximumWidth: 90
                                                    Layout.fillWidth: root.comfortable
                                                    style: Theme.text.caption
                                                    font.weight: previewRow.modelData.unread ? 600 : 400
                                                    color: previewRow.modelData.unread ? Theme.fg : Theme.fgMuted
                                                    elide: Text.ElideRight
                                                    text: previewRow.modelData.name
                                                }
                                                // The subject, as a placeholder line; Comfortable has it on its own line.
                                                Rectangle {
                                                    visible: !root.comfortable
                                                    Layout.fillWidth: true
                                                    Layout.minimumWidth: 8
                                                    implicitHeight: 6
                                                    radius: 3
                                                    color: previewRow.index === 0 ? Theme.surfacePressed : Theme.surfaceSelected
                                                }
                                                Item {
                                                    visible: root.comfortable
                                                    Layout.fillWidth: true
                                                }
                                                AccountMark {
                                                    objectName: "previewTimeDot"
                                                    visible: card.modelData.value === "dot"
                                                    tone: previewRow.modelData.tone
                                                    dotSize: 6
                                                }
                                                AccountMark {
                                                    visible: card.modelData.value === "icon"
                                                    tone: previewRow.modelData.tone
                                                    glyph: true
                                                    iconPath: previewRow.modelData.iconPath ?? ""
                                                    letter: previewRow.modelData.letter ?? ""
                                                    size: 13
                                                }
                                                AccountMark {
                                                    objectName: "previewTimeAvatar"
                                                    visible: card.modelData.value === "avatar"
                                                    tone: previewRow.modelData.tone
                                                    glyph: true
                                                    iconPath: previewRow.modelData.iconPath ?? ""
                                                    letter: previewRow.modelData.letter ?? ""
                                                    avatar: previewRow.modelData.avatar ?? ""
                                                    size: 15
                                                }
                                                Label {
                                                    Layout.minimumWidth: 30
                                                    horizontalAlignment: Text.AlignRight
                                                    style: Theme.text.caption
                                                    color: Theme.fgSubtle
                                                    font.features: { "tnum": 1 }
                                                    text: previewRow.modelData.time
                                                }
                                            }
                                            Rectangle {
                                                visible: root.comfortable
                                                Layout.preferredWidth: parent.width * 0.75
                                                implicitHeight: 6
                                                radius: 3
                                                color: previewRow.index === 0 ? Theme.surfacePressed : Theme.surfaceSelected
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // The foot: the name and one line; the check when chosen.
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 12
                        Layout.rightMargin: 12
                        Layout.topMargin: root.stacked ? 0 : 10
                        Layout.bottomMargin: root.stacked ? 0 : 12
                        Layout.alignment: Qt.AlignVCenter
                        spacing: 8
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Label {
                                style: Theme.text.row
                                color: Theme.fg
                                text: card.modelData.label
                            }
                            Label {
                                Layout.fillWidth: true
                                style: Theme.text.caption
                                color: Theme.fgMuted
                                elide: Text.ElideRight
                                text: card.modelData.detail
                            }
                        }
                        Icon {
                            Layout.alignment: Qt.AlignTop
                            Layout.topMargin: 2
                            visible: card.chosen
                            name: "check"
                            size: 14
                            color: Theme.fg
                        }
                    }
                }
            }
        }
    }
}
