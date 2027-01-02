import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The reader keeps the message that the person reads in place while
// the message above it gets longer (a picture that comes late), at the end of the page too: the page
// has its new height only after the message moved.
Item {
    id: test
    width: 700
    height: 500
    readonly property bool busy: driver.busy
    readonly property Flickable scroll: pane.flickable
    property real place: 0
    property real pageHeight: 0
    function check(ok, what) { if (!ok) driver.fail(what) }
    function placeOf(item) { return item.mapToItem(scroll, 0, 0).y }

    ReaderPane {
        id: pane
        anchors.fill: parent
        Rectangle { id: above; Layout.fillWidth: true; implicitHeight: 900; color: "transparent" }
        Rectangle { id: read; Layout.fillWidth: true; implicitHeight: 300; color: "transparent" }
    }
    StepDriver {
        id: driver
        steps: [
            { what: "a page that can scroll", until: () => scroll.contentHeight > 1200, then: () => {
                scroll.contentY = scroll.contentHeight - scroll.height
                pane.hold(read)
                test.place = test.placeOf(read)
                test.pageHeight = scroll.contentHeight
                test.check(scroll.atYEnd, "the page is at its end")
                above.implicitHeight += 130
            } },
            { what: "the message above is longer", until: () => scroll.contentHeight === test.pageHeight + 130,
              then: () => test.check(Math.abs(test.placeOf(read) - test.place) <= 1,
                                     `the message stays in place at the end: ${test.place}, now ${test.placeOf(read)}`) },
        ]
    }
}
