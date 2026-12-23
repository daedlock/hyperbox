import QtQuick
import Hyperbox
import Hyperbox.Ui

// Frame capture of the Settings navigation (NavStack). The out file's name picks the scene:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SettingsNavigation.qml <dir>/<scene>-<theme>.png 1280 800 <theme>
// Scenes: switch (menu: Appearance to Accounts), push (Accounts to an account's page), pop (back),
// reduced (switch with reduced motion), swipe (an account's page held half way back by two fingers). The start state is set with motion off; the change runs at
// motion scale 1 (reduced: 0). Frames: <dir>/<scene>-<theme>/f<NNN>-<ms>.png every 16 ms. The
// PNG is the end state.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scene: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property string dir: out.replace(/\.png$/, "")
    readonly property var pages: view.pages

    SettingsView {
        id: view
        anchors.fill: parent
        appearance: QtObject {
            property string theme: "dark"
            property string density: "compact"
            property string motion: "full"
            property bool relativeTimestamps: true
            property bool dimReadThreads: true
            property bool matchHtmlMail: true
        }
        ai: QtObject {
            property bool enabled: false
            property string tool: ""
            property string model: ""
        }
        privacy: QtObject {
            property bool blockRemoteImages: true
            property bool gravatar: false
            property bool companyLogos: false
            property string senderFaces: "initials"
        }
        notifications: QtObject {
            property bool people: true
            property bool login: false
            function enabledFor(account) { return true }
            function setAccount(account, on) {}
        }
        desktop: QtObject {
            property bool liveProfile: false
            property bool backgroundReady: false
            function requestBackground(on) {}
            function readBackground(on) {}
        }
        updates: QtObject {
            property string kind: "source"
            property var source: ({ packageLabel: "" })
            property var installedNotes: []
            property var prefs: ({ checkAutomatically: true, installAutomatically: true })
            property string status: "idle"
            property string version: "0.0.0-dev"
            function check() {}
            function updateNow() {}
        }
        advanced: QtObject {
            property int preparedPages: 2
        }
        compose: QtObject {
            property string defaultReply: "reply"
        }
    }

    function firstAccount() { return JSON.parse(MailService.accountsJson)[0].id }
    // The start state, with motion off.
    function before() {
        Theme.motionScale = 0
        if (scene !== "switch" && scene !== "reduced") pages.openSection(qsTr("Accounts"))
        if (scene === "pop" || scene === "swipe") pages.openAccount(firstAccount())
    }
    function change() {
        Theme.motionScale = scene === "reduced" ? 0 : 1
        if (scene === "switch" || scene === "reduced") pages.openSection(qsTr("Accounts"))
        else if (scene === "push") pages.openAccount(firstAccount())
        else if (scene === "swipe") {
            pages.stack.beginSwipe(10)
            pages.stack.moveSwipe(pages.stack.width * 0.45)
        }
        else pages.accountId = -1
    }

    property double t0: 0
    property int n: 0
    Timer {
        id: shoot
        interval: 16
        repeat: true
        onTriggered: {
            const ms = Date.now() - test.t0
            if (ms > 320) {
                stop()
                done.start()
                return
            }
            const name = test.dir + "/f" + String(test.n++).padStart(3, "0") + "-" + String(ms).padStart(4, "0") + ".png"
            test.grabToImage(r => r.saveToFile(name))
        }
    }
    // The last grabs finish saving before the capture ends.
    Timer { id: done; interval: 500; onTriggered: test.busy = false }
    Timer {
        // The demo's accounts load first.
        running: MailService.accountsJson !== "" && JSON.parse(MailService.accountsJson).length > 0
        interval: 300
        onTriggered: {
            test.before()
            settle.start()
        }
    }
    Timer {
        id: settle
        interval: 500
        onTriggered: {
            test.t0 = Date.now()
            test.change()
            shoot.start()
        }
    }
}
