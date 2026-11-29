import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The calendars a new account connected, under "… is ready" (artboard CalendarConnected): each
// with its swatch, then where to hide or recolor them. A server color is placed by the
// CalendarColors rule for this theme; a calendar without one gets a shade of the account color.
ColumnLayout {
    id: root

    // [{ name, color }] from AccountSetup's `calendarFound`.
    property var calendars: []
    property string account
    property int tone: 1

    readonly property var swatches: JSON.parse(AccountSetup.calendarSwatches(
        JSON.stringify(calendars.map(c => c.color ?? null)),
        [Theme.canvas, Theme.surface, Theme.surfaceHover, Theme.calOffHours].map(String).join(" ")))
    readonly property bool serverColors: swatches.some(s => s !== null)

    function shade(index) {
        const family = "cal" + (1 + (Math.max(1, tone) - 1) % 4)
        const tint = 1 + index % 3
        return Theme[family + "Bar" + (tint === 1 ? "" : String(tint))]
    }

    spacing: 8
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Calendars")

    // .hb-acct-label items in a centered wrap: max-width 320px, gap 6px 14px, margin-top 4px.
    readonly property var lines: {
        const out = [[]]
        let used = 0
        calendars.forEach((c, i) => {
            const width = 16 + Math.ceil(metrics.advanceWidth(c.name))
            const next = used === 0 ? width : used + 14 + width
            if (used > 0 && next > 320) {
                out.push([])
                used = width
            } else {
                used = next
            }
            out[out.length - 1].push(i)
        })
        return out
    }
    FontMetrics {
        id: metrics
        font.family: Theme.text.caption.font.family
        font.pixelSize: Theme.text.caption.font.pixelSize
        font.weight: Theme.text.caption.font.weight
    }
    Column {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 4
        spacing: 6
        Repeater {
            model: root.lines
            Row {
                id: line
                required property var modelData
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 14
                Repeater {
                    model: line.modelData
                    Row {
                        id: entry
                        required property int modelData
                        readonly property var calendar: root.calendars[modelData]
                        spacing: 6
                        Accessible.role: Accessible.ListItem
                        Accessible.name: calendar.name
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 10
                            height: 10
                            radius: Theme.radiusXs
                            color: root.swatches[entry.modelData] ?? root.shade(entry.modelData)
                        }
                        Label {
                            anchors.verticalCenter: parent.verticalCenter
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            text: entry.calendar.name
                        }
                    }
                }
            }
        }
    }
    Label {
        Layout.alignment: Qt.AlignHCenter
        Layout.maximumWidth: 300
        style: Theme.text.caption
        color: Theme.fgMuted
        wrapMode: Text.WordWrap
        horizontalAlignment: Text.AlignHCenter
        text: root.serverColors
            ? qsTr("They keep their colors from %1. You can hide any of them, or change its color, in the sidebar.").arg(root.account)
            : qsTr("These calendars have no colors, so each one gets a shade of the account color. You can hide any of them, or change its color, in the sidebar.")
    }
}
