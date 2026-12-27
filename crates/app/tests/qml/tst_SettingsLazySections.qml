import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Verifies the #412 QML object reductions:
// 1. Settings builds only the active section on first open; unvisited sections stay unloaded
//    until opened, then stay loaded.
// 2. Label shares FontMetrics through Theme.TextStyle instead of allocating one per Label.
// 3. A hidden CalendarMiniMonth builds only its current month page until it becomes visible.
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
    function find(item, text) {
        return findBy(item, c => c.clicked !== undefined && c.title === undefined && (c.text === text || c.Accessible.name === text))
    }

    TestEvent { id: events }
    Label { id: probeLabel; style: Theme.text.body; text: "Sample" }
    CalendarMiniMonth {
        id: hiddenMini
        visible: false
        width: 260
        month: new Date(2026, 10, 1, 12)
        today: new Date(2026, 10, 12, 12)
        firstDay: 1
    }
    Main { id: main; width: 1280; height: 800 }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings?.pages ?? null

    function miniPages() {
        return hiddenMini.front.parent.children.filter(c => c.month !== undefined).length
    }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 4000
        steps: [
            { what: "Label and hidden CalendarMiniMonth checks, then open Settings",
              until: () => test.shell !== null && main.visible && JSON.parse(MailService.accountsJson).length > 0,
              then: () => {
                  check(Theme.text.body.ascent > 0 && Theme.text.body.descent > 0, "TextStyle exposes shared font metrics")
                  const ownMetrics = Array.from(probeLabel.data).filter(o => String(o).indexOf("FontMetrics") >= 0)
                  check(ownMetrics.length === 0, "Label creates no per-instance FontMetrics, got " + ownMetrics.length)
                  check(test.miniPages() === 1, "hidden CalendarMiniMonth builds only 1 month page, got " + test.miniPages())
                  hiddenMini.visible = true
                  main.showSettings()
              } },
            { what: "Settings opens on General with other sections lazy",
              until: () => test.settings !== null && test.settings.visible && test.pages !== null && !test.pages.stack.busy,
              then: () => {
                  check(test.miniPages() === 3, "visible CalendarMiniMonth builds neighbor pages, got " + test.miniPages())
                  check(test.pages.loginSwitch !== null && test.pages.updateStatus !== null, "General loaded on open")
                  check(test.pages.themeControl === null, "Appearance stays unloaded until visited")
                  check(test.pages.accountList === null, "Accounts stays unloaded until visited")
                  check(test.pages.remoteImages === null, "Privacy stays unloaded until visited")
                  check(test.pages.accountPage === null, "AccountPage stays unloaded until visited")
                  check(test.pages.listPage === null, "ListPage stays unloaded until narrow")
                  test.pages.openSection(qsTr("Appearance"))
              } },
            { what: "Appearance loads on first visit",
              until: () => test.pages.themeControl !== null && test.pages.themeControl.visible && !test.pages.stack.busy,
              then: () => {
                  check(test.pages.accountList === null, "Accounts still unloaded while on Appearance")
                  test.pages.openSection(qsTr("Accounts"))
              } },
            { what: "Accounts loads on first visit",
              until: () => test.pages.accountList !== null && test.pages.accountList.visible && !test.pages.stack.busy,
              then: () => {
                  check(test.pages.themeControl !== null, "Appearance stays loaded after leaving it")
                  check(test.pages.remoteImages === null, "Privacy still unloaded while on Accounts")
                  test.pages.openSection(qsTr("Privacy"))
              } },
            { what: "Privacy loads on first visit",
              until: () => test.pages.remoteImages !== null && test.pages.remoteImages.visible && !test.pages.stack.busy,
              then: () => {
                  check(test.pages.aboutPage === null, "About stays unloaded until visited")
                  test.pages.openSection(qsTr("About"))
              } },
            { what: "About loads on first visit",
              until: () => test.pages.aboutPage !== null && test.pages.aboutPage.visible && !test.pages.stack.busy }
        ]
    }
}
