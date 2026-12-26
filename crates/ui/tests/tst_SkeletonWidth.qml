import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui
import "support"

// A skeleton is as wide as its place, and each bar has its share of that, also in a layout. The share
// is the largest width of a bar, and a layout takes its own largest width from its children: a
// skeleton that began at 0 stayed there, and nobody saw it.
Item {
    id: test
    readonly property bool busy: driver.busy
    ColumnLayout {
        id: page
        width: 300
        Skeleton { id: inLayout; Layout.fillWidth: true; lines: [70, 100, 55]; delay: 0 }
        Label { text: "The text under it" }
    }
    Item {
        y: 200
        width: 400
        height: 100
        Skeleton {
            id: anchored
            anchors { left: parent.left; right: parent.right }
            lines: [70, 100, 55]
            delay: 0
        }
    }

    function bars(skeleton) { return [...skeleton.children].filter(c => c instanceof Rectangle).map(b => Math.round(b.width)).join() }
    function check(skeleton, width, shares, what) {
        if (skeleton.width !== width || bars(skeleton) !== shares) driver.fail(`${what}: ${skeleton.width} wide with bars ${bars(skeleton)}, not ${width} with ${shares}`)
    }
    StepDriver {
        id: driver
        steps: [
            { what: "both show", until: () => inLayout.shown && anchored.shown, then: () => {
                  check(inLayout, 300, "210,300,165", "in a layout")
                  check(anchored, 400, "280,400,220", "with anchors")
                  page.width = 200
              } },
            { what: "the layout gets narrower", then: () => {
                  check(inLayout, 200, "140,200,110", "narrower")
                  page.width = 360
              } },
            { what: "and wider", then: () => check(inLayout, 360, "252,360,198", "wider") },
        ]
    }
}
