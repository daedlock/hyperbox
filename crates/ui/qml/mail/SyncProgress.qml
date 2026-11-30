import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The first download of an account, as a card at the top of the list: the account dot, the title,
// "2,340 of 18,200" and a 4 px progress bar, and a line that says reading and search still work.
// Without a total it shows "2,340 messages" and no bar: a bar that cannot fill would promise an end.
// SyncProgress { tone: 2; title: qsTr("Downloading Fastmail"); done: 2340; total: 18200 }
T.Control {
    id: root

    property int tone: 1
    property string title: qsTr("Downloading your mail")
    property int done: 0
    // 0 when the total is not known: the count stands alone and the bar hides.
    property int total: 0

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-sync: padding 12px 14px, gap 8px.
    topPadding: 12
    bottomPadding: 12
    leftPadding: 14
    rightPadding: 14
    Accessible.role: Accessible.StatusBar
    Accessible.name: title

    background: Surface {
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
    }

    contentItem: ColumnLayout {
        spacing: 8

        // .hb-sync__top: gap 8px, fg at 500; the count is pushed right in fg-muted at 400.
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: false
            spacing: 8
            AccountMark { tone: root.tone }
            Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                style: Theme.text.labelSm
                elide: Text.ElideRight
                text: root.title
            }
            Label {
                style: Theme.text.caption
                color: Theme.fgMuted
                font.features: { "tnum": 1 }
                // Whole numbers with the locale's group separator: "2,340 of 18,200".
                text: root.total > 0
                    ? qsTr("%1 of %2").arg(root.done.toLocaleString(Format.locale, "f", 0)).arg(root.total.toLocaleString(Format.locale, "f", 0))
                    : qsTr("%1 messages").arg(root.done.toLocaleString(Format.locale, "f", 0))
            }
        }

        T.ProgressBar {
            id: bar
            visible: root.total > 0
            Layout.fillWidth: true
            implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight)
            from: 0
            to: Math.max(1, root.total)
            value: root.done
            Accessible.role: Accessible.ProgressBar
            Accessible.name: root.title
            // .hb-progress: 4 px, --skeleton on a card (surface-card-pressed); the fill is accent-solid.
            background: Rectangle {
                implicitHeight: 4
                radius: 2
                color: Theme.surfaceCardPressed
            }
            contentItem: Item {
                implicitHeight: 4
                Rectangle {
                    anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                    width: bar.visualPosition * parent.width // a progress fill: a share of the track
                    radius: 2
                    color: Theme.accentSolid
                    Behavior on width {
                        NumberAnimation { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
                    }
                }
            }
        }

        Label {
            Layout.fillWidth: true
            style: Theme.text.caption
            color: Theme.fgMuted
            wrapMode: Text.Wrap
            text: qsTr("You can read and search what is already here.")
        }
    }
}
