import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// Settings › General › Sender photos › Senders with no photo: one choice card per style
// (ChoiceSurface, as AccountStyleChoice), each with three senders in that style. The samples are
// bundled pictures, so the page asks DiceBear for nothing. One tab stop on the chosen card; Left,
// Right, Home and End step through the cards, Up and Down through the rows.
T.Control {
    id: root

    // "initials", or a DiceBear style (hyperbox_avatars::FaceStyle).
    property string value: "initials"

    signal activated(string value)

    // DiceBear's own names for its styles.
    readonly property var choices: [
        { value: "initials", label: qsTr("Initials") },
        { value: "notionists-neutral", label: "Notionists" },
        { value: "lorelei-neutral", label: "Lorelei" },
        { value: "open-peeps", label: "Open Peeps" },
        { value: "thumbs", label: "Thumbs" },
        { value: "pixel-art-neutral", label: "Pixel Art" },
        { value: "shapes", label: "Shapes" },
        { value: "glass", label: "Glass" }
    ]
    readonly property var people: ["Lina Haddad", "Omar Farouk", "Karim Saleh"]
    readonly property int columns: availableWidth < Theme.px(520) ? 2 : 4
    readonly property alias cards: cardRepeater

    function choose(index) {
        if (index < 0 || index >= choices.length) return
        if (choices[index].value !== value) activated(choices[index].value)
    }

    implicitWidth: 560
    implicitHeight: grid.implicitHeight
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Senders with no photo")
    Keys.onPressed: event => {
        const at = choices.findIndex(c => c.value === value)
        switch (event.key) {
        case Qt.Key_Left: choose(at - 1); break
        case Qt.Key_Right: choose(at + 1); break
        case Qt.Key_Up: choose(at - columns); break
        case Qt.Key_Down: choose(at + columns); break
        case Qt.Key_Home: choose(0); break
        case Qt.Key_End: choose(choices.length - 1); break
        default: return
        }
        event.accepted = true
    }

    contentItem: GridLayout {
        id: grid
        columns: root.columns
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
                Accessible.checked: chosen
                onClicked: {
                    root.forceActiveFocus(Qt.MouseFocusReason)
                    root.choose(index)
                }
                implicitHeight: content.implicitHeight + topPadding + bottomPadding
                padding: 8
                bottomPadding: 10

                background: ChoiceSurface {
                    selected: card.chosen
                    hovered: card.hovered
                    down: card.down
                    focused: card.chosen && root.visualFocus
                }

                contentItem: ColumnLayout {
                    id: content
                    spacing: 10

                    // The mail list's own ground, so a sample looks as it does in the list.
                    Rectangle {
                        Layout.fillWidth: true
                        implicitWidth: faces.implicitWidth + 24
                        implicitHeight: faces.implicitHeight + 24
                        radius: Theme.radiusSm
                        color: Theme.islands ? Theme.island : Theme.surface
                        border.width: 1
                        border.color: Theme.line
                        RowLayout {
                            id: faces
                            anchors.centerIn: parent
                            spacing: 8
                            Repeater {
                                model: root.people
                                delegate: Avatar {
                                    required property string modelData
                                    required property int index
                                    name: modelData
                                    size: 28
                                    photoSource: card.modelData.value === "initials" ? ""
                                        : "qrc:/qt/qml/Hyperbox/Ui/qml/images/face-" + card.modelData.value + "-" + (index + 1) + ".png"
                                }
                            }
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 4
                        Layout.rightMargin: 4
                        spacing: 6
                        Label {
                            Layout.fillWidth: true
                            style: Theme.text.row
                            color: Theme.fg
                            elide: Text.ElideRight
                            text: card.modelData.label
                        }
                        Icon {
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
