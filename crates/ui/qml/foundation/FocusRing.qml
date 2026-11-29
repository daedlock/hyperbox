import QtQuick
import Hyperbox.Ui

// The keyboard focus ring (shadow-focus): a canvas-colored gap, then the accent ring.
// A control shows it on visualFocus: FocusRing { visible: control.visualFocus; radius: Theme.radiusMd }
Rings {
    rings: Theme.shadow.focus.rings
}
