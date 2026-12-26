import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Where an address is the person's own alias, its mark shows, and
// the pointer on it brings up the real address: the message details and header, the sender card,
// a recipient chip, the reply bar and the chosen address in From.
Item {
    id: test
    width: 760
    height: 700
    readonly property bool busy: driver.busy
    readonly property var senders: [
        { account: 1, own: true, name: "", address: "sam@example.com", tone: 1, hosted: null },
        { account: 1, own: false, name: "", address: "lucky@alias.example", tone: 1, hosted: { id: 1, note: "", enabled: true, used: true, pending: false, former: ["old@alias.example"] } },
        { account: 1, own: false, name: "", address: "quiet@alias.example", tone: 1, hosted: { id: 2, note: "", enabled: false, used: true, pending: false, former: [] } }
    ]
    property double pressedAt: 0

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function mark(item) { return find(item, i => i.name === "alias" && i.stroke !== undefined && i.visible) }
    function over(item) { events.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier) }
    // The Tooltip among an item's own objects.
    function tooltip(item) { return Array.from(item.data).find(d => d.keyText !== undefined && d.delay !== undefined) }
    TestEvent { id: events }

    Component.onCompleted: AliasBook.senders = senders
    Component.onDestruction: AliasBook.senders = []

    Column {
        width: 720
        spacing: 40
        MessageDetails {
            id: details
            width: parent.width
            rows: [
                { label: "From", value: { name: "Lina", email: "lina@example.com" } },
                { label: "To", value: [{ name: "Omar", email: "omar@example.com" }, { name: "Nadia", email: "nadia@example.com" },
                                       { name: "", email: "Lucky@alias.example" }, { name: "", email: "quiet@alias.example" }], copy: true }
            ]
        }
        InlineAction { id: header; text: "to you"; leadingIcon: "alias"; tooltip: AliasBook.full(AliasBook.find("lucky@alias.example")) }
        RecipientChip { id: chip; name: "Shop"; email: "lucky@alias.example" }
        RecipientChip { id: other; name: "Lina"; email: "lina@example.com" }
        SenderCard { id: card; name: "Sam"; email: "old@alias.example" }
        ReplyBar { id: bar; width: 600; name: "lucky"; alias: AliasBook.find("lucky@alias.example") }
        FromField { id: from; width: 600; senders: test.senders; address: "lucky@alias.example" }
    }

    readonly property Item replyTo: find(bar, i => i.text === "Reply to lucky" && i.clicked !== undefined)
    function part(email) { return find(details, i => i.person?.email.toLowerCase() === email) }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the marks show", until: () => !!test.part("lucky@alias.example"),
              then: () => {
                  check(!mark(part("omar@example.com")) && part("omar@example.com").tooltip === "", "a person that is no alias has no mark")
                  check(AliasBook.find("lina@example.com") === null && AliasBook.find("sam@example.com") === null && AliasBook.find(undefined) === null, "a real address is no alias")
                  check(AliasBook.about(AliasBook.find("lucky@alias.example")) === "Alias of sam@example.com", AliasBook.about(AliasBook.find("lucky@alias.example")))
                  check(AliasBook.about(AliasBook.find("quiet@alias.example")) === "Alias of sam@example.com, turned off", AliasBook.about(AliasBook.find("quiet@alias.example")))
                  check(AliasBook.among([{ email: "lina@example.com" }, { email: "lucky@alias.example" }])?.address === "lucky@alias.example", "the first alias of a list")
                  check(!!mark(part("lucky@alias.example")) && !!mark(chip) && !mark(other) && !!mark(header), "only an alias has the mark")
                  check(chip.Accessible.name === "Shop, lucky@alias.example, alias of sam@example.com", chip.Accessible.name)
                  check(!!find(card, i => i.text === "Alias of sam@example.com" && i.visible), "the sender card names the real address of an earlier alias address")
                  // The accounts come again with each sync: the parts stay the same items.
                  const kept = part("lucky@alias.example")
                  AliasBook.senders = JSON.parse(JSON.stringify(test.senders))
                  details.rows = JSON.parse(JSON.stringify(details.rows))
                  check(part("lucky@alias.example") === kept, "the pills are not made again")
                  over(kept)
              } },
            { what: "the pointer on an address in the details", until: () => tooltip(part("lucky@alias.example")).opened,
              then: () => { check(tooltip(part("lucky@alias.example")).text === "Alias of sam@example.com", "the tooltip"); over(header) } },
            { what: "the pointer on the header's line", until: () => tooltip(header).opened,
              then: () => { check(tooltip(header).text === "lucky@alias.example, alias of sam@example.com", tooltip(header).text); over(other) } },
            { what: "the pointer away from the header", until: () => !tooltip(header).visible && !header.hovered,
              then: () => { over(header); events.mouseClick(header, 10, 5, Qt.LeftButton, Qt.NoModifier, -1); pressedAt = Date.now() } },
            { what: "no tooltip over what a press opened", until: () => Date.now() - pressedAt > Theme.timing.delayTooltip + 200,
              then: () => { check(header.hovered && !tooltip(header).visible, "the tooltip came after the press"); over(chip) } },
            { what: "the pointer on a chip", until: () => tooltip(chip).opened, then: () => over(other) },
            { what: "a chip that is no alias", until: () => !tooltip(chip).visible,
              then: () => { check(!tooltip(other).visible, "no tooltip"); over(from.select.trigger) } },
            { what: "the pointer on the chosen address", until: () => tooltip(from.select)?.opened === true,
              then: () => { check(tooltip(from.select).text === "Alias of sam@example.com", "the tooltip"); over(replyTo) } },
            { what: "the pointer on the reply bar", until: () => tooltip(replyTo).opened, then: () => {} }
        ]
    }
}
