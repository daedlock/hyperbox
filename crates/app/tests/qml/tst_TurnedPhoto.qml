// env: QML_XHR_ALLOW_FILE_READ=1
import QtQuick
import QtTest
import Hyperbox.Ui
import Hyperbox.Render
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs: a phone that was held upright saves its JPEG on its side, with a
// note that says how to turn it. The photo stands upright in the previewer, on its tile and in the
// text of a mail, at its own size and smaller.
Item {
    id: test
    width: 900
    height: 500
    readonly property bool busy: driver.busy
    // 240 × 160 in the file, with "turn it a quarter to the right": blue and red are at the top then.
    readonly property url photo: Qt.resolvedUrl("../fixtures/pictures/turned.jpg")

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    // The colors at the four corners of a box in the window.
    function corners(image, x, y, width, height) {
        const at = (x, y) => {
            const [r, g, b] = [image.red(x, y), image.green(x, y), image.blue(x, y)]
            return b > 150 ? "blue" : r > 150 && g > 150 ? "yellow" : r > 150 ? "red" : g > 120 ? "green" : `${r},${g},${b}`
        }
        const [left, right, top, bottom] = [x + 12, x + width - 12, y + 12, y + height - 12].map(Math.round)
        return [at(left, top), at(right, top), at(left, bottom), at(right, bottom)].join()
    }
    function images() { return page.ops().filter(o => o.op === "image") }

    PreviewImage { id: preview; width: 300; height: 400; source: test.photo }
    AttachmentTile { id: tile; x: 320; name: "IMG_0413.JPG"; kind: "image"; source: test.photo }
    MailDocument {
        id: page
        x: 600
        width: 300
        height: pageHeight
        images: true
        Component.onCompleted: listenForImages(true)
        html: !test.bytes ? "" : "<html><body style='margin:0;background:#fff'><img src='https://example.com/photo.jpg' style='display:block'>"
            + "<img src='https://example.com/photo.jpg' width='120' style='display:block'></body></html>"
    }
    Connections {
        target: page
        function onImageRequested(url) { page.supplyImage(url, test.bytes) }
    }
    TestResult { id: result }
    property bool measured: false

    // The photo as the reader fetches it.
    property var bytes: null
    Component.onCompleted: {
        const request = new XMLHttpRequest
        request.responseType = "arraybuffer"
        request.onreadystatechange = () => {
            if (request.readyState === XMLHttpRequest.DONE) test.bytes = request.response
        }
        request.open("GET", test.photo)
        request.send()
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the photo shows in the three places",
              until: () => preview.status === Image.Ready && tile.thumbnailShown && test.images().length === 2 && page.decodedImages() > 0,
              then: () => {
                  check(preview.pixels.width === 160 && preview.pixels.height === 240, "upright in the previewer: " + preview.pixels)
                  const sizes = test.images().map(o => o.width + " x " + o.height).join()
                  check(sizes === "160 x 240,120 x 180", "upright in the text: " + sizes)
                  test.measured = true
              } },
            { what: "and is painted", until: () => frames.count > 5, then: () => {
                  const shown = result.grabImage(test)
                  const turned = "blue,red,yellow,green"
                  const inPreview = corners(shown, (preview.width - 160) / 2, (preview.height - 240) / 2, 160, 240)
                  check(inPreview === turned, "the corners in the previewer: " + inPreview)
                  for (const o of test.images()) {
                      const inMail = corners(shown, page.x + o.x, page.y + o.y, o.width, o.height)
                      check(inMail === turned, "the corners in the text at " + o.width + " px: " + inMail)
                  }
              } },
        ]
    }
    FrameAnimation { id: frames; property int count: 0; running: test.measured; onTriggered: count++ }
}
