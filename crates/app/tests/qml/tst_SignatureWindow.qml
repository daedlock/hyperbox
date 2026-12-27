import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The signature window (artboard Signatures) with AI off, from the
// account page's "Make a signature" and Edit buttons, every control clicked or typed as a person does: a new signature
// starts from the sent mail (a fixture, never the store) with the AI tip; a click on a line opens
// it and typing changes the preview; Esc goes back to the list with the focus on that row; links
// are added (the site's icon and type from the address), shown as words and removed; a preset and
// a custom colour; HTML makes it own HTML, which keeps an image from any https address, and "Use a design again" asks first; Undo; Cancel asks
// before it drops changes; Ctrl Enter saves (the composer's reader gets the mail HTML) and the
// window opens again as "Signature" with no search; "Turn on AI" opens Settings › AI; the tip
// closes for good. Uploads never reach the network (`uploadMode`).
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function findBy(item, match) {
        if (!item) return null
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    function find(item, text) { return findBy(item, c => c.clicked !== undefined && (c.text === text || c.Accessible.name === text)) }
    // The sheet, then its popovers in the window's overlay.
    function named(name) { return findBy(win.contentItem, c => c.objectName === name) ?? findBy(win.parent, c => c.objectName === name) }
    function inDialog(dialog, text) { return find(dialog.contentItem.parent, text) }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function accounts() { return JSON.parse(MailService.accountsJson) }
    function model() { return JSON.parse(win.editor.modelJson) }
    function mark(pane) { return findBy(win.paper, c => c.pane === pane && c.activeFocusOnTab !== undefined) }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var sending: page ? page.sending : null
    readonly property var win: main.signatureWindow
    readonly property string block: "-- \nLina Haddad\nHead of Design, Acme\n+1 555 0142\nacme.example.com"
    property var first: null
    property string signedHtml: ""

    // A click in the sheet never reaches the page under it.
    Connections { target: test.pages; function onSectionChanged() { test.check(!test.win?.opened, "a click in the sheet opened " + test.pages.section) } }
    StepDriver {
        id: driver
        windows: [main]
        timeout: 4000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && test.accounts().length > 0,
              then: () => {
                  test.first = test.accounts()[0]
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            { what: "Settings opens", until: () => test.settings !== null && test.settings.visible,
              then: () => test.click(test.find(test.settings.nav, "Accounts")) },
            { what: "Accounts lists the accounts", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.objectName === "accountRow" && c.title === test.first.name)
                  events.mouseClick(row, 120, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the account page", until: () => test.page?.visible && !test.pages.stack.busy && test.sending?.visible,
              then: () => {
                  // The window is made once and kept: made here, its search reads this fixture
                  // (never the store) and an upload never ends.
                  main.editSignature(test.first.id, test.first.tone, test.first.address, "")
                  test.win.leave()
                  test.win.editor.sentFixture = JSON.stringify([0, 1, 2].map(i => "Hi,\n\nNote " + i + ".\n\nBest,\nLina\n\n" + test.block))
                  test.win.editor.uploadMode = "hold"
              } },
            { what: "Make a signature", until: () => !test.win.visible && test.sending.makeButton.visible, then: () => test.click(test.sending.makeButton) },
            { what: "the signature window opens", until: () => !!test.win && test.win.visible,
              then: () => {
                  check(test.win.title === "New signature", "a new signature: " + test.win.title)
                  check(test.win.editor.address.toLowerCase() === test.first.address.toLowerCase(), "the account's address")
              } },
            { what: "it starts from the sent mail", until: () => test.win.editor.startNote === "found" && test.win.paper.settled,
              then: () => {
                  const m = test.model()
                  check(m.name === "Lina Haddad" && m.phone === "+1 555 0142" && m.title === "Head of Design", "the found fields: " + JSON.stringify(m))
                  check(m.design === "plain", "Text only first")
                  check(test.win.editor.foundCount === 3, "found in 3 messages: " + test.win.editor.foundCount)
                  check(!!test.named("signatureTurnOnAi"), "AI off: the tip")
                  check(test.win.editor.dirty, "a found signature can be saved")
                  test.click(test.mark("name"))
              } },
            { what: "a click on the name opens it", until: () => !!test.named("signatureField-name") && test.named("signatureField-name").input.activeFocus,
              then: () => {
                  check(test.win.selected === "name", "the name is selected")
                  test.key(Qt.Key_End)
                  test.type(" Jr")
              } },
            { what: "the preview follows the typing", until: () => test.win.paper.front.probe("Lina Haddad Jr").width > 0,
              then: () => {
                  check(test.model().name === "Lina Haddad Jr", "the model: " + test.model().name)
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc goes back to the list", until: () => test.win.selected === "" && !!test.named("signaturePart-name") && test.named("signaturePart-name").activeFocus,
              then: () => test.click(test.named("signaturePart-links")) },
            { what: "Links opens", until: () => !!test.named("signatureAddLink"),
              then: () => test.click(test.named("signatureAddLink")) },
            { what: "a new link field has the focus", until: () => test.model().links.length === 2 && !!test.named("signatureLinkAddress-1") && test.named("signatureLinkAddress-1").input.activeFocus,
              then: () => {
                  check(test.model().links[1].type === "Link", "no site before an address")
                  test.type("github.com/lina")
              } },
            { what: "the address names its site", until: () => test.model().links[1].kind === "github",
              then: () => {
                  check(test.model().links[1].type === "GitHub", "the type: " + test.model().links[1].type)
                  test.click(test.find(test.named("signatureLinkStyle"), qsTr("Words")))
              } },
            { what: "Words", until: () => test.model().linkStyle === "words" && !!test.named("signatureLinkWords-1"),
              then: () => test.click(test.named("signatureLinkRemove-1")) },
            { what: "the link goes", until: () => test.model().links.length === 1,
              then: () => test.click(test.named("signatureBack")) },
            { what: "back to the list", until: () => !!test.named("signatureAccent-teal"),
              then: () => test.click(test.named("signatureAccent-teal")) },
            { what: "a preset colour", until: () => test.model().accent === "teal",
              then: () => test.click(test.named("signatureAccent-custom")) },
            { what: "the custom colour opens", until: () => test.win.inspector.colourOpen && !!test.named("signatureExactColour"),
              then: () => {
                  const exact = test.named("signatureExactColour")
                  test.click(exact.input)
                  exact.input.selectAll()
                  test.type("#2f8f5b")
              } },
            { what: "an exact colour", until: () => test.model().accent === "#2f8f5b",
              then: () => test.key(Qt.Key_Escape) },
            { what: "HTML", until: () => !!test.named("signatureHtml"),
              then: () => test.click(test.named("signatureHtml")) },
            { what: "the code shows", until: () => !!test.named("signatureCode"),
              then: () => {
                  const code = test.named("signatureCode")
                  test.click(code)
                  code.cursorPosition = code.length
                  test.type('<img src="https://example.com/mark.svg">')
              } },
            { what: "an edit makes it own HTML", until: () => test.model().design === "custom" },
            { what: "an image from any https address stays", until: () => test.win.editor.previewLight.indexOf("https://example.com/mark.svg") >= 0,
              then: () => test.click(test.named("signatureHtml")) },
            { what: "the inspector says so", until: () => !!test.named("signatureDesignAgain"),
              then: () => test.click(test.named("signatureDesignAgain")) },
            { what: "it asks first", until: () => test.win.designAgainDialog.opened,
              then: () => test.click(test.inDialog(test.win.designAgainDialog, qsTr("Use the design"))) },
            { what: "the design comes back", until: () => test.model().design === "plain" && !test.win.designAgainDialog.visible,
              then: () => {
                  test.win.contentItem.forceActiveFocus()
                  test.key(Qt.Key_Z, Qt.ControlModifier)
              } },
            { what: "Ctrl Z undoes it", until: () => test.model().design === "custom",
              then: () => test.click(test.named("signatureCancel")) },
            { what: "Cancel asks first", until: () => test.win.discardDialog.opened,
              then: () => test.click(test.inDialog(test.win.discardDialog, qsTr("Keep editing"))) },
            { what: "Keep editing", until: () => !test.win.discardDialog.visible && test.win.visible,
              then: () => {
                  test.win.editor.useDesignAgain()
                  test.key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter saves and closes", until: () => !test.win.visible,
              then: () => {
                  const own = test.accounts().find(a => a.id === test.first.id).addresses.find(a => a.own)
                  check((own.signature?.stored?.mail ?? "").indexOf("Lina Haddad Jr") >= 0, "the composer reads the saved mail HTML: " + JSON.stringify(own.signature))
              } },
            { what: "the saved signature shows", until: () => test.sending.editButton.visible,
              then: () => test.click(test.sending.editButton) },
            { what: "it opens again", until: () => test.win.visible && test.win.paper.settled,
              then: () => {
                  check(test.win.title === "Signature" && !test.win.editor.isNew, "a saved signature")
                  check(test.model().name === "Lina Haddad Jr" && test.model().accent === "#2f8f5b", "as saved: " + test.win.editor.modelJson)
                  check(!test.win.editor.looking && test.win.editor.startNote === "", "no search for a saved signature")
                  check(!test.win.editor.dirty, "nothing to save")
                  test.click(test.named("signatureTurnOnAi"))
              } },
            { what: "Turn on AI closes the sheet and opens Settings › AI", until: () => !test.win.visible && test.pages.aiPage?.visible && test.pages.section === qsTr("AI"),
              then: () => main.editSignature(test.first.id, test.first.tone, test.first.address, "") },
            { what: "the sheet opens again", until: () => test.win.opened && !!test.named("signatureHideTip"),
              then: () => test.click(test.named("signatureHideTip")) },
            { what: "the tip closes for good", until: () => !test.named("signatureTurnOnAi"),
              then: () => {
                  check(!test.named("signatureHideTip"), "no tip")
                  test.win.editor.setField("phone", "+1 555 0199")
                  test.click(test.named("signatureCancel"))
              } },
            { what: "Cancel with a change", until: () => test.win.discardDialog.opened,
              then: () => test.click(test.inDialog(test.win.discardDialog, qsTr("Discard"))) },
            // The pointer leaves Cancel, so its tooltip closes before the end.
            { what: "Discard closes", until: () => !test.win.visible,
              then: () => events.mouseMove(main.contentItem, 5, 5, -1, Qt.NoButton, Qt.NoModifier) },
        ]
    }
}
