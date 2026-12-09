import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// What the pages give back when the app is hidden for a while or the system is short of memory
// (`MailDocument.releaseAll`): a page on show drops its decoded images once their textures exist
// and keeps its document and its drawing, so nothing changes on screen; a page on the shelf says
// `released`, so its owner can let it go.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    readonly property string image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    function body(text) {
        return "<!doctype html><body style='margin:0;font:16px/22px sans-serif'><p><a href='https://example.com/'>" + text + "</a></p>"
            + "<img src='" + image + "' width='100' height='50' style='display:block'></body>"
    }
    MailDocument { id: shown; width: 600; defaultFont: Theme.text.body.font }
    MailDocument { id: shelved; width: 600; defaultFont: Theme.text.body.font }
    property int shownReleased: 0
    property int shelvedReleased: 0
    Connections { target: shown; function onReleased() { test.shownReleased++ } }
    Connections { target: shelved; function onReleased() { test.shelvedReleased++ } }
    function images(p) { return p.ops().filter(o => o.op === "image").length }
    function built(p) { return p.measured && p.syncs > 0 }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }

    Component.onCompleted: {
        shown.listenForImages(true)
        shown.html = body("On show")
        shelved.html = body("On the shelf")
    }
    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "both pages draw", until: () => test.built(shown) && test.built(shelved), then: () => {
                shelved.listenForImages(false)
                check(shown.decodedImages() === 1, "the page on show holds its decoded image, got " + shown.decodedImages())
                shown.releaseMemory()
                check(shown.decodedImages() === 0, "the page on show drops its decoded image, got " + shown.decodedImages())
                check(shown.hasDocument(), "the page on show keeps its document")
                check(test.images(shown) === 1, "the page on show still draws its image: " + test.images(shown))
                check(test.shelvedReleased === 1, "the page on the shelf says released, got " + test.shelvedReleased)
                check(test.shownReleased === 0, "the page on show does not, got " + test.shownReleased)
                const a = shown.ops().find(o => o.op === "text")
                check(shown.linkAt(a.x + 2, a.y + a.height / 2).toString() === "https://example.com/", "its link works")
            } },
        ]
    }
}
