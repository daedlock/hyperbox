import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Aliases in the real window, in the demo mail. One state per run:
//   HYPERBOX_DEMO_ALIASES=on hyperbox-capture file://$PWD/crates/app/tests/capture/AliasesApp.qml <dir>/<state>-dark-1440x900.png 1440 900
// Before the first alias (no HYPERBOX_DEMO_ALIASES): rest, hover, menu, one, oneHover, intro, introNoTo, introReply,
// check, yours, slow, lost, offline, problem, ready, readyReply, pending, stopped, stoppedOffline,
// replyMenu, account (Settings), accountIntro.
// With aliases: hover, busy, list, off (its alias is chosen), chosen, one (account), oneList,
// oneChosen, replyChosen, accountList, accountMenu, accountMenuNew, accountDelete, new, rename, down, palette (G L), paletteMake,
// paletteShow, chosenTip, chip, mail (the header of mail to an alias), mailFrom (sent from one),
// mailDetails, mailSender, mailPerson.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "").match(/^(\w+)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property bool settings: /^(account|new|rename|down)/.test(state)
    readonly property bool inMail: state.startsWith("mail")
    readonly property bool byPalette: state.startsWith("palette") || inMail
    readonly property bool reply: /[rR]eply/.test(state)
    readonly property bool inSetup: /^(intro|check|yours|slow|lost|offline|problem|ready|accountIntro)/.test(state)
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
        look.sync()
        loader.active = true
    }
    Loader { id: loader; active: false; sourceComponent: Main { width: Number(test.parts[3]); height: Number(test.parts[4]) } }
    readonly property var main: loader.item
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.go !== undefined) }
    function pages() { return find(main.contentItem, i => i.sectionPages !== undefined && i.openAccount !== undefined) }
    function gmail() { return JSON.parse(MailService.accountsJson).find(a => a.address === "sam@example.com") }
    function form() { return reply ? shell().compose.replyEditor : shell().compose.sheet }
    property var flow: null
    property var setup: null

    function openSetup() {
        const page = state.replace(/NoTo|Reply|^account/g, "").toLowerCase()
        setup = settings ? pages().accountPage.aliases.setup : null
        if (settings) { pages().accountPage.aliases.setUp(); setup = setup.item }
        else { form().aliasAsked("near"); form().aliasAsked("hide"); setup = flow.aliasSetup() }
        if (page === "intro") return
        const next = setup.view.next?.address ?? "sleepy.otter42@alias.example"
        setup.planned = true
        setup.view = { ready: false, step: page, address: next, next: null }
    }
    TestEvent { id: events }
    function hover(f) { events.mouseMove(f.fromField.hideButton, 14, 14, -1, Qt.NoButton, Qt.NoModifier) }
    function act() {
        const f = settings ? null : form()
        const aliases = settings ? pages().accountPage.aliases : null
        if (inSetup) return openSetup()
        switch (state) {
        case "palette": return main.showAliases()
        case "paletteMake": case "paletteShow": return main.openAliases(gmail().id, state === "paletteMake")
        case "accountList": return pages().accountPage.clearToast(aliases)
        case "account": return
        case "accountMenu": case "accountDelete": return pages().accountPage.clearToast(aliases)
        case "accountMenuNew": return aliases.make()
        case "new": return aliases.make()
        case "rename": aliases.make(); return
        case "down": Aliases.useDemo("offline"); aliases.refresh(); return pages().accountPage.clearToast(aliases)
        case "mail": case "mailFrom": case "mailDetails": case "mailSender": case "mailPerson": return readAlias()
        case "chip": return flow.editRecipients(false, [{ name: "City Flats", email: "rentals@cityflats.example", invalid: false }, { name: "Sam", email: "sam.travel@alias.example", invalid: false }], "to")
        case "chosenTip": case "chosen": case "replyChosen": return f.fromChanged("lucky.maple31@alias.example")
        case "rest": return
        case "hover": return hover(f)
        case "busy": f.aliasOffer = Object.assign({}, f.aliasOffer, { busy: true }); return
        case "off":
            f.accounts = f.accounts.map(s => s.address === "lucky.maple31@alias.example" ? Object.assign({}, s, { hosted: Object.assign({}, s.hosted, { enabled: false }) }) : s)
            f.fromAddress = "lucky.maple31@alias.example"
            return f.fromSelect.openList()
        case "one": case "oneHover": case "oneList": case "oneChosen":
            f.accounts = f.accounts.filter(s => s.account === gmail().id)
            if (state === "oneHover") hover(f)
            if (state === "oneList") f.fromSelect.openList()
            if (state === "oneChosen") f.fromAddress = "lucky.maple31@alias.example"
            return
        case "pending": case "stopped": case "stoppedOffline": {
            const own = f.fromAddress
            f.accounts = [{ account: 1, own: true, address: own, name: "", tone: 1, hosted: null },
                { account: 1, own: false, address: "sleepy.otter42@alias.example", name: "", tone: 1, hosted: { id: 0, note: "City Flats", enabled: true, used: false, pending: true } }]
            f.fromAddress = "sleepy.otter42@alias.example"
            f.aliasOffer = { busy: false, setupOpen: false, step: { pending: "check", stopped: "lost", stoppedOffline: "offline" }[state] }
            return
        }
        default: f.fromSelect.openList()
        }
    }
    // The open thread, with its newest mail to an alias or from one.
    function readAlias() {
        const stack = find(main.contentItem, i => i.openMessages !== undefined && i.toggleDetails !== undefined && i.messages !== undefined)
        const alias = { name: "", email: "lucky.maple31@alias.example" }
        const messages = JSON.parse(JSON.stringify(stack.messages)), last = messages[messages.length - 1]
        if (state === "mailFrom" || state === "mailSender") Object.assign(last, { from: "You", sender: Object.assign({}, alias, { name: "Sam Rivera" }) })
        else Object.assign(last, { to: [alias, { name: "Lina Haddad", email: "lina@example.com" }], cc: [], to_line: "to you, Lina" })
        stack.messages = messages
        if (state === "mailDetails" || state === "mailPerson") stack.toggleDetails(last.id)
    }
    function over(match) {
        const item = find(main.contentItem, match)
        events.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier)
        return item
    }
    function after() {
        if (state === "chosenTip") over(i => i === form().fromSelect.trigger)
        if (state === "chip") over(i => i.name === "Sam" && i.removeClicked !== undefined)
        if (state === "mail") over(i => i.text === "to you, Lina" && i.leadingIcon === "alias")
        if (state === "mailFrom") over(i => i.text === "You" && i.leadingIcon === "alias")
        if (state === "mailDetails") over(i => i.person !== undefined && i.alias?.on === true)
        if (state === "mailPerson") {
            const pill = over(i => i.person !== undefined && i.alias?.on === true)
            events.mouseClick(pill, pill.width / 2, pill.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (state === "mailSender") {
            const name = over(i => i.text === "You" && i.leadingIcon === "alias")
            events.mouseClick(name, name.width / 2, name.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (state.startsWith("accountMenu") || state === "accountDelete") {
            const aliases = pages().accountPage.aliases, entry = aliases.rows.itemAt(state === "accountMenuNew" ? 0 : 1)
            if (state === "accountDelete") aliases.askRemove(entry.alias)
            else aliases.openMenu(entry.moreButton, entry.alias)
        }
        if (state === "rename") pages().accountPage.aliases.edit(pages().accountPage.aliases.aliases[0].address)
    }
    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread && !!test.gmail(),
              then: () => {
                  test.flow = test.shell().compose
                  test.mark = Date.now()
                  if (test.settings) {
                      test.main.openSettingsSection(qsTr("Accounts"))
                      Qt.callLater(() => test.pages().openAccount(test.gmail().id))
                  } else if (test.reply) test.flow.reply(false)
                  else if (!test.byPalette) test.flow.newMessage()
              } },
            { what: "the page is open", until: () => test.since(600) && (test.byPalette ? true : test.settings ? !!test.pages()?.accountPage.visible : test.reply ? test.flow.replying : test.flow.sheet.opened),
              then: () => {
                  test.mark = Date.now()
                  if (test.settings || test.byPalette) return
                  if (test.reply) return test.flow.replyEditor.editor.insert(0, "Yes, the address is correct. Thank you!")
                  if (!test.state.includes("NoTo")) test.flow.editRecipients(false, [{ name: "City Flats", email: "rentals@cityflats.example", invalid: false }], "to")
                  test.flow.sheet.subject = "Two-room flat on Mill Street"
                  test.flow.sheet.bodyEditor.insert(0, "Hello,\n\nIs the flat still free? I would like to see it this week.")
                  test.flow.chooseFrom(false, "sam@example.com")
              } },
            { what: "ready to act", until: () => test.since(700), then: () => { test.mark = Date.now(); test.act() } },
            { what: "the first change", until: () => test.since(900), then: () => { test.mark = Date.now(); test.after() } },
            { what: "settled", until: () => test.since(1300),
              then: () => test.main.contentItem.Window.window.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
