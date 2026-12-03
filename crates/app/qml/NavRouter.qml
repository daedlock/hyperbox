import QtQuick
import Hyperbox.Ui

// One back and forward path: the mouse's side buttons and Alt+Left/Right go to the surface on
// screen, the mail or Settings. That surface also takes the two-finger swipe (AppShell, NavStack),
// so the three inputs do the same. The calendar handles its own (previous and next range).
// A surface has canNavigateBack, canNavigateForward, navigateBack() and navigateForward().
// The router lies over the window, so the side buttons also work over a mail's web view; it takes
// only those buttons, and the gestures look through it.
Item {
    id: router

    property var surface: null

    enabled: surface !== null
    Gestures.transparent: true

    TapHandler {
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: (point, button) => {
            if (button === Qt.BackButton) router.surface.navigateBack()
            else router.surface.navigateForward()
        }
    }
    Shortcut {
        sequence: "Alt+Left"
        enabled: router.enabled && router.surface.canNavigateBack
        onActivated: router.surface.navigateBack()
    }
    Shortcut {
        sequence: "Alt+Right"
        enabled: router.enabled && router.surface.canNavigateForward
        onActivated: router.surface.navigateForward()
    }
}
