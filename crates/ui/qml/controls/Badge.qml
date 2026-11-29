import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A short tag: a folder on a thread, a count, a status. Badge { tone: "accent"; text: "3" }
// With `icon`, an 11 px icon leads the text (Badge { icon: "lock"; text: qsTr("Link only") }).
T.Control {
    id: root

    // neutral | accent | outline | danger | success | warning
    property string tone: "neutral"
    property string text
    property string icon

    readonly property bool outlined: tone !== "neutral" && tone !== "accent"

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-badge: height 20, padding 0 7px inside a 1 px border (transparent when not outlined).
    leftPadding: 8
    rightPadding: 8
    topPadding: 0
    bottomPadding: 0
    Accessible.role: Accessible.StaticText
    Accessible.name: text

    background: Rectangle {
        implicitHeight: 20
        radius: Theme.radiusSm
        color: root.tone === "neutral" ? Theme.surfaceSelected : root.tone === "accent" ? Theme.accentSoft : "transparent"
        border.width: root.outlined ? 1 : 0
        border.color: Theme.lineStrong
    }

    readonly property color ink: ({ neutral: Theme.fgMuted, accent: Theme.accentOnSoft, outline: Theme.fgMuted,
                                    danger: Theme.danger, success: Theme.success, warning: Theme.warning })[root.tone] ?? Theme.fgMuted

    contentItem: Row {
        spacing: 4
        Icon {
            visible: root.icon !== ""
            anchors.verticalCenter: parent.verticalCenter
            name: root.icon
            size: 11
            color: root.ink
        }
        Label {
            anchors.verticalCenter: parent.verticalCenter
            style: Theme.text.labelSm
            color: root.ink
            text: root.text
        }
    }
}
