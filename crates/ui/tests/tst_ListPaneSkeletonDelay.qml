import QtQuick
import Hyperbox.Ui
import "support"

// The skeleton waits delay-skeleton, so a fast load never flashes; with skeletonDelay 0 (the
// store has no rows, so they come from the server) it shows at once, also when the delay drops
// to 0 while the pane already waits.
Item {
    id: test
    readonly property bool busy: driver.busy
    Row {
        ListPane { id: instant; width: 360; height: 300; loading: true; skeletonDelay: 0 }
        ListPane { id: delayed; width: 360; height: 300; loading: true }
        ListPane { id: dropped; width: 360; height: 300; loading: true }
    }
    function check(ok, description) {
        if (!ok) console.error("FAIL: " + description)
    }
    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "only the pane without a delay shows its skeleton at once",
              then: () => {
                  test.check(instant.showsSkeleton, "skeletonDelay 0 shows the skeleton at once")
                  test.check(!delayed.showsSkeleton, "the default delay hides the skeleton at first")
                  test.check(!dropped.showsSkeleton, "the default delay hides the skeleton at first")
                  dropped.skeletonDelay = 0
              } },
            { what: "a delay that drops to 0 shows the skeleton at once",
              then: () => test.check(dropped.showsSkeleton && !delayed.showsSkeleton, "the skeleton shows when the delay drops to 0") },
            { what: "the default delay ends", until: () => delayed.showsSkeleton },
        ]
    }
}
