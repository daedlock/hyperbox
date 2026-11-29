import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Lives over the writing area only. Draft text and its selection stay mounted underneath.
DropArea {
    id: target
    objectName: "composeBodyDrop"
    property bool reply: false
    readonly property bool compact: Window.window ? Window.window.width < 892 : false
    // A compositor may advertise URI lists before it exposes the URLs. -1 means unknown count.
    property int count: 0
    property string instruction: ""
    readonly property bool active: containsDrag && count !== 0
    signal filesDropped(var urls)

    function offeredUrls(event) {
        return Array.from(event.urls ?? [], url => url.toString())
    }
    function local(url) { return /^file:/i.test(url) }
    function enterFiles(drag) {
        const urls = offeredUrls(drag)
        const formats = Array.from(drag.formats ?? []).concat(Array.from(drag.keys ?? []))
        const uriList = formats.some(type => type.toLowerCase().split(";")[0].trim() === "text/uri-list")
        count = !urls.length && uriList ? -1 : urls.filter(local).length
        if (count < 0) instruction = reply ? qsTr("Drop to attach files to your reply") : qsTr("Drop to attach files")
        else if (count > 0) instruction = reply
            ? (count === 1 ? qsTr("Drop to attach 1 file to your reply") : qsTr("Drop to attach %1 files to your reply").arg(count))
            : (count === 1 ? qsTr("Drop to attach 1 file") : qsTr("Drop to attach %1 files").arg(count))
        drag.accepted = count !== 0
    }
    function cancel() { count = 0 }
    onEntered: drag => enterFiles(drag)
    onExited: cancel()
    function dropFiles(drop) {
        const urls = count !== 0 ? offeredUrls(drop).filter(local) : []
        if (urls.length) {
            drop.accept(Qt.CopyAction)
            filesDropped(urls)
        } else {
            drop.accepted = false
        }
        cancel()
    }
    onDropped: drop => dropFiles(drop)
    Item {
        anchors.fill: parent
        opacity: target.active ? 1 : 0
        visible: opacity > 0
        Behavior on opacity {
            NumberAnimation { duration: target.compact ? 0 : Theme.fade(Theme.duration.base); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
        }
        Rectangle { anchors.fill: parent; color: Theme.surfaceRaised; opacity: 0.87 }
        GridLayout {
            anchors.centerIn: parent
            width: Math.min(parent.width - 24, implicitWidth)
            columns: target.reply ? 2 : 1
            columnSpacing: 8
            rowSpacing: 10
            Icon { Layout.alignment: Qt.AlignCenter; name: "paperclip"; size: target.reply ? 24 : 36; color: Theme.fg }
            Label {
                text: target.instruction
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                font.pixelSize: target.reply ? 16 : 20
                font.weight: Font.DemiBold
                Accessible.role: Accessible.StatusBar
            }
        }
    }
}
