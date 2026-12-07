import QtQuick
import Hyperbox.Ui
import "support"

// At reduced motion a decorative spinner draws nothing, even when its host binds `visible` to its
// own state: the signature editor's bars did, and "Loading…" printed into the 14 px slot over the
// bar's text. A spinner that stands alone still shows its label.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 300
    height: 100
    // As a host shows a spinner by state: its `visible` replaces the spinner's own.
    Spinner { id: decorative; decorative: true; visible: true }
    Spinner { id: alone; y: 40 }
    function labelOf(spinner) {
        for (const c of spinner.children)
            if (c.text !== undefined) return c
        return null
    }
    StepDriver {
        id: driver
        steps: [
            { what: "reduced motion", then: () => Theme.motionScale = 0 },
            { what: "the decorative spinner shows no label and takes no room",
              then: () => {
                  if (test.labelOf(decorative).visible) driver.fail("a decorative spinner shows its label")
                  if (decorative.implicitWidth !== 0) driver.fail("a decorative spinner takes " + decorative.implicitWidth + " px")
                  if (!test.labelOf(alone).visible || alone.implicitWidth === 0) driver.fail("a spinner alone lost its label")
                  Theme.motionScale = 1
              } },
        ]
    }
}
