import QtQuick
import Hyperbox.Ui
import "support"

// A file tile is 168 px, and a long name takes the room it needs, up to 320 px, before it is cut:
// a file alone in a wide card shows its whole name.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 400

    Row {
        spacing: 8
        AttachmentTile { id: short; name: "rent.rs"; size: "658 B"; kind: "code" }
        AttachmentTile { id: long; name: "itinerary-updated.pdf"; size: "84 KB"; kind: "pdf" }
        AttachmentTile { id: longest; name: "a-very-long-file-name-for-the-signed-contract-version-three-final.pdf"; size: "2.1 MB"; kind: "pdf" }
    }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function nameLabel(tile) {
        const find = item => {
            for (const c of item.children) {
                if (c.text === tile.name) return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(tile)
    }
    StepDriver {
        id: driver
        steps: [
            { what: "laid out", then: () => {
                  test.check(short.width === 168, "a short name keeps 168 px, got " + short.width)
                  test.check(long.width > 168 && long.width <= 320, "a long name grows, got " + long.width)
                  test.check(!test.nameLabel(long).truncated, "and shows whole")
                  test.check(longest.width === 320, "the longest stops at 320 px, got " + longest.width)
                  test.check(test.nameLabel(longest).truncated, "and is cut in the middle")
              } },
        ]
    }
}
