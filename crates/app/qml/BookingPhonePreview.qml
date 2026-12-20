import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// .pp: the public page at phone width, as the editor's live preview (artboards BookAppEditor,
// BookAppEditorDirty): it changes with the length, the start times, the limits, the color and
// the place. It shows the first day with free times so the times show; the public page itself
// opens with no day chosen (owner, 2026-11-28). Free times come from the hours, the limits and
// that day's busy times in the checked calendars of this computer.
Surface {
    id: root
    level: Theme.shadow.card
    radius: Theme.radiusLg
    color: Theme.surfaceCard
    // The event type as the editor holds it.
    property var eventType: ({ title: "", config: {} })
    property var schedule: null
    property string hostName
    implicitHeight: column.implicitHeight + 34

    readonly property var config: eventType.config ?? {}
    readonly property var durations: config.durations ?? [30]
    readonly property int duration: durations.includes(30) ? 30 : durations[0] ?? 30
    readonly property int increment: config.increment || 30
    readonly property int notice: config.minNotice ?? 240
    readonly property int ahead: config.horizon?.kind === "rolling" ? config.horizon.days : 365
    readonly property date month: new Date(BookingKit.today.getFullYear(), BookingKit.today.getMonth(), 1, 12)

    // The starts (minutes) of a day, from the hours and the limits; `busy` for that day.
    function starts(date, busy) {
        const iso = Qt.formatDate(date, "yyyy-MM-dd")
        let hours = schedule?.overrides?.[iso] ?? schedule?.weekly?.[date.getDay()] ?? []
        const today = BookingKit.today
        const dayStart = new Date(date.getFullYear(), date.getMonth(), date.getDate())
        const todayStart = new Date(today.getFullYear(), today.getMonth(), today.getDate())
        const days = Math.round((dayStart - todayStart) / 86400000)
        if (days < 0 || days > root.ahead) return []
        if (days === 0) {
            const earliest = BookingKit.minutesOf(today) + root.notice
            hours = hours.map(r => [Math.max(r[0], earliest), r[1]]).filter(r => r[1] > r[0])
        }
        const before = config.bufferBefore ?? 0, after = config.bufferAfter ?? 0
        const blocks = (busy ?? []).map(b => [b.start - after, b.end + before])
        const out = []
        for (const r of hours) {
            // Starts on the increment's grid from the range's start.
            for (let t = r[0]; t + root.duration <= r[1]; t += root.increment)
                if (!blocks.some(b => t < b[1] && t + root.duration > b[0])) out.push(t)
        }
        return out
    }
    readonly property var cells: {
        const first = month.getDay() === 0 ? 6 : month.getDay() - 1
        const count = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate()
        const out = []
        for (let i = 0; i < first; ++i) out.push({ n: 0 })
        for (let d = 1; d <= count; ++d) {
            const date = new Date(month.getFullYear(), month.getMonth(), d, 12)
            out.push({ n: d, date: date, free: starts(date, []).length > 0 })
        }
        return out
    }
    readonly property var picked: cells.find(c => c.free) ?? null
    // The picked day's busy times in the checked calendars.
    property var busy: []
    onPickedChanged: if (picked) busyCall.run("busy", { date: Qt.formatDate(picked.date, "yyyy-MM-dd") })
    Component.onCompleted: if (picked) busyCall.run("busy", { date: Qt.formatDate(picked.date, "yyyy-MM-dd") })
    BookingCall {
        id: busyCall
        onDone: answer => root.busy = (answer ?? []).filter(b => BookingKit.calendars.some(c => c.connectionId === String(b.account) && c.remoteId === b.remoteId && c.checkBusy))
    }
    readonly property var times: picked ? starts(picked.date, busy) : []

    ColumnLayout {
        id: column
        anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 20; rightMargin: 20; topMargin: 18 }
        spacing: 12
        RowLayout {
            spacing: 8
            Rectangle {
                implicitWidth: 24; implicitHeight: 24; radius: 12
                color: Theme.surfaceSelected
                Label { anchors.centerIn: parent; style: Theme.text.initials; lineHeight: Theme.px(24); text: BookingKit.initials(root.hostName) }
            }
            Label { style: Theme.text.label; color: Theme.fgMuted; text: root.hostName }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            Rectangle { implicitWidth: 3; implicitHeight: 20; radius: 2; color: BookingKit.color(root.config.color) }
            Label {
                Layout.fillWidth: true
                style: Theme.text.subtitle
                font.pixelSize: Theme.px(18)
                lineHeight: Theme.px(24)
                font.letterSpacing: -0.18
                elide: Text.ElideRight
                text: root.eventType.title || qsTr("Untitled")
            }
        }
        // The lengths wrap: an event type can offer six.
        Flow {
            visible: root.durations.length > 1
            Layout.fillWidth: true
            spacing: 6
            Repeater {
                model: root.durations
                delegate: Rectangle {
                    required property int modelData
                    implicitWidth: durLabel.implicitWidth + 20
                    implicitHeight: 26
                    radius: Theme.radiusSm
                    color: modelData === root.duration ? Theme.surfaceSelected : "transparent"
                    border.width: modelData === root.duration ? 0 : 1
                    border.color: Theme.lineStrong
                    Label { id: durLabel; anchors.centerIn: parent; style: Theme.text.labelSm; color: parent.modelData === root.duration ? Theme.fg : Theme.fgMuted; text: qsTr("%1 min").arg(parent.modelData) }
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: 14
            RowLayout {
                spacing: 6
                Icon { name: "clock"; size: 13; color: Theme.fgMuted }
                Label { style: Theme.text.caption; color: Theme.fgMuted; text: BookingKit.lengths(root.durations) }
            }
            RowLayout {
                spacing: 6
                readonly property var place: (root.config.locations ?? [])[0] ?? null
                visible: !!place
                Icon { visible: ["meet", "jitsi"].includes(parent.place?.kind); name: "video"; size: 13; color: Theme.fgMuted }
                Icon { visible: !["meet", "jitsi"].includes(parent.place?.kind); name: "map-pin"; size: 13; color: Theme.fgMuted }
                Label { Layout.maximumWidth: column.width - 19; style: Theme.text.caption; color: Theme.fgMuted; elide: Text.ElideRight; text: BookingKit.placeOf(parent.place) }
            }
        }
        Separator { Layout.fillWidth: true; Layout.leftMargin: -20; Layout.rightMargin: -20; Layout.topMargin: 2; Layout.bottomMargin: 2 }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 6
            RowLayout {
                Layout.fillWidth: true
                Label { Layout.fillWidth: true; style: Theme.text.heading; font.pixelSize: Theme.px(13); text: Format.locale.toString(root.month, "MMMM yyyy") }
                Icon { name: "chevron-left"; size: 16; color: Theme.fgMuted }
                Icon { name: "chevron-right"; size: 16; color: Theme.fgMuted }
            }
            GridLayout {
                Layout.fillWidth: true
                columns: 7
                columnSpacing: 0
                rowSpacing: 4
                Repeater {
                    model: [qsTr("Mon"), qsTr("Tue"), qsTr("Wed"), qsTr("Thu"), qsTr("Fri"), qsTr("Sat"), qsTr("Sun")]
                    delegate: Label {
                        required property string modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        horizontalAlignment: Text.AlignHCenter
                        style: Theme.text.labelSm
                        lineHeight: Theme.px(20)
                        color: Theme.fgSubtle
                        text: modelData
                    }
                }
                Repeater {
                    model: root.cells
                    delegate: Item {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        implicitHeight: 28
                        readonly property bool picked: root.picked && modelData.n === root.picked.n
                        Rectangle {
                            anchors.centerIn: parent
                            visible: parent.modelData.n > 0
                            width: 28; height: 28; radius: 14
                            color: parent.picked ? Theme.primary : parent.modelData.free ? Theme.islandCardPressed : "transparent"
                            border.width: parent.modelData.free && !parent.picked ? 1 : 0
                            border.color: Theme.controlOff
                            Label {
                                anchors.centerIn: parent
                                style: Theme.text.row
                                font.weight: parent.parent.modelData.free ? Font.DemiBold : Font.Normal
                                lineHeight: Theme.px(28)
                                color: parent.parent.picked ? Theme.fgOnPrimary : parent.parent.modelData.free ? Theme.fg : Theme.fgDisabled
                                text: parent.parent.modelData.n
                            }
                        }
                    }
                }
            }
        }
        Separator { Layout.fillWidth: true; Layout.leftMargin: -20; Layout.rightMargin: -20; Layout.topMargin: 2; Layout.bottomMargin: 2 }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 8
            Label {
                style: Theme.text.heading
                font.pixelSize: Theme.px(13)
                text: root.picked ? Format.locale.toString(root.picked.date, "dddd, MMM d") : qsTr("No free times in %1").arg(Format.locale.toString(root.month, "MMMM"))
            }
            GridLayout {
                Layout.fillWidth: true
                columns: 3
                columnSpacing: 6
                rowSpacing: 6
                Repeater {
                    model: root.times.slice(0, 6)
                    delegate: Rectangle {
                        required property int modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        implicitHeight: 30
                        radius: Theme.radiusSm
                        color: "transparent"
                        border.width: 1
                        border.color: Theme.lineStrong
                        Label { anchors.centerIn: parent; style: Theme.text.label; lineHeight: Theme.px(30); font.features: { "tnum": 1 }; text: BookingKit.clock(parent.modelData) }
                    }
                }
            }
            Label {
                visible: root.times.length > 6
                style: Theme.text.caption
                color: Theme.fgMuted
                text: BookingKit.count(root.times.length - 6, qsTr("1 more time on this day"), qsTr("%1 more times on this day"))
            }
        }
        RowLayout {
            Layout.bottomMargin: 0
            spacing: 6
            Icon { name: "globe"; size: 13; color: Theme.fgSubtle }
            Label { style: Theme.text.caption; color: Theme.fgSubtle; text: qsTr("People see times in their own time zone.") }
        }
    }
}
