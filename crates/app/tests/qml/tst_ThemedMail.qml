import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Use the populated mail window, the real menu and the Appearance switch.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int settled: 0
    property int receipt: -1
    property int other: -1
    property int personal: -1
    // The theme's base style (html::THEMED): the page reads in the theme's colors.
    readonly property string themedStyle: "html,body:not([bgcolor]):not([background]){background-color:var(--hb-surface)}"
    property string themedPage
    property string senderPage
    Main { id: main }
    TestEvent { id: pointer }
    readonly property var shell: main.contentItem.children[0].children.find(c => c.item?.compose)?.item ?? null
    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    function action() {
        const menu = shell.readerActions.menu
        if (!menu.visible) return null
        for (let i = 0; i < menu.count; i++) {
            const option = menu.itemAt(i)
            if (option.entry?.id === "mailColors") return option
        }
        return null
    }
    function click(button) { Scroll.reveal(button); pointer.mouseClick(button, button.width/2, button.height/2, Qt.LeftButton, Qt.NoModifier, -1) }
    function htmlBody() { return find(shell.messageStack, item => item.rendered !== undefined && item.rendered.length > 0) }
    function more() {
        const newest = shell.messages[shell.messages.length - 1]?.id
        const card = find(shell.messageStack, item => item.messageId === newest && newest !== undefined)
        return find(card, item => item.clicked !== undefined && item.text === "More actions")
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    StepDriver {
        id: driver
        interval: 40
        windows: [main]
        steps: [
            { what: "the receipt and another thread are listed", until: () => {
                  if (!main.visible || !test.shell) return false
                  const s = test.shell
                  for (let i = 0; i < s.threads.threadCount; i++) {
                      const subject = s.threads.data(s.threads.index(i, 0), 0x0102)
                      if (subject === "Your receipt from Flyrail") test.receipt = i
                      else if (subject === "Photos from the weekend") test.personal = i
                      else if (test.other < 0) test.other = i
                  }
                  return test.receipt >= 0 && test.other >= 0 && test.personal >= 0
              }, then: () => {
                  test.shell.blockRemoteImages = true
                  test.shell.listPane.currentIndex = test.receipt
              } },
            // The page must be ready on 8 ticks of 40 ms before its colors are read.
            { what: "the page settles", until: () => htmlBody()?.rendered.includes("Receipt from Flyrail") && more() && htmlBody().ready && ++test.settled >= 8,
              then: () => {
                  test.themedPage = htmlBody().rendered
                  check(htmlBody().themed && test.themedPage.includes(test.themedStyle), "formatted mail uses the theme by default")
                  click(more())
              } },
            { what: "the menu offers sender colors", until: () => action(),
              then: () => {
                  check(action().entry.label === "Show as sent", "offer sender colors")
                  click(action())
              } },
            { what: "the page shows sender colors", until: () => !test.shell.readerActions.menu.visible && htmlBody() && !htmlBody().themed && htmlBody().rendered !== test.themedPage,
              then: () => {
                  test.senderPage = htmlBody().rendered
                  check(test.senderPage.includes("Content-Security-Policy"), "sender colors retain the image policy")
                  check(!test.senderPage.includes(test.themedStyle), "sender colors are not the theme's")
                  click(more())
              } },
            { what: "the menu offers themed colors", until: () => action(),
              then: () => {
                  check(action().entry.label === "Match theme", "offer themed colors for this message")
                  test.shell.readerActions.menu.close()
                  test.shell.listPane.currentIndex = test.other
              } },
            { what: "the other thread opens", until: () => test.shell.currentThread !== test.shell.threads.threadId(test.receipt),
              then: () => test.shell.listPane.currentIndex = test.receipt },
            { what: "the receipt shows theme colors again", until: () => htmlBody() && htmlBody().rendered === test.themedPage,
              then: () => main.openSettingsSection("Appearance") },
            { what: "Settings shows the HTML mail switch", until: () => find(main.contentItem, item => item.objectName === "matchHtmlMailSwitch"),
              then: () => {
                  click(find(main.contentItem, item => item.objectName === "matchHtmlMailSwitch"))
                  main.closeSettings()
              } },
            { what: "the global setting reaches the open page", until: () => htmlBody() && htmlBody().rendered === test.senderPage,
              then: () => {
                  check(!test.shell.matchHtmlMail, "the global setting updates the open page")
                  test.shell.listPane.currentIndex = test.personal
              } },
            // A mail with no colors of its own reads in the theme with the setting off too, and
            // its menu offers no choice of colors.
            { what: "the personal mail opens", until: () => htmlBody()?.rendered.includes("The photos from the weekend are up") && htmlBody().ready && more(),
              then: () => {
                  check(!htmlBody().themed && htmlBody().rendered.includes(test.themedStyle), "a personal mail reads in the theme with the setting off")
                  click(more())
              } },
            { what: "the personal mail's menu opens without a colors entry", until: () => test.shell.readerActions.menu.visible,
              then: () => {
                  check(!action(), "a mail that paints no ground of its own offers no 'Show as sent'")
                  test.shell.readerActions.menu.close()
                  console.info("Themed mail controls verified")
              } },
        ]
    }
}
