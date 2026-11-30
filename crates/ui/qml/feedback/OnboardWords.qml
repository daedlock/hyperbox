import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The words under the onboarding scene on a full page (artboards CalendarOnboard, MailOnboard:
// .ob__col): the title 16 px under the scene, one line 6 px under the title, at most 380 px wide.
//     OnboardWords { title: qsTr("Getting your events"); body: qsTr("This takes a few seconds."); rising: phase === "done" }
// `rising`: the done sequence plays. The words fade in and rise 4 px from 600 ms, as the brand
// mark settles in the scene; at motion scale 0 they show at once.
ColumnLayout {
    id: root

    property alias title: titleLabel.text
    property alias body: bodyLabel.text
    property bool rising: false
    readonly property alias titleItem: titleLabel
    readonly property alias bodyItem: bodyLabel

    Layout.alignment: Qt.AlignHCenter
    Layout.fillWidth: true
    Layout.maximumWidth: 380
    Layout.topMargin: 16
    spacing: 6

    property real shown: 1
    opacity: shown
    transform: Translate { y: 4 * (1 - root.shown) }
    onRisingChanged: if (!rising) shown = 1
    SequentialAnimation {
        running: root.rising && Theme.motionScale > 0
        PropertyAction { target: root; property: "shown"; value: 0 }
        PauseAnimation { duration: 600 * Theme.motionScale }
        NumberAnimation {
            target: root; property: "shown"; to: 1; duration: 400 * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
    }

    Label {
        id: titleLabel
        Layout.fillWidth: true
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        style: Theme.text.title
        color: Theme.fg
        Accessible.role: Accessible.Heading
    }
    Label {
        id: bodyLabel
        Layout.fillWidth: true
        visible: text !== ""
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        style: Theme.text.body
        color: Theme.fgMuted
    }
}
