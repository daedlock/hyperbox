import QtQuick
import Hyperbox.Ui

// A composition in a window of its own ("Pop out", Ctrl Shift Enter): the ComposeForm, flat, at
// 720 × 640. ComposeFlow fills it and keeps its draft; its title is the subject, or "New message".
// It has no transient parent: like a mail client's compose window it can sit beside or under the
// main window, and stays when that window closes. The app ID groups it with Hyperbox.
// Esc, the close button and the window's own close keep the draft (`closeRequested`); the flow
// hides the window and keeps it for the next pop out. The composition's toasts show here (`toast`,
// over the text): the person may not see the main window.
Window {
    id: win

    // The composition ({ key, draftId, kind, … }), or null while the window waits in the pool.
    property var state: null
    readonly property alias form: form
    readonly property alias toast: toast
    // True while the flow lets the window close for good (the app quits).
    property bool closing: false
    signal closeRequested()

    width: 720
    height: 640
    minimumWidth: 480
    minimumHeight: 400
    transientParent: null
    color: Theme.surfaceRaised
    title: form.subject.trim() !== "" ? form.subject.trim() : qsTr("New message")

    // The flow saves the draft and hides the window. The close itself is refused: Qt quits when the
    // last visible window closes, and with the main window hidden in the background that would end
    // Hyperbox. Qt closes every window before it quits, so a window in the pool, and every window
    // once the quit flow runs (`closing`), closes at once.
    onClosing: close => {
        if (win.closing || !win.state) return
        close.accepted = false
        win.closeRequested()
    }

    ComposeForm {
        id: form
        anchors.fill: parent
        windowed: true
        canPopOut: false
        focus: true
        onCloseClicked: win.closeRequested()
    }
    Toast {
        id: toast
        parent: form.toastArea
    }
}
