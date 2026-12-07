import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Two readers of the same local fixture. An external flag change must not make the first
// reader blank on return; it must still replace the cached flag when SQLite answers.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real receipt: -1
    property real other: -1
    property real message: -1
    property string document
    property string page
    property bool starred: false
    property bool staleGrantReady: false
    readonly property string changedLook: "--hb-scheme:light"
    Connections {
        target: reader
        function onHtmlReady(id, images, look, themed, page) {
            if (images && look === test.changedLook) test.staleGrantReady = true
        }
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }
    ThreadReader { id: observer }

    function idFor(subject) {
        for (let i = 0; i < inbox.threadCount; ++i) {
            if (inbox.data(inbox.index(i, 0), 0x0102) === subject) return inbox.threadId(i)
        }
        return -1
    }
    function check(ok, message) {
        if (!ok) console.error("FAIL: " + message)
    }

    StepDriver {
        id: driver
        timeout: 3600
        steps: [
            { what: "the two threads are listed", until: () => {
                  test.receipt = idFor("Your receipt from Flyrail")
                  test.other = idFor("Flight change for Friday")
                  return test.receipt >= 0 && test.other >= 0
              },
              then: () => {
                  reader.prefetch(test.receipt)
                  reader.open(test.receipt)
                  observer.open(test.receipt)
              } },
            { what: "the receipt's HTML is hydrated", until: () => {
                  if (reader.shown !== test.receipt || observer.shown !== test.receipt) return false
                  const m = JSON.parse(reader.json).messages[0]
                  test.message = m.id
                  test.starred = m.starred
                  test.document = reader.html(test.message, false, "", true)
                  return test.document.length > 0
              },
              then: () => {
                  const m = JSON.parse(reader.json).messages[0]
                  check(m.html && !m.loading && test.document.length > 0, "the original HTML is hydrated")
                  check(reader.html(test.message, true, test.changedLook, false) === "", "cold rendering returns to the GUI immediately")
                  check(reader.html(test.message, false, test.changedLook, false) === "", "revoking the grant starts a distinct render")
              } },
            { what: "the page without the grant renders", until: () => (test.page = reader.html(test.message, false, test.changedLook, false)) !== "",
              then: () => {
                  check(!test.staleGrantReady && test.page.includes("img-src data:;"), "a stale image grant cannot publish a page")
                  check(reader.html(test.message, false, "", true) === test.document, "the original theme is still cached")
                  reader.open(test.other)
              } },
            { what: "the other thread shows", until: () => reader.shown === test.other,
              then: () => MailService.setStarred(test.receipt, !test.starred) },
            { what: "the observer sees the flag change", until: () => JSON.parse(observer.json).messages[0].starred !== test.starred,
              then: () => {
                  reader.open(test.receipt)
                  check(reader.shown === test.receipt, "a changed conversation shows its cached content synchronously")
                  check(reader.html(test.message, false, "", true) === test.document, "the cached HTML is ready on the same frame")
              } },
            { what: "the reader refreshes the flag", until: () => reader.shown === test.receipt && JSON.parse(reader.json).messages[0].starred !== test.starred,
              then: () => check(reader.html(test.message, false, "", true) === test.document, "the flag refresh preserves hydrated HTML") },
        ]
    }
}
