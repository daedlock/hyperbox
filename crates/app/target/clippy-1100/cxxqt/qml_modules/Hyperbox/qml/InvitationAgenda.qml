import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The day around an invitation (.inv__agenda): the person's own events of that day and the
// invitation, on the calendar's event look. `agenda`: { day, note, from, to, px, events: [{ title,
// time, start, end, tone, shade, response, pending, past, col, cols }] }, hours as numbers.
ColumnLayout {
    id: root

    property var agenda: null
    readonly property real hour: agenda?.px ?? 36

    spacing: 0
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Your day")

    CalendarPalette { id: eventPalette }

    RowLayout {
        Layout.fillWidth: true
        Layout.bottomMargin: 6
        Label { style: Theme.text.labelSm; color: Theme.fgMuted; text: root.agenda?.day ?? "" }
        Item { Layout.fillWidth: true }
        Label { style: Theme.text.labelSm; color: Theme.fgMuted; text: root.agenda?.note ?? "" }
    }

    // .inv__grid: the hours from `from` to `to`; an event sits at its time (a time grid, ADR 0003).
    Item {
        id: grid
        Layout.fillWidth: true
        Layout.topMargin: 14
        Layout.bottomMargin: 7
        implicitHeight: ((root.agenda?.to ?? 0) - (root.agenda?.from ?? 0)) * root.hour

        Repeater {
            model: root.agenda ? root.agenda.to - root.agenda.from + 1 : 0
            delegate: Item {
                required property int index
                readonly property int at: root.agenda.from + index
                x: 0
                y: index * root.hour
                width: grid.width
                Rectangle { x: 0; width: parent.width; height: 1; color: Theme.line }
                Label {
                    x: 0
                    y: -7
                    width: 34
                    style: Theme.text.axis
                    color: Theme.fgMuted
                    font.features: { "tnum": 1 }
                    text: (parent.at % 12 || 12) + (parent.at < 12 ? " AM" : " PM")
                    Rectangle { z: -1; anchors.fill: parent; color: Theme.surface }
                }
            }
        }

        Item {
            id: blocks
            anchors { fill: parent; leftMargin: 40 }
            Repeater {
                model: root.agenda?.events ?? []
                delegate: CalendarEventBlock {
                    required property var modelData
                    readonly property real length: modelData.end - modelData.start
                    occurrence: ({
                        title: modelData.title, location: "", allDay: false, pending: modelData.pending === true,
                        response: ({ none: "unanswered", accepted: "yes", tentative: "maybe", declined: "no" })[modelData.response]
                            ?? modelData.response ?? "yes"
                    })
                    colors: eventPalette.eventColors(modelData.tone, modelData.shade ?? 1, "")
                    timeLabel: modelData.time
                    past: modelData.past === true
                    focusPolicy: Qt.NoFocus
                    hoverEnabled: false
                    y: (modelData.start - root.agenda.from) * root.hour + 1
                    height: Math.max(14, length * root.hour - 2)
                    x: modelData.cols === 2 && modelData.col === 1 ? blocks.width / 2 + 1 : 0
                    width: modelData.cols === 2 ? blocks.width / 2 - 1 : blocks.width
                }
            }
        }
    }
}
