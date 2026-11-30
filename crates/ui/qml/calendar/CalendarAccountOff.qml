import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// An account in the calendar panel whose calendar is off (CalendarList `off`, artboard
// CalendarTurnOn "partial"): a hollow mark in the account's color, a muted name, no chevron, and
// "Connect" at the end on hover, keyboard focus or selection. It lines up with the SidebarGroup
// heads around it. A click selects it: the page then shows that account's onboarding.
//     CalendarAccountOff { text: account.name; tone: account.tone; selected: scope === account.key }
// `busy`: its calendar connects now (a small spinner in place of Connect). `missing`: the account
// has no calendar Hyperbox can find (the end says so and offers nothing). `pulse()`: two soft
// accent pulses (1200 ms each, ease-pulse) that point at the accounts still off, after the first
// calendar connects; none with reduced motion.
T.AbstractButton {
    id: root

    property int tone: 1
    property bool selected: false
    property bool busy: false
    property bool missing: false
    property bool onIsland: false
    // The shortcut that selects it ("G 2"), shown in the tooltip.
    property string kbd

    function pulse() {
        if (Theme.motionScale > 0) pulsing.restart()
    }

    Layout.fillWidth: true
    implicitHeight: 28
    leftPadding: 10
    rightPadding: 10
    spacing: 10
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Button
    Accessible.name: qsTr("%1, calendar off").arg(text)
    Accessible.description: missing ? qsTr("No calendar found") : qsTr("Connect")

    readonly property bool showConnect: !busy && !missing && (hovered || visualFocus || selected)

    contentItem: RowLayout {
        spacing: root.spacing
        // .gh__mark: 15 px wide; the hollow dot (.hb-callist__hollow: 8 px, a 1.5 px ring).
        Item {
            implicitWidth: 15
            implicitHeight: 15
            Rectangle {
                anchors.centerIn: parent
                width: 8
                height: 8
                radius: 4
                color: "transparent"
                border.width: 1.5
                border.color: [Theme.acct1, Theme.acct2, Theme.acct3, Theme.acct4][(root.tone - 1) % 4] ?? Theme.acct1
            }
        }
        Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            style: Theme.text.label
            font.weight: root.selected ? 600 : 500
            color: root.selected || root.down ? Theme.fg : Theme.fgMuted
            elide: Text.ElideRight
            text: root.text
        }
        Spinner {
            visible: root.busy && moving
            size: 12
            decorative: true
        }
        Label {
            visible: !root.busy
            style: Theme.text.caption
            font.weight: 500
            color: root.missing ? Theme.fgSubtle : Theme.fgMuted
            text: root.missing ? qsTr("No calendar") : qsTr("Connect")
            opacity: root.missing || root.showConnect ? 1 : 0
            Behavior on opacity {
                OpacityAnimator {
                    duration: Theme.fade(Theme.duration.fast)
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.standard
                }
            }
        }
    }

    background: Rectangle {
        radius: Theme.radiusMd
        color: root.down ? (root.onIsland ? Theme.surfacePressed : Theme.navPressed)
            : root.selected ? (root.onIsland ? Theme.surfaceSelected : Theme.navSelected)
            : root.hovered ? (root.onIsland ? Theme.surfaceHover : Theme.navHover) : "transparent"
        StateFade on color { instant: () => root.hovered || root.down }
        FocusRing { visible: root.visualFocus; radius: Theme.radiusMd }
        // The pulse: an inset 1 px accent ring at 60%, in and out twice.
        Rectangle {
            id: ring
            anchors.fill: parent
            radius: Theme.radiusMd
            color: "transparent"
            border.width: 1
            border.color: Qt.alpha(Theme.accentSolid, 0.6)
            opacity: 0
            visible: pulsing.running
        }
    }
    SequentialAnimation {
        id: pulsing
        loops: 2
        OpacityAnimator {
            target: ring; from: 0; to: 1; duration: Theme.duration.pulse / 2
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.pulse
        }
        OpacityAnimator {
            target: ring; from: 1; to: 0; duration: Theme.duration.pulse / 2
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.pulse
        }
    }

    Tooltip {
        x: root.width + Theme.space2
        y: Math.round((root.height - height) / 2)
        visible: root.hovered && !root.pressed
        text: root.missing ? qsTr("%1 has no calendar").arg(root.text) : qsTr("Connect the %1 calendar").arg(root.text)
        kbd: root.kbd
    }
}
