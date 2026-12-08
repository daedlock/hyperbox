import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The first run's "Add your first account" page shows the usage
// data line at the bottom, and its link opens the privacy page; "Add another account" (not the
// first run) does not show it.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string opened: ""

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function findBy(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    TestEvent { id: events }

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: true
        openUrl: url => test.opened = url
    }
    property var notice: null
    property var link: null

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "Welcome shows", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  test.notice = test.findBy(flow, c => c.objectName === "usageNotice")
                  test.link = test.findBy(flow, c => c.objectName === "usageNoticeLink")
                  check(test.notice && test.link, "the notice and its link")
                  check(test.notice.visible, "the first run shows the notice")
                  const words = test.findBy(test.notice, c => c.text !== undefined && c.text.startsWith("Hyperbox sends"))
                  check(words && words.text === "Hyperbox sends anonymous usage data, never your mail. You can turn it off in Settings.",
                        "the notice's words")
                  check(test.link.text === "What Hyperbox sends", "the link's words, got " + test.link.text)
                  const top = test.notice.mapToItem(flow, 0, 0).y
                  check(top + test.notice.height <= flow.height && top + test.notice.height >= flow.height - 40, "the notice is held at the bottom")
                  events.mouseClick(test.link, test.link.width / 2, test.link.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the link opens the privacy page", until: () => test.opened !== "",
              then: () => {
                  check(test.opened === "https://hyperbox.email/privacy", "the privacy page, got " + test.opened)
                  flow.firstRun = false
              } },
            { what: "not the first run: no notice", until: () => !test.notice.visible }
        ]
    }
}
