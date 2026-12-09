import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// The memory of the pages together. A page that does not show (a closed card that keeps its page)
// keeps its drawing and its textures, not its parsed document and its decoded images; shown again,
// it draws at once, and the worker parses its document again with no new layout. The decoded
// images of all pages stay in a byte budget (32 MiB): above it, the least recently shown page
// drops its images first, once their textures exist.
Item {
    id: test
    width: 600
    height: 800
    readonly property bool busy: driver.busy
    readonly property string small: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAoAAAAFCAIAAADzBuo/AAAAEklEQVR4nGP4z8CAB+GTo7U0AEcnMc9o0FB3AAAAAElFTkSuQmCC"
    // 4000 × 800 px: 12.8 MB decoded. Three of them are over the budget, two are not.
    readonly property string big: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAD6AAAAMgAQAAAAAfFKADAAAEwUlEQVR42u3RAQ0AAAzCMPybBhtP3klYU70rFkAXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdEGHLuiCLuiCLuiCLuiCLuiCLuiCLuiCLuiCDl3QBV3QBV3QBV3QBV3QBV3QBV3QBV3QBR26oAu6oAu6oAu6oAu6oAu6oAu6oAu6oAs6dEEXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdOgWQBd0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QYcu6IIu6IIu6IIu6IIu6IIu6IIu6IIu6IIOXdAFXdAFXdAFXdAFXdAFXdAFXdAFXdAFHbqgC7qgC7qgC7qgC7qgC7qgC7qgC7qgCzp0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QRd06BZAF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3RBhy7ogi7ogi7ogi7ogi7ogi7ogi7ogi7ogg5d0AVd0AVd0AVd0AVd0AVd0AVd0AVd0AUduqALuqALuqALuqALuqALuqALuqALuqALOnRBF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3ToFkAXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdEGHLuiCLuiCLuiCLuiCLuiCLuiCLuiCLuiCDl3QBV3QBV3QBV3QBV3QBV3QBV3QBV3QBR26oAu6oAu6oAu6oAu6oAu6oAu6oAu6oAs6dEEXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdOgWQBd0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QYcu6IIu6IIu6IIu6IIu6IIu6IIu6IIu6IIOXdAFXdAFXdAFXdAFXdAFXdAFXdAFXdAFHbqgC7qgC7qgC7qgC7qgC7qgC7qgC7qgCzp0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QRd06BZAF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3RBhy7ogi7ogi7ogi7ogi7ogi7ogi7ogi7ogg5d0AVd0AVd0AVd0AVd0AVd0AVd0AVd0AUduqALuqALuqALuqALuqALuqALuqALuqALOnRBF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3ToFkAXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdEGHLuiCLuiCLuiCLuiCLuiCLuiCLuiCLuiCDl3QBV3QBV3QBV3QBV3QBV3QBV3QBV3QBR26oAu6oAu6oAu6oAu6oAu6oAu6oAu6oAs6dEEXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdOgWQBd0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QYcu6IIu6IIu6IIu6IIu6IIu6IIu6IIu6IIOXdAFXdAFXdAFXdAFXdAFXdAFXdAFXdAFHbqgC7qgC7qgC7qgC7qgC7qgC7qgC7qgCzp0QRd0QRd0QRd0QRd0QRd0QRd0QRd0QRd06BZAF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3RBhy7ogi7ogi7ogi7ogi7ogi7ogi7ogi7ogg5d0AVd0AVd0AVd0AVd0AVd0AVd0AVd0AUduqALuqALuqALuqALuqALuqALuqALuqALOnRBF3RBF3RBF3RBF3RBF3RBF3RBF3RBF3ToFkAXdEEXdEEXdEEXdEEXdEEXdEEXdEEXdEGHLuiCLuiCLuiCrksNmS7ArUlN7Q4AAAAASUVORK5CYII="
    function page(src, width, height) {
        return "<!doctype html><body style='margin:0;font:16px/22px sans-serif'><p><a href='https://example.com/'>A link</a></p>"
            + "<img src='" + src + "' width='" + width + "' height='" + height + "' style='display:block'></body>"
    }
    MailDocument { id: shown; width: 600; defaultFont: Theme.text.body.font }
    MailDocument { id: first; width: 4000; defaultFont: Theme.text.body.font }
    MailDocument { id: second; width: 4000; defaultFont: Theme.text.body.font }
    MailDocument { id: third; width: 4000; defaultFont: Theme.text.body.font }
    property int layouts: 0
    property int syncs: 0
    function images(p) { return p.ops().filter(o => o.op === "image").length }
    function built(p) { return p.measured && p.syncs > 0 }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "a page that shows", then: () => { shown.html = test.page(test.small, 100, 50) } },
            { what: "it keeps its document and its images", until: () => test.built(shown), then: () => {
                if (!shown.hasDocument()) driver.fail("a page that shows has its document")
                if (shown.decodedImages() !== 1) driver.fail("a page that shows has its image: " + shown.decodedImages())
                test.layouts = shown.layouts
                shown.visible = false
                if (shown.hasDocument()) driver.fail("a hidden page has no document")
                if (shown.decodedImages() !== 0) driver.fail("a hidden page has no decoded image: " + shown.decodedImages())
                if (test.images(shown) !== 1) driver.fail("a hidden page keeps its drawing: " + test.images(shown))
                shown.visible = true
            } },
            { what: "shown again, the page gets its document back with no new layout", until: () => shown.hasDocument(), then: () => {
                if (shown.layouts !== test.layouts) driver.fail("no new layout: " + (shown.layouts - test.layouts))
                if (test.images(shown) !== 1) driver.fail("the page draws its image: " + test.images(shown))
                const a = shown.ops().find(o => o.op === "text")
                if (shown.linkAt(a.x + 2, a.y + a.height / 2).toString() !== "https://example.com/")
                    driver.fail("the link works again: " + shown.linkAt(a.x + 2, a.y + a.height / 2))
                first.html = test.page(test.big, 4000, 800)
            } },
            { what: "a large image", until: () => test.built(first), then: () => {
                if (first.decodedImages() !== 1) driver.fail("one large image is in the budget: " + first.decodedImages())
                second.html = test.page(test.big, 4000, 800)
            } },
            { what: "two large images", until: () => test.built(second), then: () => {
                if (first.decodedImages() + second.decodedImages() !== 2) driver.fail("two large images are in the budget")
                test.syncs = third.syncs
                third.html = test.page(test.big, 4000, 800)
            } },
            { what: "three large images: the oldest page drops its image", until: () => test.built(third) && first.decodedImages() === 0, then: () => {
                if (second.decodedImages() !== 1 || third.decodedImages() !== 1)
                    driver.fail("the newer pages keep theirs: " + second.decodedImages() + ", " + third.decodedImages())
                if (test.images(first) !== 1) driver.fail("the oldest page still draws its image: " + test.images(first))
                if (!first.hasDocument()) driver.fail("a page that shows keeps its document")
            } },
        ]
    }
}
