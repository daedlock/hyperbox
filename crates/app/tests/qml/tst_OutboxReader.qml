import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Outbox reader's banners (compose.md C14, C15; artboards
// Outbox "waiting", SendFailed) with real clicks: a failed message offers Retry and Edit draft, with
// or without a reason, and shows its files; a message waiting for sign-in offers Sign in, a
// sending one can be neither edited nor deleted, and a scheduled reply with "Cancel if someone
// replies" says so.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 700
    property var clicked: []
    // The Outbox reads for the message shown: the test sets the body after the engine's answer.
    property int reads: 0
    Connections {
        target: Composer
        function onOutboxRead(id, json) { if (id === reader.messageId) test.reads++ }
    }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (c.text === text && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function click(text) {
        const c = control(reader, text)
        check(c !== null, "a control " + text)
        if (c) events.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function banner() {
        const find = item => {
            for (const c of item.children) {
                if (c.visible && c.secondaryAction !== undefined && c.tone !== undefined) return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(reader)
    }
    TestEvent { id: events }
    function scheduledBanner() {
        const find = item => {
            for (const c of item.children) {
                if (c.objectName === "scheduledBanner") return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(reader)
    }
    // The card's "Save all" link, shown or not.
    function saveAll() {
        const find = item => {
            for (const c of item.children) {
                if (c.objectName === "saveAll") return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(card())
    }
    function card() {
        const find = item => {
            for (const c of item.children) {
                if (c.visible && c.attachmentTile !== undefined) return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(reader)
    }

    OutboxReader {
        id: reader
        anchors.fill: parent
        account: ({ name: "Work", tone: 3, address: "you@work.example.com" })
        message: ({ id: 1, account: 3, subject: "Car for Friday", to: ["Lina Haddad"], sendAt: 1700000000,
                    state: "failed", reason: "Recipient refused." })
        onRetryClicked: test.clicked = test.clicked.concat(["retry"])
        onEditClicked: test.clicked = test.clicked.concat(["edit"])
        onSignInClicked: test.clicked = test.clicked.concat(["signIn"])
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the failed message's banner", until: () => test.banner() !== null,
              then: () => {
                  check(test.banner().tone === "danger" && test.banner().text === "Could not send: Recipient refused. Edit the draft or try again.",
                      "the danger banner with the reason, got " + test.banner().text)
                  test.click("Retry")
                  test.click("Edit draft")
              } },
            { what: "Retry and Edit draft", until: () => test.clicked.length === 2,
              then: () => {
                  check(test.clicked.join() === "retry,edit", "got " + test.clicked.join())
                  test.clicked = []
                  test.reads = 0
                  reader.message = Object.assign({}, reader.message, { id: 4, reason: "" })
              } },
            { what: "a failed message with no reason", until: () => test.reads === 1,
              then: () => {
                  check(test.banner().text === "Hyperbox could not send this message. Edit the draft or try again.",
                      "a sentence with no empty reason, got " + test.banner().text)
                  reader.body = { to: ["Karim Mansour"], text: "Thanks Karim, both redlines look fine.",
                                  files: [{ name: "Contract-v3-signed.pdf", size: 19293798 }, { name: "scans.zip", size: 9542041 }] }
              } },
            { what: "the message shows its files", until: () => test.card()?.attachmentTile(1)?.width > 0,
              then: () => {
                  const files = test.card().attachments
                  check(files.map(f => f.name).join() === "Contract-v3-signed.pdf,scans.zip", "the files, got " + files.map(f => f.name))
                  check(files[0].size === Format.size(19293798) && files[0].kind === "pdf", "size and kind as the reader shows them")
                  const tile = test.card().attachmentTile(0)
                  check(tile.name === "Contract-v3-signed.pdf", "a tile for each file")
                  // The files are not on this computer to open or save: the tiles show them only.
                  check(tile.inert && tile.focusPolicy === Qt.NoFocus, "no actions, keys or focus on an Outbox file")
                  events.mouseMove(tile, tile.width / 2, tile.height / 2, -1, Qt.NoButton, Qt.NoModifier)
                  check(!tile.showHover, "no hover look on a file with no actions")
                  check(test.saveAll() !== null && !test.saveAll().visible, "no Save all")
                  reader.message = Object.assign({}, reader.message, { id: 2, state: "queued", reason: "" })
                  reader.waiting = true
              } },
            { what: "the waiting message's banner", until: () => test.banner()?.tone === "warning",
              then: () => {
                  check(test.banner().text === "Sign in to Work to send this message. It sends by itself after you sign in.", "got " + test.banner().text)
                  test.click("Sign in")
              } },
            { what: "Sign in", until: () => test.clicked.join() === "signIn",
              then: () => reader.message = Object.assign({}, reader.message, { id: 3, state: "sending" }) },
            { what: "a sending message can be neither edited nor deleted",
              until: () => test.control(reader, "Edit draft") && !test.control(reader, "Edit draft").enabled,
              then: () => {
                  check(!test.control(reader, "Delete draft").enabled, "Delete draft is off while it sends")
                  reader.waiting = false
                  reader.message = Object.assign({}, reader.message, { id: 5, state: "queued", scheduled: true, cancelOnReply: false })
              } },
            { what: "a scheduled message says when", until: () => test.scheduledBanner()?.visible === true,
              then: () => {
                  check(!test.scheduledBanner().text.includes("replies"), "no word about replies, got " + test.scheduledBanner().text)
                  reader.message = Object.assign({}, reader.message, { cancelOnReply: true })
              } },
            { what: "a scheduled reply that cancels says so", until: () => test.scheduledBanner().text.includes("replies"),
              then: () => check(test.scheduledBanner().text.endsWith("\nHyperbox cancels it if someone replies first."),
                                "the line, got " + test.scheduledBanner().text) },
        ]
    }
}
