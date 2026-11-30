// env: HYPERBOX_DEMO_STATE=empty
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A sync that finds no mail: the list says "Inbox clear"
// with the time of the sync under the onboarding scene at rest, the reader stays empty, and a
// real click on Compose opens the sheet (artboard MailOnboard inbox). Then the empty folders
// (Drafts with Compose, Starred, Spam with their own line) and a search with no results, whose
// real click on Clear search ends the search (artboard MailOnboard folder, search).
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var list: shell.listPane

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function button(item, text) {
        for (const c of item.children) {
            if (c.text === text && c.clicked !== undefined) return c
            const found = button(c, text)
            if (found) return found
        }
        return null
    }
    function emptyState() {
        const loader = list.listView.children.find(c => c.item && c.item.title !== undefined)
        return loader ? loader.item : null
    }
    TestEvent { id: events }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the inbox is clear", until: () => MailService.status === "Synced just now" && test.emptyState() !== null,
              then: () => {
                  const empty = test.emptyState()
                  check(empty.title === "Inbox clear", "the title is Inbox clear, got " + empty.title)
                  const scene = empty.contentItem.children[0].item
                  check(empty.scene === "mail" && scene.visible && scene.mode === "rest" && scene.cards && scene.width === 132, "the scene at rest with mail cards, 132 px")
                  check(scene.ground === Theme.pageGround, "the box's opening has the page's color (the canvas)")
                  check(/^Nothing new since \d\d:\d\d\.$/.test(empty.body), "the body says since when, got " + empty.body)
                  check(test.list.footerStart === "Synced just now" && test.list.footerEnd === "0 threads", "the footer: Synced just now, 0 threads")
                  check(!shell.banner.visible && !test.list.syncActivities.length && !test.list.showsSkeleton, "no banner, progress or skeleton")
                  check(!shell.pickPane.visible, "the reader stays empty (artboard InboxClear)")
                  const compose = test.button(empty, "Compose")
                  check(compose !== null, "the empty state has Compose")
                  events.mouseClick(compose, compose.width / 2, compose.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "Compose opens the sheet", until: () => shell.compose.sheet.visible,
              then: () => shell.compose.sheet.close() },
            // The window must not close while the sheet is open or fades out.
            { what: "the sheet closes", until: () => !shell.compose.sheet.visible,
              then: () => shell.go(-1, "drafts", "") },
            { what: "Drafts: its line and Compose", until: () => test.emptyState()?.title === "No drafts",
              then: () => {
                  const empty = test.emptyState()
                  check(empty.body === "Drafts you start are saved here." && empty.scene === "mail", "the Drafts line and the scene")
                  const compose = test.button(empty, "Compose")
                  check(compose !== null && compose.visible, "Drafts has Compose")
                  events.mouseClick(compose, compose.width / 2, compose.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "Compose from Drafts opens the sheet", until: () => shell.compose.sheet.visible,
              then: () => shell.compose.sheet.close() },
            { what: "the sheet closes again", until: () => !shell.compose.sheet.visible,
              then: () => shell.go(-1, "starred", "") },
            { what: "Starred: its line, no action", until: () => test.emptyState()?.title === "No starred threads",
              then: () => {
                  const empty = test.emptyState()
                  check(empty.body === "Star a thread to keep it here." && empty.actions.length === 0, "the Starred line, no action")
                  shell.go(-1, "spam", "")
              } },
            { what: "Spam: a line of its own", until: () => test.emptyState()?.title === "No spam",
              then: () => {
                  check(test.emptyState().body === "Mail marked as spam shows up here.", "the Spam line, got " + test.emptyState().body)
                  shell.go(-1, "inbox", "")
              } },
            { what: "the inbox again", until: () => test.emptyState()?.title === "Inbox clear",
              then: () => test.list.search.text = "unmatchedbodyword" },
            { what: "a search with no results: the empty box", until: () => test.emptyState()?.title === "No mail matches",
              then: () => {
                  const empty = test.emptyState()
                  const scene = empty.contentItem.children[0].item
                  check(empty.scene === "empty" && !scene.cards, "the box with no cards")
                  const clear = test.button(empty, "Clear search")
                  check(clear !== null && clear.icon.name === "x" && clear.variant === "secondary" && clear.kbd === "Esc", "Clear search, with its x and Esc")
                  events.mouseClick(clear, clear.width / 2, clear.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "Clear search ends the search", until: () => test.list.search.text === "" && test.emptyState()?.title === "Inbox clear" },
        ]
    }
}
