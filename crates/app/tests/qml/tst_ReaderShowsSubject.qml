import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A thread whose newest message starts in the top half of the pane opens at the page's top: the
// subject, the account and the folders show above the message, also when the message is many
// screens tall (a designed HTML mail). In a wide reader the toolbar lines up with the thread
// column: the first button's icon with the subject, More with the column's end. Once the subject
// line scrolls under the toolbar, the toolbar shows the subject.
Item {
    id: test
    width: 1400
    height: 700
    readonly property bool busy: stepDriver.busy
    readonly property string page: "<!doctype html><style>html{width:100vw!important;height:max-content!important}</style>"
        + "<body style='margin:0'><table width='100%'><tr><td align='center'><table width='600' style='max-width:600px'>"
        + Array(40).fill("<tr><td style='padding:12px;font:14px sans-serif'>14 issues closed, 3 opened this week.</td></tr>").join("")
        + "</table></td></tr></table></body>"

    ThreadReader {
        id: driver
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) { return test.page }
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        anchor: stack.newestCard
        subjectItem: header.title
        toolbar.subject: header.subject
        ThreadHeader {
            id: header
            Layout.fillWidth: true
            subject: "Your weekly digest"
            account: "Work"
            address: "you@example.com"
            folders: ["Inbox"]
        }
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: driver
            flickable: pane.flickable
        }
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    Component.onCompleted: {
        stack.openMessages = { 1: true }
        stack.messages = [{ id: 1, date: 0, size: 4096, from: "Linear", to_line: "you@example.com",
                            images_from: "", remote_content: false, snippet: "14 issues closed", loading: false, html: true, plain: false,
                            body: [], attachments: [], sender: { name: "Linear", email: "digest@example.com" } }]
        pane.follow()
    }
    StepDriver {
        id: stepDriver
        interval: 500
        timeout: 10000
        steps: [
            { what: "the page measures", until: () => !!test.find(stack.newestCard, i => i.pageHeight !== undefined && i.ready !== undefined)?.ready,
              then: () => {
                  const f = pane.flickable
                  test.check(f.contentHeight > 2 * pane.height, "the message is taller than the pane, " + f.contentHeight)
                  test.check(f.contentY === f.originY, "the page opens at its top, contentY " + f.contentY)
                  test.check(header.mapToItem(f, 0, 0).y >= 0, "the subject shows")
                  test.check(pane.following, "it still follows")
                  const subject = test.find(header, i => i.text === "Your weekly digest")
                  const archive = test.find(pane.toolbar, i => i.text === qsTr("Archive"))
                  const more = pane.toolbar.moreButton
                  const icon = archive.icon ? test.find(archive, i => i.name === "archive") : null
                  const iconX = icon ? icon.mapToItem(test, 0, 0).x : archive.mapToItem(test, 0, 0).x + archive.leftPadding
                  test.check(Math.abs(iconX - subject.mapToItem(test, 0, 0).x) <= 1,
                             `Archive's icon lines up with the subject: ${iconX} against ${subject.mapToItem(test, 0, 0).x}`)
                  const columnEnd = header.mapToItem(test, header.width, 0).x
                  const moreEnd = more.mapToItem(test, more.width, 0).x
                  test.check(moreEnd > columnEnd && moreEnd - columnEnd <= 24,
                             `More ends at the column's end: ${moreEnd} against ${columnEnd}`)
                  test.check(!pane.toolbar.subjectShown, "the toolbar shows no subject while the header shows")
                  f.contentY = f.originY + header.title.height + 20
              } },
            { what: "the subject line scrolled under the toolbar", then: () => {
                  test.check(pane.toolbar.subjectShown, "the toolbar shows the subject")
                  pane.flickable.contentY = pane.flickable.originY
              } },
            { what: "back at the top", then: () => test.check(!pane.toolbar.subjectShown, "the subject goes from the toolbar when the header is back") },
        ]
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        if (item.contentItem && item.contentItem !== item) return find(item.contentItem, match)
        return null
    }
    Timer {
        running: test.busy
        interval: 9000
        onTriggered: stepDriver.fail("the page never measured")
    }
}
