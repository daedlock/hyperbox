import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// The thread header's subject can be selected with the mouse and copied with Ctrl+C, stays read
// only, forwards reading keys to the reader, clears its selection on subject change, and keeps
// wrapping cleanly inside the header.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 520
    height: 300
    property int readingKeys: 0

    TestEvent { id: input }
    TextEdit {
        id: clipboard
        visible: false
        function seed(value) { text = value; selectAll(); copy() }
        function read() { clear(); paste(); return text }
    }

    ThreadHeader {
        id: header
        width: 440
        subject: "Flight change for Friday"
        account: "Work"
        address: "you@example.com"
        folders: ["Inbox"]
        starred: true
        onReadingKey: event => {
            if (event.key === Qt.Key_Space) {
                test.readingKeys++
                event.accepted = true
            }
        }
    }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }

    StepDriver {
        id: driver
        steps: [
            { what: "drag selects and Ctrl+C copies the subject", then: () => {
                  const title = header.title
                  const star = test.find(header, i => i.objectName === "headerStar")
                  test.check(!!star && star.visible, "the header star shows")
                  test.check(star.mapToItem(header, 0, 0).x < title.width + 24,
                             "the star stays beside a short subject")
                  clipboard.seed("sentinel")
                  const y = Math.floor(title.height / 2)
                  input.mousePress(title, 2, y, Qt.LeftButton, Qt.NoModifier, -1)
                  input.mouseMove(title, Math.floor(title.width * 0.7), y, -1, Qt.LeftButton, Qt.NoModifier)
                  input.mouseRelease(title, Math.floor(title.width * 0.7), y, Qt.LeftButton, Qt.NoModifier, -1)
                  test.check(title.activeFocus, "dragging gives the subject focus")
                  test.check(title.selectedText.length > 0, "dragging selects part of the subject")
                  const dragged = title.selectedText
                  input.keyClick(Qt.Key_C, Qt.ControlModifier, -1)
                  test.check(clipboard.read() === dragged,
                             "Ctrl+C copies the selection: got " + JSON.stringify(clipboard.read()) + ", expected " + JSON.stringify(dragged))

                  // Select all and copy the full subject.
                  input.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  test.check(title.selectedText === header.subject,
                             "Ctrl+A selects the whole subject: " + JSON.stringify(title.selectedText))
                  input.keyClick(Qt.Key_C, Qt.ControlModifier, -1)
                  test.check(clipboard.read() === header.subject,
                             "Ctrl+C copies the whole subject: " + JSON.stringify(clipboard.read()))

                  // Read only: typing never changes the subject.
                  input.keyClick(Qt.Key_X, Qt.NoModifier, -1)
                  test.check(title.text === header.subject, "typing leaves the subject unchanged")

                  // Reading keys still bubble to the reader while the subject has focus.
                  input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
                  test.check(test.readingKeys === 1, "Space reached readingKey: " + test.readingKeys)

                  // Switching threads clears the selection and wraps long subjects inside the column.
                  header.subject = "Quarterly review of regional logistics, staffing plans, and budget adjustments for Q4"
              } },
            { what: "long subject wraps and clears selection", then: () => {
                  const title = header.title
                  test.check(title.selectedText === "", "changing subject clears selection")
                  const right = title.mapToItem(header, title.width, 0).x
                  test.check(right <= header.width + 0.5, "wrapped subject stays inside header: " + right + " > " + header.width)
                  test.check(title.lineCount >= 2, "long subject wraps onto multiple lines: " + title.lineCount)
              } },
        ]
    }
}
