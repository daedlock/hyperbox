import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The From line (Hyperbox UI, ComposeSheet): the button that hides
// a real address, for the pointer and for the keyboard; the list with each account's aliases under
// it; which account gets the mail of an alias; and the line for a setup that stopped.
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
    // The row of `value`, or null while the list is closed.
    function row(value) {
        return field.select.list?.contentItem.itemAtIndex(field.select.options.findIndex(o => o.value === value)) ?? null
    }
    function offer(change) { field.offer = Object.assign({}, field.offer, change) }
    TestEvent { id: events }

    readonly property var sam: ({ account: 1, own: true, accountName: "Work", name: "Sam Rivera", address: "sam@example.com", tone: 1, hosted: null })
    readonly property var home: ({ account: 2, own: true, accountName: "Home", name: "Sam Rivera", address: "sam@example.org", tone: 2, hosted: null })
    function hosted(address, change, account) {
        return { account: account ?? 1, own: false, name: "", address, tone: account ?? 1,
                 hosted: Object.assign({ id: 1, note: "City Flats", enabled: true, used: false, pending: false }, change) }
    }

    FromField {
        id: field
        x: 20
        y: 40
        width: 640
        senders: [test.sam]
        address: "sam@example.com"
        offer: ({ step: "none", busy: false, setupOpen: false })
        onChosen: address => test.chosen.push(address)
        onAliasAsked: what => test.asked.push(what)
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "one account without aliases", until: () => field.hideButton.visible,
              then: () => {
                  check(field.select.fixed && !field.select.list?.visible, "there is nothing to choose")
                  check(field.hideButton.opacity === 0, "the button does not show at rest")
                  events.mouseMove(field, 200, field.height / 2, -1, Qt.NoButton, Qt.NoModifier)
              } },
            { what: "the pointer on the line shows the button", until: () => field.hideButton.opacity === 1,
              then: () => {
                  check(test.asked.join() === "near", "the owner can prepare: " + test.asked)
                  check(field.hideButton.icon.name === "alias" && field.hideButton.text === "Hide my address", "what it is")
                  click(field.hideButton)
                  check(test.asked.join() === "near,hide", "one click: " + test.asked)
                  test.offer({ busy: true })
                  click(field.hideButton)
                  check(test.asked.join() === "near,hide", "a second click while it works does nothing: " + test.asked)
                  test.offer({ busy: false })
                  events.mouseMove(test, 200, 600, -1, Qt.NoButton, Qt.NoModifier)
              } },
            { what: "it goes with the pointer", until: () => field.hideButton.opacity === 0,
              then: () => {
                  test.asked = []
                  field.open()
              } },
            { what: "the From key goes to the button", until: () => field.hideButton.activeFocus && field.hideButton.opacity === 1,
              then: () => {
                  key(Qt.Key_Space)
                  check(test.asked.join() === "near,hide", "the keyboard: " + test.asked)
                  field.offer = null
                  check(!field.hideButton.visible, "no button where aliases are not possible")
                  field.offer = { step: "", busy: false, setupOpen: false }
                  field.senders = [test.sam, test.home]
              } },
            { what: "two accounts without aliases", until: () => !field.select.fixed, then: () => field.open() },
            { what: "a plain list", until: () => field.select.list?.opened && row("sam@example.org"),
              then: () => {
                  check(field.select.options.length === 2 && !field.select.options.some(o => o.separator || o.nested), "no groups: " + JSON.stringify(field.select.options))
                  key(Qt.Key_Escape)
              } },
            { what: "it closes", until: () => !field.select.list.visible,
              then: () => {
                  field.senders = [test.sam, test.hosted("brave.lynx17@alias.example"), test.hosted("old.fox11@alias.example", { id: 2, note: "Old shop", enabled: false }),
                                   test.home, test.hosted("lucky.maple31@alias.example", { id: 3, note: "" }, 2)]
                  field.open()
              } },
            { what: "each account has its aliases under it", until: () => field.select.list.opened && row("lucky.maple31@alias.example"),
              then: () => {
                  check(field.select.options.map(o => o.separator ? "-" : (o.nested ? ">" : "") + o.label).join()
                        === "Work,>City Flats,-,Home,>lucky.maple31@alias.example", "the rows: " + JSON.stringify(field.select.options))
                  check(row("brave.lynx17@alias.example").leftPadding > row("sam@example.com").leftPadding, "an alias is indented")
                  // The keys go over the line between the accounts.
                  key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Down); key(Qt.Key_Return)
              } },
            { what: "a choice is an address", until: () => !field.select.list.visible,
              then: () => {
                  check(test.chosen.join() === "sam@example.org", "chosen: " + test.chosen)
                  check(!field.arrives.visible, "a real address says nothing more")
                  field.address = "brave.lynx17@alias.example"
              } },
            { what: "an alias says where its mail arrives", until: () => field.arrives.visible,
              then: () => {
                  check(field.real.address === "sam@example.com", "its account: " + JSON.stringify(field.real))
                  check(!field.hideButton.visible, "nothing to hide")
                  field.width = 420
              } },
            { what: "not without room", until: () => !field.arrives.visible, then: () => { field.width = 640 } },
            { what: "again with room", until: () => field.arrives.visible,
              then: () => { field.senders = [test.sam, test.hosted("brave.lynx17@alias.example")] } },
            { what: "one account needs no word about it", until: () => !field.arrives.visible,
              then: () => {
                  field.senders = [test.sam, test.hosted("old.fox11@alias.example", { id: 2, note: "Old shop", enabled: false })]
                  field.address = "old.fox11@alias.example"
                  const off = field.select.options.find(o => o.value === "old.fox11@alias.example")
                  check(off?.icon === "alias-off" && off.disabled, "the chosen alias shows that it is off: " + JSON.stringify(off))
                  field.senders = [test.sam, test.hosted("brave.lynx17@alias.example", { pending: true })]
                  field.address = "brave.lynx17@alias.example"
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
                  check(test.asked.join() === "retry,real", "both ways out: " + test.asked)
              } }
        ]
    }
}
