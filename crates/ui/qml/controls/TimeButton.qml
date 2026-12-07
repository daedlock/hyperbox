import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A time in a form (.event-time, artboards EventCreate, EventTimeStart, EventTimeEnd): the time as
// text, the date's look, that opens a TimeWheel over itself.
//     TimeButton { minute: 960; clock: m => …; label: qsTr("Start time"); onTurned: m => start = m }
// The wheel turns the time live (`turned`); Esc on the wheel turns it back to the minute it opened
// on, so a host only follows `turned`. The button looks pressed while its wheel is open. Space,
// Enter, Up, Down or Alt+Down open it, as a click does. `first`, `last` and `lengthFrom` go to the
// wheel (an end: from 15 minutes after the start, each row with its length). The wheel is made on
// the first open and kept.
T.Button {
    id: control

    property int minute: 0
    property int first: 0
    property int last: 23 * 60 + 45
    property int lengthFrom: -1
    property var clock: m => Format.locale.toString(new Date(2000, 0, 1, 0, m), Format.locale.timeFormat(Locale.ShortFormat))
    // The accessible name ("Start time"); the button reads it with the time.
    property string label
    readonly property bool open: wheel.item?.visible ?? false
    readonly property var wheelItem: wheel.item

    signal turned(int minute)

    function openWheel() {
        wheel.active = true
        if (!wheel.item.visible) wheel.item.open()
    }

    text: clock(minute)
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    leftPadding: 0
    rightPadding: 0
    leftInset: -2
    rightInset: -2
    implicitWidth: Math.ceil(implicitContentWidth) + 2
    implicitHeight: Theme.controlMd
    Accessible.role: Accessible.ComboBox
    Accessible.name: label + ", " + clock(minute)
    onClicked: openWheel()
    Keys.onPressed: event => {
        if ([Qt.Key_Up, Qt.Key_Down, Qt.Key_Return, Qt.Key_Enter].includes(event.key)) {
            event.accepted = true
            openWheel()
        }
    }

    contentItem: Label {
        style: Theme.text.control
        // Tabular digits: a new time does not move what follows it.
        font.features: { "tnum": 1 }
        text: control.text
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        color: control.enabled ? Theme.fg : Theme.fgDisabled
    }
    // .event-time.is-open: pressed, with a hairline, while the wheel is open.
    background: Rectangle {
        radius: Theme.radiusSm
        color: control.open ? Theme.surfaceRaisedSelected : control.hovered && control.enabled ? Theme.surfaceRaisedHover : "transparent"
        border.width: control.open ? 1 : 0
        border.color: Theme.fgMuted
        FocusRing { visible: control.visualFocus && !control.open; radius: parent.radius }
    }

    Loader {
        id: wheel
        active: false
        sourceComponent: TimeWheel {
            property int opening
            anchor: control
            value: control.minute
            first: control.first
            last: control.last
            lengthFrom: control.lengthFrom
            clock: control.clock
            label: control.label
            onAboutToShow: opening = control.minute
            onTurned: m => control.turned(m)
            onRejected: if (control.minute !== opening) control.turned(opening)
        }
    }
}
