import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Real header input in the reader, including a collapsed message with a different sender.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string requested: ""
    property real menuMessage: -1
    property bool keyboardMenu: false
    property bool routeMenus: false
    readonly property var selection: ({ids: []})
    readonly property int currentThread: 1
    readonly property bool draftsView: false
    function readerUsed() {}
    readonly property QtObject compose: QtObject {
        function open(kind, message) { test.requested = kind + " " + message }
    }
    readonly property var from: ({ name: "Lina Haddad", email: "lina@example.com" })
    readonly property var to: ["Liam", "Omar", "Yasmin", "Hana"].map(n => ({ name: n, email: n.toLowerCase() + "@example.com" }))

    function message(id, name) {
        return { id, can_reply_all: id === 12, from: name, sender: name === "Lina Haddad" ? from : { name, email: "omar@example.com" },
                 to, cc: [], to_line: "to you, Omar", date: 1794303660, folders: ["Inbox", "Travel"],
                 account_name: "Personal", message_id: "demo-" + id + "@example.com", body: [],
                 snippet: "About the flight", attachments: [], html: false, loading: false }
    }
    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const c of item.children) {
            const match = find(c, predicate)
            if (match) return match
        }
        return null
    }
    function button(item, text) { return find(item, c => c.clicked !== undefined && c.text === text) }
    function card(id) { return find(stack, c => c.messageId === id) }
    function details() { return find(stack, c => c.rows !== undefined && c.copiedRow !== undefined) }
    function pill(email) { return find(details(), c => c.person?.email === email) }
    function sender() { return find(test.Window.window.contentItem, c => c.firstAction !== undefined && c.copyAddress === undefined) }
    function click(item, which) {
        if (!item) return console.error("FAIL: missing control")
        events.mouseClick(item, item.width / 2, item.height / 2, which ?? Qt.LeftButton, Qt.NoModifier, -1)
    }
    function check(condition, text) { if (!condition) console.error("FAIL: " + text) }

    ReaderPane {
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            messages: [test.message(12, "Omar Farouk"), test.message(23, "Lina Haddad")]
            openMessages: ({ 23: true })
            onExpandClicked: id => openMessages = Object.assign({}, openMessages, { [id]: true })
            onMessageMenuRequested: (message, anchor, x, y, keyboard) => {
                test.menuMessage = message.id
                test.keyboardMenu = keyboard
                if (test.routeMenus) routed.showMessage(message, anchor, x, y, keyboard)
            }
            onSenderComposeRequested: address => test.requested = "new " + address
            onSenderSearchRequested: address => test.requested = "search " + address
            onComposeRequested: (kind, message) => test.requested = kind + " " + message
        }
    }
    ReaderActions { id: routed; anchors.fill: parent; shell: test; stack: stack }
    TextEdit { id: pasteTarget; visible: false; textFormat: TextEdit.PlainText }
    function pasted() {
        pasteTarget.clear()
        pasteTarget.paste()
        return pasteTarget.text
    }
    TestEvent { id: events }
    StepDriver {
        id: driver
        interval: 30
        timeout: 3500
        steps: [
            { what: "the collapsed message shows", until: () => !!card(12), then: () => {
                const stamp = find(card(12), c => c instanceof MailTimestamp)
                events.mouseMove(stamp, stamp.width / 2, stamp.height / 2, -1, Qt.NoButton, Qt.NoModifier)
            } },
            { what: "the exact time shows on hover", until: () => find(test.Window.window.contentItem, c => c.text === Format.exactTime(1794303660)),
              then: () => events.mouseMove(test, 0, 0, -1, Qt.NoButton, Qt.NoModifier) },
            { what: "the recipients button shows", until: () => button(card(23), "to you, Omar"), then: () => click(button(card(23), "to you, Omar")) },
            { what: "the details panel shows +1 more", until: () => details() && button(details(), "+1 more"), then: () => {
                check(details().rows.find(r => r.label === "From").value[0].email === from.email, "full sender address")
                click(button(details(), "+1 more"))
            } },
            { what: "every recipient shows", until: () => details().rows.find(r => r.label === "To").value.length === 4, then: () => {
                const copy = button(details(), "Copy to")
                copy.forceActiveFocus(Qt.TabFocusReason)
                click(copy)
                check(pasted() === to.map(a => a.email).join(", "), "Copy to copies every recipient")
                click(button(details(), "Copy message ID"))
                check(pasted() === "<demo-23@example.com>", "copies RFC message ID")
                events.keyClick(Qt.Key_I, Qt.NoModifier, -1)
            } },
            { what: "I closes the details", until: () => !details(), then: () => click(button(card(23), "to you, Omar")) },
            { what: "the details open again", until: () => details() && pill("liam@example.com"), then: () => click(pill("liam@example.com")) },
            { what: "a click on an address opens its person card", until: () => sender(), then: () => {
                check(sender().email === "liam@example.com", "the card shows the clicked person, not the sender")
                click(button(sender(), "Copy address"))
                check(pasted() === "liam@example.com", "copies the clicked address")
                click(button(sender(), "New message"))
            } },
            { what: "New message writes to the clicked person", until: () => !sender() && test.requested === "new liam@example.com",
              then: () => click(pill("omar@example.com")) },
            { what: "the card opens for the next person", until: () => sender()?.email === "omar@example.com",
              then: () => click(button(sender(), "All mail from Omar")) },
            { what: "All mail from searches the clicked person", until: () => !sender() && test.requested === "search omar@example.com",
              then: () => click(button(card(23), "Lina Haddad")) },
            { what: "the sender popover opens", until: () => sender(), then: () => {
                check(sender().email === from.email, "the sender popover uses the message address")
                click(button(sender(), "Copy address"))
                check(pasted() === from.email, "copies sender address")
                click(button(sender(), "New message"))
            } },
            { what: "New message closes the popover", until: () => !sender() && test.requested === "new lina@example.com", then: () => {
                click(button(card(23), "Lina Haddad"))
            } },
            { what: "the sender popover opens again", until: () => sender(), then: () => click(button(sender(), "All mail from Lina")) },
            { what: "All mail from closes the popover", until: () => !sender() && test.requested === "search lina@example.com", then: () => click(button(card(23), "Reply")) },
            { what: "Reply asks for a reply", until: () => test.requested === "reply 23", then: () => click(button(card(23), "More actions")) },
            { what: "More actions opens the menu", until: () => test.menuMessage === 23, then: () => click(card(12), Qt.RightButton) },
            { what: "a right click opens the collapsed message's menu", until: () => test.menuMessage === 12, then: () => {
                check(card(12).collapsed, "right click keeps the message collapsed")
                button(card(23), "More actions").forceActiveFocus()
                events.keyClick(Qt.Key_F10, Qt.ShiftModifier, -1)
            } },
            { what: "Shift F10 opens the menu by keyboard", until: () => test.keyboardMenu && test.menuMessage === 23, then: () => {
                check(!button(card(23), "Reply all")?.visible, "single-recipient card hides Reply all")
                test.routeMenus = true
                click(card(12), Qt.RightButton)
            } },
            { what: "the routed menu opens", until: () => routed.menu.visible, then: () => {
                check(card(12).collapsed && routed.menu.itemAt(0).entry.id === "reply"
                    && routed.menu.itemAt(1).entry.id === "replyAll", "collapsed group menu offers Reply and Reply all in order")
                click(routed.menu.itemAt(1))
            } },
            { what: "Reply all in the menu asks for it", until: () => !routed.menu.visible && test.requested === "replyAll 12", then: () => {
                test.requested = ""
                click(card(12))
            } },
            { what: "the collapsed group opens", until: () => !card(12).collapsed && card(12).openness === 1, then: () => {
                const reply = button(card(12), "Reply")
                const all = button(card(12), "Reply all")
                check(all?.visible && all.Accessible.name === "Reply all" && all.x >= reply.x + reply.width,
                      "the expanded group header has accessible Reply all next to Reply")
                click(all)
            } },
            { what: "Reply all in the header asks for it", until: () => test.requested === "replyAll 12", then: () => click(button(card(23), "More actions")) },
            { what: "the one-to-one menu opens", until: () => routed.menu.visible && test.menuMessage === 23, then: () => {
                check(routed.menu.itemAt(0).entry.id === "reply" && routed.menu.itemAt(1).entry.id === "forward",
                      "one-to-one menu omits Reply all")
                events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
            } },
        ]
    }
}
