import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

T.TextField {
    id: titleInput
    Layout.fillWidth: true; Layout.preferredHeight: 40
    padding: 0; verticalAlignment: TextInput.AlignVCenter
    Accessible.name: qsTr("Event title")
    selectByMouse: true
    color: Theme.fg; selectionColor: Theme.accentSoft; selectedTextColor: Theme.accentOnSoft
    renderType: Text.NativeRendering
    font.family: Theme.fontSans; font.pixelSize: Theme.px(24); font.weight: Font.DemiBold; font.letterSpacing: -0.8
    // .event-title:focus-visible: a line under the title while it has the focus.
    background: Item {
        Rectangle {
            visible: titleInput.activeFocus
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            implicitHeight: 1; color: Theme.lineStrong
        }
    }
    // A long title shows its start when the focus leaves it or a new title is set.
    onActiveFocusChanged: if (!activeFocus) ensureVisible(0)
    onTextChanged: if (!activeFocus) ensureVisible(0)
    // Centered as the input centers its text; its baselineOffset can keep an old height.
    Text {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        verticalAlignment: Text.AlignVCenter
        renderType: Text.NativeRendering
        visible: titleInput.text.length === 0 && titleInput.preeditText.length === 0
        font: titleInput.font; color: Theme.fgSubtle
        text: qsTr("Event title")
    }
}
