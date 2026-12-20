import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// One mailbox in the rail: RailItem { icon.name: "inbox"; text: qsTr("Unified Inbox"); kbd: "G I"; current: true }
// The name and shortcut show in the tooltip. `count` adds a count box (the Unified Inbox, the
// Outbox); `unread` adds the accent dot (an account's mark).
T.Button {
    id: control

    property string kbd
    // The mailbox on screen (aria-current="page").
    property bool current: false
    property bool unread: false
    // 1–99, then "99+"; 0 shows nothing (notifications.md C5). `countDanger`: a failed Outbox.
    property int count: 0
    property bool countDanger: false
    // An account's mark in place of the icon (.hb-rail--acct), 1 … 8.
    property int tone: 0
    // An account problem as a badge, in place of the unread dot: signIn | offline | cert |
    // failed | syncing.
    property string health: ""
    // Draws a state without input, for the gallery and the state matrix: hover | active | focus.
    property string forceState: ""

    readonly property bool showHover: hovered || forceState === "hover"
    readonly property bool showActive: down || forceState === "active"
    // Pressed over current over hover, as the CSS rules are ordered.
    readonly property color fill: showActive ? Theme.navPressed : current ? Theme.navSelected : showHover ? Theme.navHover : "transparent"

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0
    hoverEnabled: true
    display: T.AbstractButton.IconOnly
    Accessible.role: Accessible.Button
    Accessible.name: current ? text + ", " + qsTr("current") : text
    Accessible.description: KeyLabel.text(kbd)

    contentItem: Item {
        Icon {
            visible: control.tone === 0
            anchors.centerIn: parent
            name: control.icon.name
            size: 18
            color: control.current || control.showHover ? Theme.fg : Theme.fgSubtle
        }
        // .hb-rail--acct: an account's mark, 10 px.
        AccountMark {
            visible: control.tone > 0
            anchors.centerIn: parent
            tone: Math.max(1, control.tone)
            dotSize: 10
        }
    }

    background: Rectangle {
        implicitWidth: 36 // .hb-rail: 36 × 36
        implicitHeight: 36
        radius: Theme.radiusMd
        color: control.fill
        StateFade on color { instant: () => control.showHover || control.showActive }

        // .hb-rail__count: a 6 px dot ringed 2 px in the item's own fill, 7 px from the top right
        // (9 px on an account's mark, so it joins the mark).
        Rectangle {
            visible: control.unread && control.count === 0 && control.health === ""
            readonly property int inset: control.tone > 0 ? 7 : 5
            anchors { top: parent.top; right: parent.right; topMargin: inset; rightMargin: inset }
            width: 10
            height: 10
            radius: 5
            color: control.fill.a > 0 ? control.fill : Theme.navGround
            Rectangle {
                anchors.centerIn: parent
                width: 6
                height: 6
                radius: 3
                color: Theme.accentSolid
            }
        }

        // .hb-rail__num: a 14 px count box at -3 px from the top right, surface-selected, 600 10/14.
        Rectangle {
            visible: control.count > 0
            anchors { top: parent.top; right: parent.right; topMargin: -3; rightMargin: -3 }
            implicitWidth: Math.max(14, number.implicitWidth + 6)
            implicitHeight: 14
            radius: Theme.radiusXs
            color: Theme.navSelected
            Label {
                id: number
                anchors.centerIn: parent
                style: Theme.text.micro
                lineHeight: Theme.px(14)
                font.features: { "tnum": 1 }
                color: control.countDanger ? Theme.danger : Theme.fg
                text: control.count > 99 ? "99+" : control.count
            }
        }

        // .hb-rail__badge: an account problem, a 10 px icon in a 1 px ring of the item's fill, at
        // 4 px from the bottom right. First sync: a spinner after delay-spinner.
        Rectangle {
            visible: control.health !== "" && (control.health !== "syncing" || badgeSpinner.shown)
            anchors { bottom: parent.bottom; right: parent.right; bottomMargin: 4; rightMargin: 4 }
            width: 12
            height: 12
            radius: 6
            color: control.fill.a > 0 ? control.fill : Theme.navGround
            Icon {
                visible: control.health !== "syncing"
                anchors.centerIn: parent
                name: control.health === "offline" ? "wifi-off" : control.health === "cert" ? "shield-off" : "alert"
                size: 10
                color: control.health === "offline" ? Theme.warning : control.health === "signIn" || control.health === "cert" ? Theme.danger : Theme.fgMuted
            }
            Spinner {
                id: badgeSpinner
                property bool shown: false
                visible: control.health === "syncing"
                anchors.centerIn: parent
                size: 10
                decorative: true
                Timer {
                    running: control.health === "syncing"
                    interval: Theme.timing.delaySpinner
                    onRunningChanged: if (!running) badgeSpinner.shown = false
                    onTriggered: badgeSpinner.shown = true
                }
            }
        }

        FocusRing {
            visible: control.visualFocus || control.forceState === "focus"
            radius: Theme.radiusMd
        }
    }

    Tooltip {
        // The rail is at the window edge: open to the right, centered on the item.
        x: control.width + Theme.space2
        y: Math.round((control.height - height) / 2)
        visible: control.hovered || control.visualFocus
        text: control.text
        kbd: control.kbd
    }
}
