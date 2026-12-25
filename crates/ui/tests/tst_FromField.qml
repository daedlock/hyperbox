import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The From line (Hyperbox UI, ComposeSheet): the real addresses
// and the aliases in one list, "Make an alias" that keeps the list open until the alias is there,
// what it says when the service refuses, "Hide my address" before the first alias, and the line for
// a setup that stopped.
Item {
    id: test
    width: 700
    height: 700
    readonly property bool busy: driver.busy
    property var asked: []
    property var chosen: []

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    // The option of `value`, or null while the list is closed.
    function row(value) {
        const item = field.select.list?.contentItem.itemAtIndex(field.select.options.findIndex(o => o.value === value))
        return item?.actionClicked !== undefined ? item : null
    }
    function offer(change) { field.offer = Object.assign({}, field.offer, change) }
    TestEvent { id: events }

    readonly property var real: ({ name: "Sam Rivera", address: "sam@example.com", tone: 1, hosted: null })
    function hosted(address, change) {
        return { name: "", address, tone: 1, hosted: Object.assign({ id: 1, note: "City Flats", enabled: true, used: false, pending: false }, change) }
    }

    FromField {
        id: field
        x: 20
        y: 40
        width: 600
        senders: [test.real]
        address: "sam@example.com"
        offer: ({ ready: false, step: "none", next: null, person: "City Flats", real: "sam@example.com", reply: false,
                  known: false, busy: false, error: "", setupOpen: false })
        onChosen: address => test.chosen.push(address)
        onAliasAsked: (what, value) => test.asked.push(what + ":" + value)
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "open", until: () => true, then: () => click(field.select.trigger) },
            { what: "before the first alias, the list offers to hide the address", until: () => field.select.list?.opened && row("hide"),
              then: () => {
                  check(row("hide").detail === "Write to City Flats without showing sam@example.com.", "it says why: " + row("hide").detail)
                  check(test.asked.includes("open:"), "the owner hears that the list shows")
                  click(row("hide"))
              } },
            { what: "it asks for the setup and closes", until: () => test.asked.includes("setup:") && !field.select.list.visible,
              then: () => {
                  check(test.chosen.length === 0, "that is no address")
                  test.offer({ ready: true, next: { name: "sleepy.otter42", address: "sleepy.otter42@alias.example" } })
                  test.asked = []
                  click(field.select.trigger)
              } },
            { what: "then it offers an alias by name", until: () => field.select.list.opened && row("make"),
              then: () => {
                  check(row("make").text === "Make an alias for City Flats" && row("make").detail === "sleepy.otter42@alias.example",
                        "what it makes: " + row("make").text + " / " + row("make").detail)
                  key(Qt.Key_End); key(Qt.Key_Return)
              } },
            { what: "one key makes it", until: () => test.asked.includes("make:sleepy.otter42"),
              then: () => {
                  check(field.select.list.visible, "the list stays until the alias is there")
                  test.offer({ busy: true })
              } },
            { what: "a second press while it works does nothing", until: () => row("make")?.busy,
              then: () => {
                  test.asked = []
                  key(Qt.Key_Return)
                  check(!test.asked.some(a => a.startsWith("make")), "no second alias")
                  test.offer({ busy: false, error: "server" })
              } },
            { what: "a failure says what to do", until: () => row("make")?.detail === "Hyperbox could not make it. Click to try again.",
              then: () => {
                  test.offer({ error: "" })
              } },
            { what: "the alias is there", until: () => row("make") && !row("make").failed,
              then: () => {
                  check(!row("make").actionButton, "its name is not a question here")
                  field.senders = [test.real, test.hosted("brave.lynx17@alias.example", {}), test.hosted("old.fox11@alias.example", { id: 2, note: "Old shop", enabled: false })]
                  field.address = "brave.lynx17@alias.example"
              } },
            { what: "a new choice closes the list", until: () => !field.select.list.visible,
              then: () => {
                  test.offer({ known: true })
                  click(field.select.trigger)
              } },
            { what: "both groups show", until: () => field.select.list.opened && row("brave.lynx17@alias.example"),
              then: () => {
                  check(field.select.options.filter(o => o.heading).length === 2, "real addresses and aliases")
                  check(!row("old.fox11@alias.example") && !row("make"), "no switched off alias, and no second offer for this person")
                  check(!row("brave.lynx17@alias.example").actionButton, "the chosen alias has only its check")
                  key(Qt.Key_Home); key(Qt.Key_Return)
              } },
            { what: "a real address is one choice", until: () => test.chosen.includes("sam@example.com"),
              then: () => {
                  field.senders = [test.real, test.hosted("brave.lynx17@alias.example", { pending: true })]
                  test.offer({ step: "check" })
                  check(!field.notice.visible, "while it is made, no notice")
                  test.offer({ step: "lost" })
              } },
            { what: "a stopped setup says so", until: () => field.notice.visible,
              then: () => {
                  test.offer({ setupOpen: true })
                  check(!field.notice.visible, "not behind the setup")
                  test.offer({ setupOpen: false })
                  test.asked = []
                  field.notice.actionClicked()
                  field.notice.secondaryActionClicked()
                  check(test.asked.join() === "retry:,real:", "both ways out: " + test.asked)
              } },
        ]
    }
}
