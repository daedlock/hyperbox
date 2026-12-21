// env: HYPERBOX_CAPTURE_SCALE=1.25
import QtQuick

// tst_DiscCenter at a desktop scale of 1.25.
Loader {
    readonly property bool busy: status !== Loader.Ready || item.busy
    source: "tst_DiscCenter.qml"
}
