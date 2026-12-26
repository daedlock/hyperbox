// env: MALLOC_PERTURB_=165
// env: MallocScribble=1
import QtQuick
import Hyperbox.Ui
import "support"

// A PDF that closes in the previewer while its page renders must not crash the app. Qt PDF's
// PdfPageImage hands the previewer's file and QPdfDocument to the image reader thread, which went
// on reading both after the previewer had let go of them (Esc as soon as the PDF showed). Each
// round makes a previewer at a new size, so its page is a new job, and destroys it 0 to 3 ms after
// its PDF is ready; the environment fills freed memory, so a read after the free crashes. Every
// second PDF needs its password. The race does not hit every run: the check after the rounds fails
// on any PDF that holds a PdfPageImage.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 700

    readonly property url file: Qt.resolvedUrl("fixtures/page.pdf")
    // The same page, with the password "secret".
    readonly property url lockedFile: Qt.resolvedUrl("fixtures/locked-page.pdf")

    Component {
        id: previewer
        PreviewPdf { height: 600; source: test.file }
    }

    Timer {
        id: churn
        readonly property int rounds: 400
        property int round: 0
        property var made: null
        readonly property bool done: round >= rounds && made === null
        interval: 0
        onTriggered: {
            if (made && !made.ready) return start()
            if (made) made.destroy()
            made = null
            if (round >= rounds) return
            made = previewer.createObject(test, round % 2 ? { width: 400 + round, source: test.lockedFile, password: "secret" } : { width: 400 + round })
            round += 1
            interval = Math.floor(round / 2) % 4
            start()
        }
    }

    property PreviewPdf shown: null
    property PreviewPdf locked: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function page(item, type) {
        if (String(item).startsWith(type) && item.currentFrame === 0 && item.status === Image.Ready && item.paintedWidth > 100) return item
        for (const child of item.children) {
            const found = page(child, type)
            if (found) return found
        }
        return null
    }
    function holds(item, type) {
        return String(item).startsWith(type) || Array.from(item.children).some(child => holds(child, type))
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the first round", then: () => churn.start() },
            { what: "every round ended", timeout: 30000, until: () => churn.done },
            // The reader thread finishes the jobs it had started.
            { what: "the jobs after the last round", until: () => driver.waited >= 1000,
              then: () => {
                  test.shown = previewer.createObject(test, { width: 400 })
                  test.locked = previewer.createObject(test, { width: 400, x: 450, source: test.lockedFile, password: "secret" })
              } },
            { what: "both PDFs are ready", until: () => test.shown.ready && test.locked.ready },
            { what: "their pages have an image", until: () => [test.shown, test.locked].every(view => ["QQuickImage", "QQuickPdfPageImage"].some(type => test.page(view, type))),
              then: () => {
                  test.check(!test.holds(test.shown, "QQuickPdfPageImage"), "a PDF without a password holds no PdfPageImage")
                  test.check(!test.holds(test.locked, "QQuickPdfPageImage"), "a PDF with a password holds no PdfPageImage")
                  const image = test.page(test.locked, "QQuickImage")
                  test.check(!image || !String(image.source).includes("secret"), "the password is not in the address of the page")
              } },
        ]
    }
}
