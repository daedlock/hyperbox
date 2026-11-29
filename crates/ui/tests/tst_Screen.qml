import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. The screen kit: panes keep their width rules when the window
// resizes, and the reader pane takes the rest.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    // The window of the screen; the capture window around this test is tiny.
    Item {
        id: host
        width: 1280
        height: 800

        AppFrame {
            id: frame
            anchors.fill: parent

            Rail { id: rail }
            ListPane { id: list; title: "Unified Inbox" }
            ReaderPane {
                id: reader
                Rectangle { id: block; Layout.fillWidth: true; implicitHeight: 40 }
            }
        }
    }

    Timer {
        running: true
        interval: 50
        onTriggered: {
            check(rail.width === Theme.railWidth, "the rail is rail-width wide, got " + rail.width)
            check(list.width === Theme.listWidth, "the list is list-width wide, got " + list.width)
            check(reader.width === host.width - Theme.railWidth - Theme.listWidth, "the reader takes the rest, got " + reader.width)
            check(block.width === reader.width - 2 * reader.readerPad, "reader content has the reader padding, got " + block.width)
            check(rail.height === host.height && reader.height === host.height, "panes are full height")
            check(frame.minimumWidth === Theme.railWidth + Theme.listWidthMin + Theme.readerWidthMin, "the frame's minimum is the sum of pane minimums, got " + frame.minimumWidth)

            // 52 + 420 + 600 does not fit 1060 px: the list gives way, the reader keeps its minimum.
            host.width = 1060
            Qt.callLater(() => {
                check(reader.width === Theme.readerWidthMin, "the reader keeps reader-width-min, got " + reader.width)
                check(list.width === 1060 - Theme.railWidth - Theme.readerWidthMin, "the list gives way, got " + list.width)
                host.width = 1400
                Qt.callLater(() => {
                    check(list.width === Theme.listWidth, "the list is list-width again when there is room, got " + list.width)
                    check(reader.width === 1400 - Theme.railWidth - Theme.listWidth, "the reader takes the rest, got " + reader.width)
                })
            })
        }
    }
}
