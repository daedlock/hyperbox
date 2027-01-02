import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A person writes a reply beside the list and makes the window
// narrow, with an earlier choice for the page of the list: the reply stays on show and the next
// letter goes into it. With the focus in the list the list stays. The real window in the demo.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property int timeout: 60000
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property Item focused: app.main?.activeFocusItem ?? null
    property var mail: null
    readonly property var editor: mail?.compose.replyEditor?.editor ?? null
    property int rows: -1
    property real thread: -1
    TestEvent { id: events }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function words() { return editor.getText(0, editor.length).trim() }

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 15000
        steps: [
            { what: "the list shows", until: () => !!app.main && (app.shell()?.listPane.listView.count ?? 0) > 6,
              then: () => {
                  mail = app.shell()
                  mail.fullView = false
                  app.main.width = 1440
                  mail.listPane.listView.forceActiveFocus()
                  mail.listPane.listView.currentIndex = 2
              } },
            { what: "a thread beside the list", until: () => !mail.paged && mail.threadShown === mail.currentThread && mail.currentThread >= 0, then: () => app.main.width = 800 },
            { what: "the narrow window", until: () => mail.compact && driver.waited > 200, then: () => mail.showPage(1) },
            { what: "the person chooses the list there", until: () => mail.page === 1 && mail.listPane.listView.activeFocus, then: () => app.main.width = 1440 },
            { what: "wide again", until: () => !mail.paged && driver.waited > 200, then: () => app.main.width = 800 },
            { what: "narrow with the focus in the list", until: () => mail.compact && driver.waited > 200,
              then: () => { app.check(mail.page === 1, "the list stays: page " + mail.page); app.main.width = 1440 } },
            { what: "wide, for a reply", until: () => !mail.paged && mail.mailKeys && driver.waited > 200,
              then: () => { rows = mail.threads.threadCount; thread = mail.currentThread; test.type("r") } },
            { what: "the reply", until: () => mail.compose.replying && editor?.activeFocus === true,
              then: () => {
                  test.type("half")
                  app.main.width = 800
              } },
            { what: "narrow with the reply", until: () => mail.compact && driver.waited > 300,
              then: () => {
                  app.check(mail.page === 2, "the thread shows: page " + mail.page)
                  test.type("e")
                  app.check(words() === "halfe", "the letter is in the reply: " + words() + ", the focus is on " + focused)
                  app.main.width = 1440
              } },
            { what: "wide with the reply", until: () => !mail.paged && driver.waited > 300,
              then: () => {
                  test.type("s")
                  app.check(words() === "halfes", "the letter is in the reply again: " + words() + ", the focus is on " + focused)
                  app.check(mail.threads.threadCount === rows && mail.currentThread === thread, "no thread is done")
              } }
        ]
    }
}
