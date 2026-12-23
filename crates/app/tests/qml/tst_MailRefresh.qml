// env: HYPERBOX_DEMO_STATE=refresh-slow
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    width: 1440
    height: 900
    readonly property bool busy: driver.busy
    property var button: null
    property double started: 0
    property double sampled: 0
    AppShell { id: shell; anchors.fill: parent; frameWidth: test.width }
    ListModel { id: empty }
    ListPane {
        id: probe
        anchors.fill: parent
        model: empty
        title: "Inbox"
        visible: false
        refreshAvailable: true
    }
    TestEvent { id: input }
    SignalSpy { id: refresh; target: shell.listPane; signalName: "refreshClicked" }
    SignalSpy { id: probeRefresh; target: probe; signalName: "refreshClicked" }
    function check(ok, text) { if (!ok) console.error("FAIL: " + text) }
    function find(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) {
            const found = find(child, name)
            if (found) return found
        }
        return null
    }
    function click() {
        input.mouseClick(button, button.width / 2, button.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "demo accounts are synced", until: () => shell.thread !== null
                    && test.find(shell, "refreshMailButton")?.enabled,
              then: () => {
                  test.button = test.find(shell, "refreshMailButton")
                  test.started = Date.now()
                  test.click()
                  test.check(refresh.count === 1, "button requests a refresh")
              } },
            { what: "real sync disables the button", until: () => shell.listPane.refreshing,
              then: () => {
                  test.check(!test.button.enabled, "refresh is disabled while syncing")
                  test.check(test.button.tooltip === "Syncing…", "sync tooltip reflects the engine")
                  test.check(shell.listPane.footerStart === "Syncing…", "the footer says the same as the button")
                  test.click()
                  test.check(refresh.count === 1, "disabled button does not repeat the request")
              } },
            { what: "the demo round completes", until: () => !shell.listPane.refreshing,
              then: () => {
                  test.check(Date.now() - test.started >= 2500, "refresh-slow is a roughly three-second round")
                  test.check(test.button.enabled, "refresh enables when the sync ends")
                  MailService.retry()
              } },
            { what: "a sync that the person did not ask for shows in the footer only",
              until: () => shell.listPane.footerStart === "Syncing…",
              then: () => test.sampled = Date.now() },
            { what: "the button stays as it was during that sync", until: () => Date.now() - test.sampled > 300,
              then: () => {
                  test.check(shell.listPane.footerStart === "Syncing…", "the sync still runs")
                  test.check(!shell.listPane.refreshing && !test.button.busy, "the button does not show a sync")
                  test.check(test.button.enabled, "the button stays clickable")
                  shell.visible = false
                  probe.visible = true
                  test.button = test.find(probe, "refreshMailButton")
                  probe.refreshing = true
              } },
            { what: "a sync of its own disables the button", until: () => !test.button.enabled,
              then: () => {
                  test.check(test.button.tooltip === "Syncing…", "a sync has the sync tooltip")
                  test.click()
                  test.check(probeRefresh.count === 0, "a click while syncing does not request a refresh")
                  probe.refreshing = false
              } },
            { what: "the button enables when the sync ends", until: () => test.button.enabled,
              then: () => {
                  test.check(test.button.tooltip === "", "no sync tooltip after the sync")
                  probe.refreshAvailable = false
                  test.check(!test.button.visible, "no accounts hides the control")
              } }
        ]
    }
}
