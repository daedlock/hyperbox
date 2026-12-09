// env: MALLOC_PERTURB_=165
import QtQuick
import Hyperbox.Ui
import "support"

// A PDF tile that goes at once must not crash the app. Qt PDF's PdfPageImage hands its document's
// file and QPdfDocument to the image reader thread; a tile that went right after it showed (a
// list that changes rows) freed both, and as the last document also stopped PDFium, while the
// reader thread still read them (a crash at the first PDF opened, on macOS). Each round makes a
// tile, with no other PDF document open, gives every other one its thumbnail in the same step,
// and destroys it 0 to 3 ms later; MALLOC_PERTURB_ fills freed memory, so a read after the free
// crashes. The race does not hit every run: the last check fails on any tile that still renders
// the page itself.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 400

    readonly property url page: Qt.resolvedUrl("fixtures/page.pdf")
    readonly property url damaged: Qt.resolvedUrl("fixtures/damaged.pdf")
    readonly property url png: Qt.resolvedUrl("fixtures/wide-image.png")

    Component {
        id: tileComponent
        AttachmentTile { name: "invoice.pdf"; size: "5 KB"; kind: "pdf" }
    }

    Timer {
        id: churn
        readonly property int rounds: 200
        property int round: 0
        property var made: null
        readonly property bool done: round >= rounds && made === null
        interval: 0
        onTriggered: {
            if (made) made.destroy()
            made = null
            if (round >= rounds) return
            // Each file URL has its own query: a new reader job each round, not the cached image.
            const file = round % 5 === 4 ? test.damaged : test.page
            made = tileComponent.createObject(test, { source: file + "?" + round })
            // As a message card binds a file that is here: the file first, then its thumbnail.
            if (round % 2 === 0) made.thumbnailSource = test.png
            round += 1
            interval = round % 4
            start()
        }
    }

    AttachmentTile { id: cached; name: "invoice.pdf"; size: "5 KB"; kind: "pdf"; source: test.page; thumbnailSource: test.png }
    property AttachmentTile bare: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }

    StepDriver {
        id: driver
        steps: [
            { what: "the cached thumbnail shows", until: () => cached.thumbnailShown, then: () => churn.start() },
            { what: "every round ended", timeout: 30000, until: () => churn.done },
            // The reader thread finishes the jobs it had started.
            { what: "the jobs after the last round", until: () => driver.waited >= 1000,
              then: () => test.bare = tileComponent.createObject(test, { source: test.page, y: 200 }) },
            { what: "a PDF with no cached thumbnail keeps its icon", until: () => driver.waited >= 500,
              then: () => test.check(!test.bare.thumbnailShown, "a PDF tile renders no page itself") },
        ]
    }
}
